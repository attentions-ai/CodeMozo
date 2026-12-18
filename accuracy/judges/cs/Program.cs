// What each name in C# code means, as the C# compiler (Roslyn) sees it.
// Reads .cs and .csproj files as data only: it never runs MSBuild, and never builds or runs the code.
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent). A meaning is file::name, "outside",
// or "value" for locals and parameters.
using System.Reflection;
using System.Text;
using System.Xml;
using System.Xml.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;

var root = Path.GetFullPath(args[0]).TrimEnd('/') + "/";
var outDir = args[1];
Directory.CreateDirectory(outDir);
string Rel(string p) => Path.GetFullPath(p).Substring(root.Length);
bool Inside(string p) => p != null && Path.GetFullPath(p).StartsWith(root);
string[] skipDirs = ["bin", "obj", ".git", "node_modules", "packages"];
bool Skipped(string path) => Rel(path).Split('/').Any(d => skipDirs.Contains(d));

// ---------- projects ----------
XDocument LoadXml(string path) {
    var settings = new XmlReaderSettings { DtdProcessing = DtdProcessing.Ignore, XmlResolver = null };
    try { using var r = XmlReader.Create(path, settings); return XDocument.Load(r); } catch { return null; }
}
IEnumerable<XElement> All(XDocument d, string name) => d?.Descendants().Where(e => e.Name.LocalName == name) ?? [];
string Value(XDocument d, string name) => All(d, name).Select(e => e.Value.Trim()).LastOrDefault(v => v != "");

var projects = Directory.EnumerateFiles(root, "*.csproj", SearchOption.AllDirectories).Where(p => !Skipped(p)).OrderBy(p => p)
    .Select(p => {
        var d = LoadXml(p);
        var dir = Path.GetDirectoryName(p) + "/";
        var name = Path.GetFileNameWithoutExtension(p);
        var proj = new Proj { Path = p, Dir = dir, Names = [name], Root = Value(d, "RootNamespace") is string rn && !rn.Contains("$(") ? rn : name };
        foreach (var key in new[] { "AssemblyName", "PackageId", "RootNamespace" }) {
            var v = Value(d, key);
            if (v != null && !v.Contains("$(")) proj.Names.Add(v);
        }
        proj.ProjRefs = All(d, "ProjectReference").Select(e => (string)e.Attribute("Include")).Where(v => v != null)
            .Select(v => Path.GetFullPath(Path.Combine(dir, v.Replace('\\', '/')))).ToList();
        proj.PkgRefs = All(d, "PackageReference").Select(e => (string)e.Attribute("Include") ?? (string)e.Attribute("Update")).Where(v => v != null).ToList();
        var sdk = (string)d?.Root?.Attribute("Sdk") ?? "";
        proj.Web = sdk.Contains("Web") || sdk.Contains("Razor") || sdk.Contains("BlazorWebAssembly");
        proj.Worker = sdk.Contains("Worker");
        var implicitUsings = Value(d, "ImplicitUsings");
        for (var up = new DirectoryInfo(dir); implicitUsings == null && up != null && Inside(up.FullName + "/"); up = up.Parent) {
            var props = Path.Combine(up.FullName, "Directory.Build.props");
            if (File.Exists(props)) implicitUsings = Value(LoadXml(props), "ImplicitUsings");
        }
        proj.Implicit = implicitUsings is "enable" or "true" or "True" or "Enable";
        foreach (var u in All(d, "Using")) {
            var inc = (string)u.Attribute("Include");
            if (inc == null) continue;
            var alias = (string)u.Attribute("Alias");
            var isStatic = ((string)u.Attribute("Static") ?? "").Equals("true", StringComparison.OrdinalIgnoreCase);
            proj.Usings.Add(alias != null ? $"global using {alias} = global::{inc};" : isStatic ? $"global using static global::{inc};" : $"global using global::{inc};");
        }
        return proj;
    }).ToList();

// Each file belongs to the deepest project folder above it.
var dirs = projects.GroupBy(p => p.Dir).ToDictionary(g => g.Key, g => g.First());
foreach (var file in Directory.EnumerateFiles(root, "*.cs", SearchOption.AllDirectories).Where(f => !Skipped(f)).OrderBy(f => f)) {
    for (var d = Path.GetDirectoryName(file) + "/"; d.Length >= root.Length; d = Path.GetDirectoryName(d.TrimEnd('/')) + "/") {
        if (dirs.TryGetValue(d, out var p)) { p.Files.Add(file); break; }
        if (d == root) break;
    }
}

// Razor views and components, compiled by the Razor generator of the SDK, as the build does.
string[] viewKinds = [".cshtml", ".razor"];
foreach (var file in Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories).Where(f => viewKinds.Contains(Path.GetExtension(f)) && !Skipped(f)).OrderBy(f => f)) {
    for (var d = Path.GetDirectoryName(file) + "/"; d.Length >= root.Length; d = Path.GetDirectoryName(d.TrimEnd('/')) + "/") {
        if (dirs.TryGetValue(d, out var p)) { p.Views.Add(file); break; }
        if (d == root) break;
    }
}
ISourceGenerator razor = null;
try {
    var sdk = Directory.GetDirectories("/usr/share/dotnet/sdk").OrderBy(d => d).Last();
    var asm = Assembly.LoadFrom(Path.Combine(sdk, "Sdks/Microsoft.NET.Sdk.Razor/source-generators/Microsoft.CodeAnalysis.Razor.Compiler.dll"));
    razor = ((IIncrementalGenerator)Activator.CreateInstance(asm.GetType("Microsoft.NET.Sdk.Razor.SourceGenerators.RazorSourceGenerator", true))).AsSourceGenerator();
} catch (Exception e) { Console.Error.WriteLine("no Razor generator: " + e.Message); }

string TargetPath(string rel) => Environment.GetEnvironmentVariable("RAZOR_PATH") switch {
    "plain" => rel.Replace('/', '\\'),
    "slash" => rel,
    "b64slash" => Convert.ToBase64String(Encoding.UTF8.GetBytes(rel)),
    "b64" => Convert.ToBase64String(Encoding.UTF8.GetBytes(rel.Replace('/', '\\'))),
    _ => Convert.ToBase64String(Encoding.UTF8.GetBytes(rel)),
};

// A package that is a project of the code that was read is that project.
bool Minor(Proj p) => Rel(p.Path).ToLowerInvariant() is var r && (r.Contains("test") || r.Contains("sample") || r.Contains("benchmark"));
var byName = new Dictionary<string, Proj>(StringComparer.OrdinalIgnoreCase);
foreach (var p in projects.OrderBy(Minor)) foreach (var n in p.Names) byName.TryAdd(n, p);
var byPath = projects.ToDictionary(p => Path.GetFullPath(p.Path));
IEnumerable<Proj> Deps(Proj p) =>
    p.ProjRefs.Select(r => byPath.GetValueOrDefault(r)).Concat(p.PkgRefs.Select(n => byName.GetValueOrDefault(n))).Where(d => d != null && d != p).Distinct();

// ---------- compilations ----------
string Pack(string name) {
    var top = $"/usr/share/dotnet/packs/{name}";
    if (!Directory.Exists(top)) return null;
    var version = Directory.GetDirectories(top).OrderBy(v => v).LastOrDefault();
    return version == null ? null : Directory.GetDirectories(Path.Combine(version, "ref")).OrderBy(v => v).LastOrDefault();
}
var framework = new[] { "Microsoft.NETCore.App.Ref", "Microsoft.AspNetCore.App.Ref" }.Select(Pack).Where(d => d != null)
    .SelectMany(d => Directory.GetFiles(d, "*.dll")).Select(f => (MetadataReference)MetadataReference.CreateFromFile(f)).ToList();
Console.Error.WriteLine($"{projects.Count} projects, {projects.Sum(p => p.Files.Count)} files, {framework.Count} framework assemblies");

string[] symbols = ["NET", "NETCOREAPP", "NET9_0", "NET5_0_OR_GREATER", "NET6_0_OR_GREATER", "NET7_0_OR_GREATER", "NET8_0_OR_GREATER", "NET9_0_OR_GREATER", "NETCOREAPP3_0_OR_GREATER", "NETCOREAPP3_1_OR_GREATER", "NETSTANDARD2_0_OR_GREATER", "NETSTANDARD2_1_OR_GREATER", "RELEASE"];
var parse = new CSharpParseOptions(LanguageVersion.Preview, preprocessorSymbols: symbols);
var options = new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, nullableContextOptions: NullableContextOptions.Enable, allowUnsafe: true);
string[] plain = ["System", "System.Collections.Generic", "System.IO", "System.Linq", "System.Net.Http", "System.Threading", "System.Threading.Tasks"];
string[] web = ["System.Net.Http.Json", "Microsoft.AspNetCore.Builder", "Microsoft.AspNetCore.Hosting", "Microsoft.AspNetCore.Http", "Microsoft.AspNetCore.Routing", "Microsoft.Extensions.Configuration", "Microsoft.Extensions.DependencyInjection", "Microsoft.Extensions.Hosting", "Microsoft.Extensions.Logging"];

var comps = new Dictionary<Proj, CSharpCompilation>();
var building = new HashSet<Proj>();
CSharpCompilation Build(Proj p) {
    if (comps.TryGetValue(p, out var known)) return known;
    building.Add(p);
    var refs = new List<MetadataReference>(framework);
    foreach (var d in Deps(p)) if (!building.Contains(d)) refs.Add(Build(d).ToMetadataReference());
    var trees = p.Files.Select(f => CSharpSyntaxTree.ParseText(File.ReadAllText(f), parse, f)).ToList();
    var usings = new List<string>(p.Usings);
    if (p.Implicit) usings.AddRange((p.Web ? plain.Concat(web) : p.Worker ? plain.Concat(web.Skip(5)) : plain).Select(u => $"global using global::{u};"));
    if (usings.Count > 0) trees.Add(CSharpSyntaxTree.ParseText(string.Join("\n", usings), parse, "/implicit-usings.cs"));
    var c = CSharpCompilation.Create(p.Names[0] + "_" + comps.Count, trees, refs, options);
    if (razor != null && p.Views.Count > 0) {
        var global = new Dictionary<string, string> {
            ["build_property.RazorLangVersion"] = "9.0", ["build_property.RootNamespace"] = p.Root,
            ["build_property.MSBuildProjectDirectory"] = p.Dir.TrimEnd('/'), ["build_property.GenerateRazorMetadataSourceChecksumAttributes"] = "false",
            ["build_property.SupportLocalizedComponentNames"] = "false", ["build_property.RazorConfiguration"] = "Default",
        };
        var each = p.Views.ToDictionary(v => v, v => new Opts(new() {
            ["build_metadata.AdditionalFiles.TargetPath"] = TargetPath(Path.GetRelativePath(p.Dir, v)),
            ["build_metadata.AdditionalFiles.CssScope"] = "",
        }));
        var driver = CSharpGeneratorDriver.Create([razor], p.Views.Select(v => (AdditionalText)new ViewText(v)), parse, new OptsProvider(new Opts(global), each));
        driver.RunGeneratorsAndUpdateCompilation(c, out var withViews, out var problems);
        foreach (var d in problems.Take(3)) Console.Error.WriteLine($"  razor: {d}");
        c = (CSharpCompilation)withViews;
    }
    building.Remove(p);
    comps[p] = c;
    return c;
}

// ---------- names of definitions ----------
string Own(SyntaxNode n) => n switch {
    ConstructorDeclarationSyntax => "constructor",
    DestructorDeclarationSyntax => "finalize",
    BaseTypeDeclarationSyntax t => t.Identifier.Text,
    DelegateDeclarationSyntax d => d.Identifier.Text,
    MethodDeclarationSyntax m => m.Identifier.Text,
    LocalFunctionStatementSyntax l => l.Identifier.Text,
    PropertyDeclarationSyntax p => p.Identifier.Text,
    EventDeclarationSyntax e => e.Identifier.Text,
    IndexerDeclarationSyntax => "this[]",
    OperatorDeclarationSyntax o => "operator " + o.OperatorToken.Text,
    ConversionOperatorDeclarationSyntax c => "operator " + c.Type,
    _ => null,
};
string KindOf(SyntaxNode n) => n switch {
    InterfaceDeclarationSyntax => "interface",
    EnumDeclarationSyntax => "enum",
    BaseTypeDeclarationSyntax => "class",
    DelegateDeclarationSyntax => "type",
    PropertyDeclarationSyntax p => p.ExpressionBody != null || p.AccessorList?.Accessors.Any(a => a.Body != null || a.ExpressionBody != null) == true ? "function" : "property",
    _ => "function",
};
string DefPath(SyntaxNode n) {
    var own = Own(n);
    if (own == null) return null;
    for (var p = n.Parent; p != null; p = p.Parent) {
        if (p is BaseTypeDeclarationSyntax || p is MethodDeclarationSyntax || p is LocalFunctionStatementSyntax || p is ConstructorDeclarationSyntax || p is PropertyDeclarationSyntax || p is AccessorDeclarationSyntax && false) {
            var outer = DefPath(p);
            if (outer != null) return outer + "." + own;
        }
    }
    return own;
}
string Outermost(SyntaxNode n) {
    var best = "";
    for (var p = n.Parent; p != null; p = p.Parent) {
        var path = Own(p) == null ? null : DefPath(p);
        if (path != null && KindOf(p) == "function") best = path;
    }
    return best;
}

// The symbol's definition in the code that was read: file::name, or "outside"
string Meaning(ISymbol s) {
    if (s == null) return "";
    s = s.OriginalDefinition;
    if (s is IMethodSymbol m) {
        if (m.ReducedFrom != null) s = m.ReducedFrom.OriginalDefinition;
        if (m.MethodKind is MethodKind.PropertyGet or MethodKind.PropertySet or MethodKind.EventAdd or MethodKind.EventRemove) s = m.AssociatedSymbol ?? s;
    }
    if (s is ILocalSymbol or IParameterSymbol or IRangeVariableSymbol or ILabelSymbol or IDiscardSymbol or ITypeParameterSymbol) return "value";
    if (s is INamespaceSymbol) return "namespace";
    var found = new SortedSet<string>();
    foreach (var loc in s.Locations) {
        // Written in a view: the view's file, then the name
        if (loc.IsInSource && !Inside(loc.SourceTree.FilePath) && loc.GetMappedLineSpan() is { HasMappedPath: true } mapped && Inside(mapped.Path)) {
            found.Add(Rel(mapped.Path) + "::" + (s is INamedTypeSymbol ? s.Name : s.ContainingType is { } ct && ct.Locations.All(l => !Inside(l.SourceTree?.FilePath)) ? s.Name : s.ContainingType?.Name + "." + s.Name));
            continue;
        }
        if (!loc.IsInSource || !Inside(loc.SourceTree.FilePath)) { found.Add("outside"); continue; }
        var node = loc.SourceTree.GetRoot().FindNode(loc.SourceSpan);
        while (node != null && Own(node) == null) node = node.Parent is VariableDeclaratorSyntax or VariableDeclarationSyntax or FieldDeclarationSyntax or EventFieldDeclarationSyntax ? node.Parent : node is VariableDeclaratorSyntax ? node.Parent : null;
        string path;
        if (node != null) path = DefPath(node);
        else if (s.ContainingType != null && Inside(loc.SourceTree.FilePath)) {
            // A field, an enum member or an event field: its type, then its name
            var type = loc.SourceTree.GetRoot().FindNode(loc.SourceSpan).Ancestors().OfType<BaseTypeDeclarationSyntax>().FirstOrDefault();
            path = type == null ? null : DefPath(type) + "." + s.Name;
        } else path = null;
        if (s is IMethodSymbol { MethodKind: MethodKind.Constructor or MethodKind.StaticConstructor } && node is BaseTypeDeclarationSyntax t)
            path = DefPath(t) + ".constructor";
        found.Add(path == null ? "value" : Rel(loc.SourceTree.FilePath) + "::" + path);
    }
    return found.Count == 0 ? "outside" : string.Join("|", found);
}

string RefKind(SimpleNameSyntax id) {
    var p = id.Parent;
    if (p is UsingDirectiveSyntax || p is QualifiedNameSyntax && id.Ancestors().Any(a => a is UsingDirectiveSyntax)) return "import";
    SyntaxNode callee = id;
    if (p is MemberAccessExpressionSyntax ma && ma.Name == id) { callee = p; p = p.Parent; }
    else if (p is MemberBindingExpressionSyntax) { callee = p; p = p.Parent; }
    while (p is ParenthesizedExpressionSyntax || p is PostfixUnaryExpressionSyntax { RawKind: (int)SyntaxKind.SuppressNullableWarningExpression }) { callee = p; p = p.Parent; }
    if (p is InvocationExpressionSyntax inv && inv.Expression == callee) return "call";
    SyntaxNode q = id;
    while (q.Parent is QualifiedNameSyntax qn && qn.Right == q || q.Parent is AliasQualifiedNameSyntax) q = q.Parent;
    if (q.Parent is ObjectCreationExpressionSyntax oc && oc.Type == q) return "new";
    if (q.Parent is AttributeSyntax at && at.Name == q) return "new";
    if (id.Ancestors().Any(a => a is TypeSyntax && a is not SimpleNameSyntax || a is BaseListSyntax || a is TypeArgumentListSyntax || a is TypeParameterConstraintClauseSyntax)) return "type";
    if (id.Parent is VariableDeclarationSyntax || id.Parent is ParameterSyntax || id.Parent is MethodDeclarationSyntax || id.Parent is PropertyDeclarationSyntax || id.Parent is TypeOfExpressionSyntax || id.Parent is CastExpressionSyntax c && c.Type == id) return "type";
    return "ref";
}

// ---------- write ----------
using var defs = new StreamWriter(Path.Combine(outDir, "defs.tsv"));
using var refs = new StreamWriter(Path.Combine(outDir, "refs.tsv"));
using var bases = new StreamWriter(Path.Combine(outDir, "bases.tsv"));
var counts = new Dictionary<string, int>();
foreach (var p in projects) {
    var comp = Build(p);
    foreach (var tree in comp.SyntaxTrees.Where(t => Inside(t.FilePath))) {
        var model = comp.GetSemanticModel(tree);
        var file = Rel(tree.FilePath);
        var lineOf = (int pos) => tree.GetLineSpan(new Microsoft.CodeAnalysis.Text.TextSpan(pos, 0)).StartLinePosition.Line + 1;
        foreach (var n in tree.GetRoot().DescendantNodes()) {
            var path = Own(n) == null ? null : DefPath(n);
            if (path != null) {
                var at = n switch { BaseTypeDeclarationSyntax t => t.Identifier, MethodDeclarationSyntax m => m.Identifier, ConstructorDeclarationSyntax c => c.Identifier, PropertyDeclarationSyntax pr => pr.Identifier, LocalFunctionStatementSyntax l => l.Identifier, DelegateDeclarationSyntax d => d.Identifier, EventDeclarationSyntax e => e.Identifier, _ => n.GetFirstToken() };
                var start = n.GetFirstToken().SpanStart;
                var withoutAttributes = n.ChildTokens().FirstOrDefault().SpanStart;
                defs.WriteLine($"{file}\t{path}\t{KindOf(n)}\t{lineOf(at.SpanStart)}\t{lineOf(n is MemberDeclarationSyntax md && md.AttributeLists.Count > 0 ? md.AttributeLists.Last().Span.End + 1 : start)}\t{lineOf(n.Span.End)}");
                if (n is TypeDeclarationSyntax td && td.BaseList != null) {
                    foreach (var b in td.BaseList.Types) {
                        var meaning = Meaning(model.GetSymbolInfo(b.Type).Symbol);
                        if (meaning.Contains("::")) bases.WriteLine($"{file}::{path}\t{meaning}");
                    }
                }
            }
            if (n is VariableDeclaratorSyntax v && n.Parent?.Parent is FieldDeclarationSyntax or EventFieldDeclarationSyntax) {
                var type = n.Ancestors().OfType<BaseTypeDeclarationSyntax>().FirstOrDefault();
                if (type != null) defs.WriteLine($"{file}\t{DefPath(type)}.{v.Identifier.Text}\tfield\t{lineOf(v.Identifier.SpanStart)}\t{lineOf(n.Parent.Parent.SpanStart)}\t{lineOf(n.Parent.Parent.Span.End)}");
            }
            if (n is EnumMemberDeclarationSyntax em) {
                var type = n.Ancestors().OfType<BaseTypeDeclarationSyntax>().First();
                defs.WriteLine($"{file}\t{DefPath(type)}.{em.Identifier.Text}\tmember\t{lineOf(em.Identifier.SpanStart)}\t{lineOf(em.SpanStart)}\t{lineOf(em.Span.End)}");
            }
            if (n is ConstructorInitializerSyntax init) {
                var meaning = Meaning(model.GetSymbolInfo(init).Symbol);
                var pos = init.ThisOrBaseKeyword;
                var ls = tree.GetLineSpan(pos.Span).StartLinePosition;
                refs.WriteLine($"{file}\t{ls.Line + 1}\t{ls.Character}\tconstructor\tcall\t{Outermost(init)}\t{meaning}");
            }
            if (n is SimpleNameSyntax id) {
                if (id.IsVar || id.Parent is NameColonSyntax || id.Parent is NameEqualsSyntax ne && ne.Parent is not UsingDirectiveSyntax) continue;
                var info = model.GetSymbolInfo(id);
                var sym = info.Symbol ?? (info.CandidateSymbols.Length == 1 ? info.CandidateSymbols[0] : null);
                if (sym == null && info.CandidateSymbols.Length > 1) sym = info.CandidateSymbols.Select(c => c.OriginalDefinition).Distinct(SymbolEqualityComparer.Default).Count() == 1 ? info.CandidateSymbols[0] : null;
                if (sym is IMethodSymbol { MethodKind: MethodKind.Constructor } ctor && (id.Parent is AttributeSyntax || id.Parent is QualifiedNameSyntax { Parent: AttributeSyntax })) sym = ctor.ContainingType;
                var meaning = Meaning(sym);
                if (meaning == "namespace") continue;
                var kind = RefKind(id);
                if (kind == "import" && sym is not INamedTypeSymbol) continue;
                var ls = tree.GetLineSpan(id.Identifier.Span).StartLinePosition;
                refs.WriteLine($"{file}\t{ls.Line + 1}\t{ls.Character}\t{id.Identifier.Text}\t{kind}\t{Outermost(id)}\t{meaning}");
                counts[meaning == "" ? "unknown" : meaning.Contains("::") ? "code" : meaning] = counts.GetValueOrDefault(meaning == "" ? "unknown" : meaning.Contains("::") ? "code" : meaning) + 1;
            }
        }
    }
    // The code of views: each use at its place in the view. A view's own code is one function, "render".
    var seen = new HashSet<string>();
    foreach (var view in p.Views) {
        var lines = File.ReadAllLines(view).Length;
        defs.WriteLine($"{Rel(view)}\trender\tfunction\t1\t1\t{Math.Max(1, lines)}");
    }
    foreach (var tree in comp.SyntaxTrees.Where(t => !Inside(t.FilePath) && t.FilePath.EndsWith(".g.cs"))) {
        var model = comp.GetSemanticModel(tree);
        (string, int, int) Place(TextSpan span) {
            if (tree.GetLineVisibility(span.Start) != LineVisibility.Visible) return (null, 0, 0);
            var ms = tree.GetMappedLineSpan(span);
            return ms.HasMappedPath && Inside(ms.Path) && viewKinds.Contains(Path.GetExtension(ms.Path)) ? (Rel(ms.Path), ms.StartLinePosition.Line + 1, ms.StartLinePosition.Character) : (null, 0, 0);
        }
        string OuterInView(SyntaxNode n) {
            var m = n.Ancestors().LastOrDefault(a => a is BaseMethodDeclarationSyntax or PropertyDeclarationSyntax or LocalFunctionStatementSyntax && a.Parent is not BlockSyntax);
            var name = m switch { MethodDeclarationSyntax md => md.Identifier, PropertyDeclarationSyntax pd => pd.Identifier, _ => default };
            return name != default && Place(name.Span).Item1 != null ? name.Text : "render";
        }
        foreach (var n in tree.GetRoot().DescendantNodes()) {
            if (n is MethodDeclarationSyntax or PropertyDeclarationSyntax && Own(n) is string own) {
                var at = n is MethodDeclarationSyntax md ? md.Identifier : ((PropertyDeclarationSyntax)n).Identifier;
                var (vf, vl, _) = Place(at.Span);
                if (vf != null) {
                    var (_, endLine, _) = Place(new TextSpan(n.Span.End - 1, 0));
                    defs.WriteLine($"{vf}\t{own}\t{KindOf(n)}\t{vl}\t{vl}\t{Math.Max(vl, endLine)}");
                }
            }
            if (n is not SimpleNameSyntax id || id.IsVar || id.Parent is NameColonSyntax || id.Parent is NameEqualsSyntax) continue;
            var (file, line, col) = Place(id.Identifier.Span);
            if (file == null || !seen.Add($"{file}:{line}:{col}:{id.Identifier.Text}")) continue;
            var info = model.GetSymbolInfo(id);
            var sym = info.Symbol ?? (info.CandidateSymbols.Length == 1 ? info.CandidateSymbols[0] : null);
            var meaning = Meaning(sym);
            if (meaning == "namespace") continue;
            var kind = RefKind(id);
            if (kind == "import" && sym is not INamedTypeSymbol) continue;
            refs.WriteLine($"{file}\t{line}\t{col}\t{id.Identifier.Text}\t{kind}\t{OuterInView(id)}\t{meaning}");
            var key = meaning == "" ? "unknown" : meaning.Contains("::") ? "view code" : "view " + meaning;
            counts[key] = counts.GetValueOrDefault(key) + 1;
        }
    }
    var errors = comp.GetDiagnostics().Count(d => d.Severity == DiagnosticSeverity.Error);
    Console.Error.WriteLine($"{Rel(p.Path)}: {p.Files.Count} files, {p.Views.Count} views, {errors} errors");
}
Console.Error.WriteLine(string.Join(", ", counts.OrderBy(c => c.Key).Select(c => $"{c.Key} {c.Value}")));

class Proj {
    public string Path, Dir, Root;
    public List<string> Names = [], ProjRefs = [], PkgRefs = [], Usings = [], Files = [], Views = [];
    public bool Web, Worker, Implicit;
}

class ViewText(string path) : AdditionalText {
    public override string Path => path;
    public override SourceText GetText(CancellationToken cancel = default) => SourceText.From(File.ReadAllText(path), Encoding.UTF8);
}
class Opts(Dictionary<string, string> values) : AnalyzerConfigOptions {
    public override bool TryGetValue(string key, out string value) => values.TryGetValue(key, out value);
}
class OptsProvider(Opts global, Dictionary<string, Opts> each) : AnalyzerConfigOptionsProvider {
    public override AnalyzerConfigOptions GlobalOptions => global;
    public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => new Opts([]);
    public override AnalyzerConfigOptions GetOptions(AdditionalText text) => each.GetValueOrDefault(text.Path) ?? new Opts([]);
}
