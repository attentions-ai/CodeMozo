// The Java judge: what javac says each name means. It parses and type-checks only. It never builds,
// never runs annotation processors, and never runs the code it reads.
//
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent). A meaning is file::Name for code in
// the corpus, "outside" for the JDK and missing libraries that javac still knows, "value" for a
// local, and empty when javac does not know.
import com.sun.source.tree.*;
import com.sun.source.util.*;
import javax.lang.model.element.*;
import javax.lang.model.type.TypeKind;
import javax.tools.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import java.util.stream.*;

public class Judge {
    static Path corpus;
    static PrintWriter defs, refs, bases;

    static final class Module {
        Path dir;
        String artifact;
        Set<String> needs = new TreeSet<>();
        List<Path> files = new ArrayList<>();
        Set<Path> mainRoots = new TreeSet<>();
        List<Module> uses = new ArrayList<>();
    }

    static String read(Path p) {
        try { return Files.readString(p, StandardCharsets.UTF_8); } catch (IOException e) {
            try { return new String(Files.readAllBytes(p), StandardCharsets.ISO_8859_1); } catch (IOException x) { return ""; }
        }
    }

    static String strip(String text, String tag) {
        return text.replaceAll("(?s)<" + tag + ">.*?</" + tag + ">", "");
    }

    static final Pattern PACKAGE = Pattern.compile("(?m)^\\s*package\\s+([\\w.]+)\\s*;");

    public static void main(String[] args) throws Exception {
        corpus = Path.of(args[0]).toRealPath();
        Path out = Path.of(args[1]);
        List<Path> all;
        try (Stream<Path> s = Files.walk(corpus)) {
            all = s.filter(p -> p.toString().endsWith(".java") && Files.isRegularFile(p))
                .filter(p -> !p.getFileName().toString().equals("module-info.java"))
                .sorted().collect(Collectors.toList());
        }
        // Modules: each folder with a build file
        Map<Path, Module> modules = new TreeMap<>();
        try (Stream<Path> s = Files.walk(corpus)) {
            for (Path p : s.filter(p -> Set.of("pom.xml", "build.gradle", "build.gradle.kts").contains(p.getFileName().toString())).collect(Collectors.toList())) {
                Module m = modules.computeIfAbsent(p.getParent(), d -> { Module x = new Module(); x.dir = d; return x; });
                String text = read(p);
                if (p.getFileName().toString().equals("pom.xml")) {
                    String own = strip(strip(strip(strip(text, "parent"), "dependencyManagement"), "build"), "reporting");
                    Matcher a = Pattern.compile("<artifactId>\\s*([^<\\s]+)\\s*</artifactId>").matcher(own);
                    if (a.find() && m.artifact == null) m.artifact = a.group(1);
                    Matcher d = Pattern.compile("(?s)<dependency>.*?<artifactId>\\s*([^<\\s]+)\\s*</artifactId>.*?</dependency>").matcher(strip(text, "dependencyManagement"));
                    while (d.find()) m.needs.add(d.group(1));
                } else {
                    if (m.artifact == null) m.artifact = p.getParent().getFileName().toString();
                    Matcher d = Pattern.compile("project\\(\\s*['\"]:?([\\w:-]+)['\"]\\s*\\)").matcher(text);
                    while (d.find()) { String n = d.group(1); m.needs.add(n.substring(n.lastIndexOf(':') + 1)); }
                    Matcher g = Pattern.compile("['\"][\\w.-]+:([\\w.-]+):[^'\"]*['\"]").matcher(text);
                    while (g.find()) m.needs.add(g.group(1));
                }
            }
        }
        // Each file belongs to the deepest module around it, or to its repository.
        for (Path f : all) {
            Path dir = f.getParent();
            Module m = null;
            while (dir != null && dir.startsWith(corpus) && !dir.equals(corpus)) {
                if ((m = modules.get(dir)) != null) break;
                dir = dir.getParent();
            }
            if (m == null) {
                Path repo = corpus.resolve(corpus.relativize(f).getName(0));
                m = modules.computeIfAbsent(repo, d -> { Module x = new Module(); x.dir = d; x.artifact = d.getFileName().toString(); return x; });
            }
            m.files.add(f);
            Matcher pk = PACKAGE.matcher(read(f));
            Path root = f.getParent();
            if (pk.find()) {
                for (int i = pk.group(1).split("\\.").length; i > 0 && root != null; i--) root = root.getParent();
            }
            if (root != null && !rel(root).matches(".*(^|/)(test|tests|it|jmh|benchmark|benchmarks|examples?|samples?)(/.*|$)")) m.mainRoots.add(root);
        }
        // What each module uses: modules of the corpus named by its dependencies. Main code wins over
        // test, sample and benchmark copies.
        Map<String, List<Module>> byName = new HashMap<>();
        for (Module m : modules.values()) if (m.artifact != null) byName.computeIfAbsent(m.artifact, k -> new ArrayList<>()).add(m);
        for (Module m : modules.values()) {
            for (String n : m.needs) {
                List<Module> c = byName.getOrDefault(n, List.of()).stream().filter(x -> x != m).sorted(Comparator.comparing(x -> rel(x.dir).matches(".*(test|sample|bench|example).*") ? 1 : 0)).collect(Collectors.toList());
                if (!c.isEmpty()) m.uses.add(c.get(0));
            }
        }
        Files.createDirectories(out);
        defs = new PrintWriter(Files.newBufferedWriter(out.resolve("defs.tsv")));
        refs = new PrintWriter(Files.newBufferedWriter(out.resolve("refs.tsv")));
        bases = new PrintWriter(Files.newBufferedWriter(out.resolve("bases.tsv")));
        Map<String, Integer> counts = new TreeMap<>();
        for (Module m : modules.values()) {
            if (m.files.isEmpty()) continue;
            // The module's own files, and the main code of every module it uses, also through others
            Set<Module> seen = new LinkedHashSet<>();
            Deque<Module> todo = new ArrayDeque<>(m.uses);
            while (!todo.isEmpty()) { Module x = todo.pop(); if (x != m && seen.add(x)) todo.addAll(x.uses); }
            Map<String, Path> byClass = new LinkedHashMap<>();
            for (Path f : m.files) byClass.putIfAbsent(classKey(f), f);
            for (Module x : seen) for (Path f : x.files) if (x.mainRoots.stream().anyMatch(f::startsWith)) byClass.putIfAbsent(classKey(f), f);
            int errors = judge(new ArrayList<>(byClass.values()), new HashSet<>(m.files), counts);
            System.err.println(rel(m.dir) + ": " + m.files.size() + " files, uses " + seen.stream().map(x -> x.artifact).collect(Collectors.joining(",")) + ", " + errors + " errors");
        }
        defs.close(); refs.close(); bases.close();
        System.err.println(counts);
    }

    static String classKey(Path f) {
        Matcher pk = PACKAGE.matcher(read(f));
        return (pk.find() ? pk.group(1) + "." : "") + f.getFileName();
    }

    static String rel(Path p) {
        return corpus.relativize(p).toString().replace('\\', '/');
    }

    static int judge(List<Path> files, Set<Path> own, Map<String, Integer> counts) throws IOException {
        JavaCompiler jc = ToolProvider.getSystemJavaCompiler();
        int[] errors = {0};
        try (StandardJavaFileManager fm = jc.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            List<String> opts = List.of("-proc:none", "-implicit:none", "-nowarn", "-Xlint:none", "-encoding", "UTF-8",
                "-XDshould-stop.ifError=FLOW", "-XDshould-stop.ifNoError=FLOW", "-sourcepath", "", "-classpath", "", "-Xmaxerrs", "1");
            JavacTask task = (JavacTask) jc.getTask(Writer.nullWriter(), fm, d -> { if (d.getKind() == Diagnostic.Kind.ERROR) errors[0]++; }, opts, null, fm.getJavaFileObjectsFromPaths(files));
            Iterable<? extends CompilationUnitTree> units = task.parse();
            task.analyze();
            Trees trees = Trees.instance(task);
            for (CompilationUnitTree unit : units) {
                Path f = Path.of(unit.getSourceFile().toUri());
                if (own.contains(f)) new Scanner(trees, unit, counts).scan(unit, null);
            }
        }
        return errors[0];
    }

    /** The name of a definition, as Outer.Inner.method, or null inside a local or anonymous class */
    static String qual(Element e) {
        if (e == null) return null;
        switch (e.getKind()) {
            case PACKAGE: return "";
            case CLASS, INTERFACE, ENUM, RECORD, ANNOTATION_TYPE: {
                TypeElement t = (TypeElement) e;
                if (t.getNestingKind() == NestingKind.LOCAL || t.getNestingKind() == NestingKind.ANONYMOUS) return null;
                String up = qual(e.getEnclosingElement());
                return up == null ? null : up.isEmpty() ? t.getSimpleName().toString() : up + "." + t.getSimpleName();
            }
            case CONSTRUCTOR: { String c = qual(e.getEnclosingElement()); return c == null ? null : c + ".constructor"; }
            case METHOD, FIELD, ENUM_CONSTANT: { String c = qual(e.getEnclosingElement()); return c == null ? null : c + "." + e.getSimpleName(); }
            default: return null;
        }
    }

    static final class Scanner extends TreePathScanner<Void, Void> {
        final Trees trees; final CompilationUnitTree unit; final SourcePositions sp; final String file; final String text; final Map<String, Integer> counts;
        boolean inImport;

        Scanner(Trees trees, CompilationUnitTree unit, Map<String, Integer> counts) {
            this.trees = trees; this.unit = unit; this.sp = trees.getSourcePositions(); this.counts = counts;
            this.file = rel(Path.of(unit.getSourceFile().toUri()));
            String t; try { t = unit.getSourceFile().getCharContent(true).toString(); } catch (IOException e) { t = ""; }
            this.text = t;
        }

        int line(long pos) { return (int) unit.getLineMap().getLineNumber(pos); }
        int col(long pos) { return (int) unit.getLineMap().getColumnNumber(pos) - 1; }
        long start(Tree t) { return sp.getStartPosition(unit, t); }
        long end(Tree t) { return sp.getEndPosition(unit, t); }

        /** Where a name is written after a position */
        long find(long from, long to, String regex) {
            if (from < 0) return -1;
            Matcher m = Pattern.compile(regex).matcher(text);
            m.region((int) Math.min(from, text.length()), (int) Math.min(Math.max(to, from), text.length()));
            return m.find() ? m.start(1) : -1;
        }

        String meaning(Element e) {
            if (e == null) return "";
            switch (e.getKind()) {
                case LOCAL_VARIABLE, PARAMETER, EXCEPTION_PARAMETER, RESOURCE_VARIABLE, BINDING_VARIABLE, TYPE_PARAMETER: return "value";
                default: break;
            }
            if (e.asType() != null && e.asType().getKind() == TypeKind.ERROR) return "";
            // A constructor stands for its class: javac writes one that is not in the code.
            Element named = e.getKind() == ElementKind.CONSTRUCTOR ? e.getEnclosingElement() : e;
            TreePath p = trees.getPath(named);
            // The methods that a record gets for its parts are not in the code either.
            if (p == null && e.getKind() == ElementKind.METHOD && e.getEnclosingElement().getKind() == ElementKind.RECORD && trees.getPath(e.getEnclosingElement()) != null) {
                String up = qual(e.getEnclosingElement());
                TreePath r = trees.getPath(e.getEnclosingElement());
                return up == null ? "" : rel(Path.of(r.getCompilationUnit().getSourceFile().toUri())) + "::" + up + "." + e.getSimpleName();
            }
            if (p == null) return "outside";
            String q = qual(named);
            if (q == null) return "";
            return rel(Path.of(p.getCompilationUnit().getSourceFile().toUri())) + "::" + q;
        }

        String outermost() {
            String found = "";
            for (TreePath p = getCurrentPath(); p != null; p = p.getParentPath()) {
                if (p.getLeaf() instanceof MethodTree) {
                    String q = qual(trees.getElement(p));
                    if (q != null) found = q;
                }
            }
            return found;
        }

        void use(long pos, String name, String kind, Element e) {
            if (pos < 0) return;
            String m = meaning(e);
            counts.merge(kind + " " + (m.contains("::") ? "code" : m.isEmpty() ? "unknown" : m), 1, Integer::sum);
            refs.println(file + "\t" + line(pos) + "\t" + col(pos) + "\t" + name + "\t" + kind + "\t" + outermost() + "\t" + m);
        }

        void define(Tree t, Element e, String kind, long namePos) {
            String q = qual(e);
            if (q == null || namePos < 0) return;
            defs.println(file + "\t" + q + "\t" + kind + "\t" + line(namePos) + "\t" + line(start(t)) + "\t" + line(end(t)));
        }

        @Override public Void visitImport(ImportTree t, Void v) {
            inImport = true;
            Tree q = t.getQualifiedIdentifier();
            if (q instanceof MemberSelectTree ms && !ms.getIdentifier().contentEquals("*")) {
                Element e = trees.getElement(new TreePath(getCurrentPath(), q));
                if (e != null && e.getKind() != ElementKind.PACKAGE) use(end(q) - ms.getIdentifier().length(), ms.getIdentifier().toString(), "import", e);
            }
            inImport = false;
            return null;
        }

        @Override public Void visitPackage(PackageTree t, Void v) { return null; }

        @Override public Void visitClass(ClassTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            String kw = switch (t.getKind()) { case INTERFACE -> "interface"; case ENUM -> "enum"; case RECORD -> "record"; case ANNOTATION_TYPE -> "@\\s*interface"; default -> "class"; };
            long at = t.getSimpleName().length() == 0 ? -1 : find(end(t.getModifiers()) < 0 ? start(t) : Math.max(start(t), end(t.getModifiers())), end(t), "\\b" + kw + "\\s+(" + Pattern.quote(t.getSimpleName().toString()) + ")\\b");
            define(t, e, "class", at);
            String me = qual(e);
            if (me != null) {
                List<Tree> parents = new ArrayList<>(t.getImplementsClause());
                if (t.getExtendsClause() != null) parents.add(t.getExtendsClause());
                for (Tree b : parents) {
                    Tree raw = b instanceof ParameterizedTypeTree pt ? pt.getType() : b;
                    String m = meaning(trees.getElement(new TreePath(getCurrentPath(), raw)));
                    if (m.contains("::")) bases.println(file + "::" + me + "\t" + m);
                }
            }
            return super.visitClass(t, v);
        }

        @Override public Void visitMethod(MethodTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            if (e != null) {
                boolean ctor = e.getKind() == ElementKind.CONSTRUCTOR;
                String name = ctor ? e.getEnclosingElement().getSimpleName().toString() : t.getName().toString();
                long from = t.getReturnType() != null ? end(t.getReturnType()) : Math.max(start(t), end(t.getModifiers()));
                long at = find(from, end(t), "\\b(" + Pattern.quote(name) + ")\\s*\\(");
                // A record's compact constructor has no parentheses.
                if (at < 0 && ctor) at = find(from, end(t), "\\b(" + Pattern.quote(name) + ")\\b");
                // A generated constructor has no place of its own.
                if (start(t) >= 0 && end(t) > start(t)) define(t, e, "function", at);
            }
            return super.visitMethod(t, v);
        }

        @Override public Void visitVariable(VariableTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            if (e != null && (e.getKind() == ElementKind.FIELD || e.getKind() == ElementKind.ENUM_CONSTANT)) {
                long from = t.getType() != null && end(t.getType()) > 0 ? end(t.getType()) : start(t);
                define(t, e, e.getKind() == ElementKind.FIELD ? "field" : "member", find(from, end(t) < 0 ? from + 200 : end(t) + 1, "\\b(" + Pattern.quote(t.getName().toString()) + ")\\b"));
            }
            return super.visitVariable(t, v);
        }

        boolean isCallee(Tree t) {
            Tree parent = getCurrentPath().getParentPath().getLeaf();
            return parent instanceof MethodInvocationTree mi && mi.getMethodSelect() == t;
        }

        boolean isNewClass(Tree t) {
            TreePath up = getCurrentPath().getParentPath();
            Tree parent = up.getLeaf();
            if (parent instanceof ParameterizedTypeTree pt && pt.getType() == t) { up = up.getParentPath(); parent = up.getLeaf(); t = pt; }
            return parent instanceof NewClassTree nc && nc.getIdentifier() == t;
        }

        String kindOf(Element e) {
            if (e == null) return "ref";
            return switch (e.getKind()) {
                case CLASS, INTERFACE, ENUM, RECORD, ANNOTATION_TYPE, TYPE_PARAMETER -> "type";
                default -> "ref";
            };
        }

        @Override public Void visitMethodInvocation(MethodInvocationTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            ExpressionTree sel = t.getMethodSelect();
            String name; long pos;
            if (sel instanceof MemberSelectTree ms) { name = ms.getIdentifier().toString(); pos = end(sel) - name.length(); }
            else { name = sel.toString(); pos = start(sel); }
            if (name.equals("this") || name.equals("super")) name = "constructor";
            use(pos, name, "call", e);
            return super.visitMethodInvocation(t, v);
        }

        @Override public Void visitNewClass(NewClassTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            Tree id = t.getIdentifier();
            Tree raw = id instanceof ParameterizedTypeTree pt ? pt.getType() : id;
            String name = raw instanceof MemberSelectTree ms ? ms.getIdentifier().toString() : raw.toString();
            long pos = raw instanceof MemberSelectTree ? end(raw) - name.length() : start(raw);
            // An anonymous class: the constructor of its parent
            if (e != null && e.getKind() == ElementKind.CONSTRUCTOR && e.getEnclosingElement() instanceof TypeElement te && te.getNestingKind() == NestingKind.ANONYMOUS) {
                Element parent = trees.getElement(new TreePath(new TreePath(getCurrentPath(), id), raw));
                e = parent;
            }
            use(pos, name, "new", e);
            return super.visitNewClass(t, v);
        }

        @Override public Void visitIdentifier(IdentifierTree t, Void v) {
            if (inImport || isCallee(t) || isNewClass(t)) return null;
            Element e = trees.getElement(getCurrentPath());
            if (e != null && e.getKind() == ElementKind.PACKAGE) return null;
            String n = t.getName().toString();
            if (n.equals("this") || n.equals("super")) return null;
            use(start(t), n, kindOf(e), e);
            return null;
        }

        @Override public Void visitMemberSelect(MemberSelectTree t, Void v) {
            if (inImport) return null;
            boolean skip = isCallee(t) || isNewClass(t);
            String n = t.getIdentifier().toString();
            if (!skip && !n.equals("class") && !n.equals("this") && !n.equals("super")) {
                Element e = trees.getElement(getCurrentPath());
                if (e == null || e.getKind() != ElementKind.PACKAGE) use(end(t) - n.length(), n, kindOf(e), e);
            }
            return super.visitMemberSelect(t, v);
        }

        @Override public Void visitMemberReference(MemberReferenceTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            String n = t.getName().toString();
            use(end(t) - n.length(), n.equals("<init>") ? "new" : n, "ref", e);
            return super.visitMemberReference(t, v);
        }
    }
}
