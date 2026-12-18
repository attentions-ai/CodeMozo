// Judge reads Go code with Go's own type checker and writes what each name means. It never runs or
// builds the code it reads, and uses only the standard library: no network.
//
//	judge <corpus> <out>
//
// Writes defs.tsv, refs.tsv and bases.tsv in the format of the other judges.
package main

import (
	"bufio"
	"fmt"
	"go/ast"
	"go/build"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

type module struct{ path, dir string }

type group struct {
	dir                  string
	path                 string
	main, inner, outside []*ast.File
}

var (
	root    string
	fset    = token.NewFileSet()
	modules []module
	groups  = map[string]*group{} // by import path
	std     types.ImporterFrom
	plain   = map[string]*types.Package{}
	busy    = map[string]bool{}
	ctx     = build.Default
	defAt   = map[token.Pos]string{} // the name of a definition, by the place of its name
	defs    []string
	bases   = map[string]bool{}
)

func skipDir(name string) bool {
	return name == "vendor" || name == "testdata" || strings.HasPrefix(name, ".") || strings.HasPrefix(name, "_")
}

func rel(path string) string {
	r, _ := filepath.Rel(root, path)
	return filepath.ToSlash(r)
}

func line(p token.Pos) int { return fset.Position(p).Line }

func main() {
	root = filepath.Clean(os.Args[1])
	out := os.Args[2]
	ctx.GOOS, ctx.GOARCH, ctx.CgoEnabled = "linux", "amd64", false
	std = importer.ForCompiler(fset, "source", nil).(types.ImporterFrom)
	filepath.WalkDir(root, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		if d.IsDir() && p != root && skipDir(d.Name()) {
			return filepath.SkipDir
		}
		if !d.IsDir() && d.Name() == "go.mod" {
			data, _ := os.ReadFile(p)
			for _, l := range strings.Split(string(data), "\n") {
				if f := strings.Fields(l); len(f) >= 2 && f[0] == "module" {
					modules = append(modules, module{strings.Trim(f[1], `"`), filepath.Dir(p)})
				}
			}
		}
		return nil
	})
	sort.Slice(modules, func(i, j int) bool { return len(modules[i].dir) > len(modules[j].dir) })
	filepath.WalkDir(root, func(p string, d os.DirEntry, err error) error {
		if err != nil || !d.IsDir() {
			return nil
		}
		if p != root && skipDir(d.Name()) {
			return filepath.SkipDir
		}
		readDir(p)
		return nil
	})
	paths := make([]string, 0, len(groups))
	for path := range groups {
		paths = append(paths, path)
	}
	sort.Strings(paths)
	for _, path := range paths {
		for _, files := range [][]*ast.File{groups[path].main, groups[path].inner, groups[path].outside} {
			for _, f := range files {
				collectDefs(f)
			}
		}
	}
	refs := []string{}
	for _, path := range paths {
		refs = append(refs, record(groups[path])...)
	}
	implements(paths)
	write(out+"/defs.tsv", defs)
	write(out+"/refs.tsv", refs)
	list := []string{}
	for b := range bases {
		list = append(list, b)
	}
	sort.Strings(list)
	write(out+"/bases.tsv", list)
	fmt.Fprintf(os.Stderr, "%d packages, %d defs, %d refs, %d bases\n", len(groups), len(defs), len(refs), len(list))
}

func write(path string, lines []string) {
	f, err := os.Create(path)
	if err != nil {
		panic(err)
	}
	w := bufio.NewWriter(f)
	for _, l := range lines {
		w.WriteString(l + "\n")
	}
	w.Flush()
	f.Close()
}

// The module that holds a folder: the one whose folder is longest above it
func moduleOf(dir string) (module, bool) {
	for _, m := range modules {
		if dir == m.dir || strings.HasPrefix(dir, m.dir+string(filepath.Separator)) {
			return m, true
		}
	}
	return module{}, false
}

func readDir(dir string) {
	m, ok := moduleOf(dir)
	if !ok {
		return
	}
	entries, _ := os.ReadDir(dir)
	byName := map[string][]*ast.File{}
	tests := map[string][]*ast.File{}
	for _, e := range entries {
		if e.IsDir() || !strings.HasSuffix(e.Name(), ".go") {
			continue
		}
		if ok, err := ctx.MatchFile(dir, e.Name()); err != nil || !ok {
			continue
		}
		f, err := parser.ParseFile(fset, filepath.Join(dir, e.Name()), nil, parser.ParseComments|parser.SkipObjectResolution)
		if err != nil && f == nil {
			continue
		}
		if strings.HasSuffix(e.Name(), "_test.go") {
			tests[f.Name.Name] = append(tests[f.Name.Name], f)
		} else {
			byName[f.Name.Name] = append(byName[f.Name.Name], f)
		}
	}
	name, most := "", -1
	for n, files := range byName {
		if len(files) > most || len(files) == most && n < name {
			name, most = n, len(files)
		}
	}
	if name == "" {
		for n := range tests {
			if !strings.HasSuffix(n, "_test") {
				name = n
			}
		}
	}
	if name == "" && len(tests) == 0 {
		return
	}
	path := m.path
	if r, _ := filepath.Rel(m.dir, dir); r != "." {
		path += "/" + filepath.ToSlash(r)
	}
	g := &group{dir: dir, path: path, main: byName[name], inner: tests[name], outside: tests[name+"_test"]}
	if name == "" {
		for n, files := range tests {
			if strings.HasSuffix(n, "_test") {
				g.outside = append(g.outside, files...)
			}
		}
	}
	groups[path] = g
}

type imp struct{ override map[string]*types.Package }

func (i imp) Import(path string) (*types.Package, error) { return i.ImportFrom(path, "", 0) }

func (i imp) ImportFrom(path, dir string, mode types.ImportMode) (*types.Package, error) {
	if p, ok := i.override[path]; ok {
		return p, nil
	}
	return importPkg(path)
}

func importPkg(path string) (*types.Package, error) {
	if p, ok := plain[path]; ok {
		return p, nil
	}
	g, ok := groups[path]
	if !ok {
		first := strings.Split(path, "/")[0]
		if !strings.Contains(first, ".") {
			return std.ImportFrom(path, root, 0)
		}
		return nil, fmt.Errorf("not in the corpus: %s", path)
	}
	if busy[path] {
		return nil, fmt.Errorf("import cycle: %s", path)
	}
	busy[path] = true
	conf := types.Config{Importer: imp{}, Error: func(error) {}, FakeImportC: true}
	pkg, _ := conf.Check(path, fset, g.main, nil)
	plain[path] = pkg
	return pkg, nil
}

// ---------- definitions ----------

func recvName(fn *ast.FuncDecl) string {
	if fn.Recv == nil || len(fn.Recv.List) == 0 {
		return ""
	}
	t := fn.Recv.List[0].Type
	for {
		switch x := t.(type) {
		case *ast.StarExpr:
			t = x.X
		case *ast.ParenExpr:
			t = x.X
		case *ast.IndexExpr:
			t = x.X
		case *ast.IndexListExpr:
			t = x.X
		case *ast.Ident:
			return x.Name
		default:
			return ""
		}
	}
}

func addDef(file, name, kind string, at token.Pos, start, end token.Pos) {
	defAt[at] = file + "::" + name
	defs = append(defs, fmt.Sprintf("%s\t%s\t%s\t%d\t%d\t%d", file, name, kind, line(at), line(start), line(end)))
}

func collectDefs(f *ast.File) {
	file := rel(fset.File(f.Pos()).Name())
	for _, decl := range f.Decls {
		switch d := decl.(type) {
		case *ast.FuncDecl:
			name := d.Name.Name
			if r := recvName(d); r != "" {
				name = r + "." + name
			}
			addDef(file, name, "function", d.Name.Pos(), d.Pos(), d.End())
		case *ast.GenDecl:
			for _, spec := range d.Specs {
				switch s := spec.(type) {
				case *ast.TypeSpec:
					start := s.Pos()
					if len(d.Specs) == 1 {
						start = d.Pos()
					}
					addDef(file, s.Name.Name, "class", s.Name.Pos(), start, s.End())
					members(file, s.Name.Name, s.Type)
				case *ast.ValueSpec:
					for _, n := range s.Names {
						if n.Name != "_" {
							addDef(file, n.Name, "field", n.Pos(), n.Pos(), n.End())
						}
					}
				}
			}
		}
	}
}

// The fields of a struct and the methods of an interface
func members(file, owner string, t ast.Expr) {
	switch x := t.(type) {
	case *ast.StructType:
		for _, field := range x.Fields.List {
			if len(field.Names) == 0 {
				if n := baseIdent(field.Type); n != nil {
					addDef(file, owner+"."+n.Name, "field", n.Pos(), n.Pos(), n.End())
				}
			}
			for _, n := range field.Names {
				addDef(file, owner+"."+n.Name, "field", n.Pos(), n.Pos(), n.End())
			}
		}
	case *ast.InterfaceType:
		for _, field := range x.Methods.List {
			for _, n := range field.Names {
				addDef(file, owner+"."+n.Name, "function", n.Pos(), field.Pos(), field.End())
			}
		}
	}
}

// The name at the end of a type, as `Ship` in `*pkg.Ship[T]`
func baseIdent(t ast.Expr) *ast.Ident {
	for {
		switch x := t.(type) {
		case *ast.StarExpr:
			t = x.X
		case *ast.ParenExpr:
			t = x.X
		case *ast.IndexExpr:
			t = x.X
		case *ast.IndexListExpr:
			t = x.X
		case *ast.SelectorExpr:
			return x.Sel
		case *ast.Ident:
			return x
		default:
			return nil
		}
	}
}

// ---------- uses ----------

func record(g *group) []string {
	var out []string
	info := &types.Info{Uses: map[*ast.Ident]types.Object{}, Defs: map[*ast.Ident]types.Object{}}
	conf := types.Config{Importer: imp{}, Error: func(error) {}, FakeImportC: true}
	files := append(append([]*ast.File{}, g.main...), g.inner...)
	var pkg *types.Package
	if len(files) > 0 {
		pkg, _ = conf.Check(g.path, fset, files, info)
		out = append(out, uses(files, info)...)
	}
	if len(g.outside) > 0 {
		info2 := &types.Info{Uses: map[*ast.Ident]types.Object{}, Defs: map[*ast.Ident]types.Object{}}
		override := map[string]*types.Package{}
		if pkg != nil {
			override[g.path] = pkg
		}
		conf2 := types.Config{Importer: imp{override}, Error: func(error) {}, FakeImportC: true}
		conf2.Check(g.path+"_test", fset, g.outside, info2)
		out = append(out, uses(g.outside, info2)...)
	}
	for _, files := range [][]*ast.File{files, g.outside} {
		for _, f := range files {
			embeds(f, info)
		}
	}
	return out
}

// What a name means. A type alias means itself and the type it stands for.
func meaning(obj types.Object) string {
	m := meaningOf(obj)
	if tn, ok := obj.(*types.TypeName); ok && tn.IsAlias() {
		if named, ok := types.Unalias(tn.Type()).(*types.Named); ok {
			if t := meaningOf(named.Obj()); strings.Contains(t, "::") && t != m {
				return m + "|" + t
			}
		}
	}
	return m
}

func meaningOf(obj types.Object) string {
	if m, ok := defAt[obj.Pos()]; ok {
		return m
	}
	if obj.Pkg() == nil || !obj.Pos().IsValid() {
		return "outside"
	}
	name := fset.Position(obj.Pos()).Filename
	if !strings.HasPrefix(name, root+string(filepath.Separator)) {
		return "outside"
	}
	if v, ok := obj.(*types.Var); ok && !v.IsField() {
		return "local"
	}
	if _, ok := obj.(*types.Label); ok {
		return "local"
	}
	return ""
}

func uses(files []*ast.File, info *types.Info) []string {
	var out []string
	for _, f := range files {
		file := rel(fset.File(f.Pos()).Name())
		var stack []ast.Node
		var outer []string
		ast.Inspect(f, func(n ast.Node) bool {
			if n == nil {
				top := stack[len(stack)-1]
				stack = stack[:len(stack)-1]
				if _, ok := top.(*ast.FuncDecl); ok {
					outer = outer[:len(outer)-1]
				}
				return true
			}
			if fn, ok := n.(*ast.FuncDecl); ok {
				name := fn.Name.Name
				if r := recvName(fn); r != "" {
					name = r + "." + name
				}
				outer = append(outer, name)
			}
			if id, ok := n.(*ast.Ident); ok {
				if obj := info.Uses[id]; obj != nil {
					if _, isPkg := obj.(*types.PkgName); !isPkg {
						o := ""
						if len(outer) > 0 {
							o = outer[len(outer)-1]
						}
						pos := fset.Position(id.Pos())
						out = append(out, fmt.Sprintf("%s\t%d\t%d\t%s\t%s\t%s\t%s", file, pos.Line, pos.Column, id.Name, kindOf(id, obj, stack), o, meaning(obj)))
					}
				}
			}
			stack = append(stack, n)
			return true
		})
	}
	return out
}

// call, new, type or ref: what the name does where it stands
func kindOf(id *ast.Ident, obj types.Object, stack []ast.Node) string {
	var e ast.Expr = id
	i := len(stack) - 1
	// Climb from the name through `pkg.Name`, `x.Name` and `Name[T]` to the whole expression.
	for i >= 0 {
		switch p := stack[i].(type) {
		case *ast.SelectorExpr:
			if p.Sel == e {
				e = p
				i--
				continue
			}
		case *ast.IndexExpr:
			if p.X == e {
				e = p
				i--
				continue
			}
		case *ast.IndexListExpr:
			if p.X == e {
				e = p
				i--
				continue
			}
		case *ast.ParenExpr:
			if p.X == e {
				e = p
				i--
				continue
			}
		}
		break
	}
	var parent ast.Node
	if i >= 0 {
		parent = stack[i]
	}
	_, isType := obj.(*types.TypeName)
	switch p := parent.(type) {
	case *ast.CallExpr:
		if p.Fun == e {
			switch obj.(type) {
			case *types.Func, *types.Builtin:
				return "call"
			case *types.TypeName:
				return "type"
			}
			return "ref"
		}
	case *ast.CompositeLit:
		if p.Type == e && isType {
			return "new"
		}
	}
	if isType {
		return "type"
	}
	return "ref"
}

// ---------- parents ----------

func embeds(f *ast.File, info *types.Info) {
	for _, decl := range f.Decls {
		d, ok := decl.(*ast.GenDecl)
		if !ok {
			continue
		}
		for _, spec := range d.Specs {
			s, ok := spec.(*ast.TypeSpec)
			if !ok {
				continue
			}
			child := defAt[s.Name.Pos()]
			var list []*ast.Field
			switch x := s.Type.(type) {
			case *ast.StructType:
				list = x.Fields.List
			case *ast.InterfaceType:
				list = x.Methods.List
			}
			for _, field := range list {
				if len(field.Names) > 0 {
					continue
				}
				if n := baseIdent(field.Type); n != nil {
					if obj := info.Uses[n]; obj != nil {
						if parent, ok := defAt[obj.Pos()]; ok {
							bases[child+"\t"+parent] = true
						}
					}
				}
			}
		}
	}
}

// A type is a child of each interface of the code that it fits.
func implements(paths []string) {
	var named []*types.TypeName
	var ifaces []*types.TypeName
	for _, path := range paths {
		pkg, _ := importPkg(path)
		if pkg == nil {
			continue
		}
		for _, n := range pkg.Scope().Names() {
			tn, ok := pkg.Scope().Lookup(n).(*types.TypeName)
			if !ok || tn.IsAlias() {
				continue
			}
			if _, ok := defAt[tn.Pos()]; !ok {
				continue
			}
			if nt, ok := tn.Type().(*types.Named); ok && nt.TypeParams().Len() > 0 {
				continue
			}
			if i, ok := tn.Type().Underlying().(*types.Interface); ok {
				if i.NumMethods() > 0 {
					ifaces = append(ifaces, tn)
				}
			} else {
				named = append(named, tn)
			}
		}
	}
	for _, t := range named {
		ptr := types.NewPointer(t.Type())
		for _, i := range ifaces {
			it := i.Type().Underlying().(*types.Interface)
			if types.Implements(ptr, it) || types.Implements(t.Type(), it) {
				bases[defAt[t.Pos()]+"\t"+defAt[i.Pos()]] = true
			}
		}
	}
}
