// The Groovy judge: what the Groovy compiler says each name means. It reads the code up to the
// canonicalization phase and runs Groovy's static type checker on it. It writes no classes, never runs
// Gradle or Maven, and never runs the code it reads.
//
// These settings keep the code from running while it is read. Keep them.
// - Every global AST transformation is off, so @Grab downloads nothing.
// - The ASTTest transformation, which runs code of the file it reads, cannot be loaded.
// - The class path holds only the JDK, Groovy's jars and the judge, and the compiler looks for no
//   source file on it. So no AST transformation and no type checking extension of the code is loaded.
//
// Writes defs.tsv (file, name, kind, line, start, end), refs.tsv (file, line, column, name, kind,
// outermost function, meaning) and bases.tsv (class, parent), as the Java judge. A meaning is
// file::Name for code in the corpus, "outside" for the JDK and Groovy, "value" for a local, and empty
// when the compiler does not know, as for a class of a library that is not in the corpus.
//
// Each module, a folder with a build file, is read with the main code of all the other modules. Only
// the uses in its .groovy files are judged. Its .java files are read with Groovy's parser, so that
// Groovy code can name their classes; one that the parser cannot read is left out.
import groovy.lang.GroovyClassLoader;
import org.codehaus.groovy.ast.*;
import org.codehaus.groovy.ast.decompiled.DecompiledClassNode;
import org.codehaus.groovy.ast.expr.*;
import org.codehaus.groovy.ast.stmt.*;
import org.codehaus.groovy.control.*;
import org.codehaus.groovy.transform.stc.ExtensionMethodNode;
import org.codehaus.groovy.transform.stc.StaticTypeCheckingVisitor;
import org.codehaus.groovy.transform.stc.StaticTypesMarker;
import org.codehaus.groovy.transform.trait.Traits;
import java.io.*;
import java.lang.reflect.Modifier;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import java.util.stream.*;

public class Judge {
    static Path corpus;
    static PrintWriter defs, refs, bases;
    static final Set<String> GLOBAL = new TreeSet<>();
    static final Pattern PACKAGE = Pattern.compile("(?m)^\\s*package\\s+([\\w.]+)");
    static final Pattern TESTS = Pattern.compile(".*(^|/)(test|tests|it|integTest|integrationTest|functionalTest|jmh|benchmarks?|examples?|samples?)(/.*|$)");
    static final Set<String> BUILD_FILES = Set.of("pom.xml", "build.gradle", "build.gradle.kts");

    static final class Module {
        Path dir;
        List<Path> files = new ArrayList<>();
        Set<Path> mainRoots = new TreeSet<>();
    }

    /** Errors are kept and never stop the compiler: the code may use libraries that are not here. */
    static final class Lenient extends ErrorCollector {
        Lenient(CompilerConfiguration c) { super(c); }
        @Override protected void failIfErrors() {}
    }

    /** A class loader that never compiles a source file it finds, and will not load ASTTest. */
    static final class Guard extends GroovyClassLoader {
        Guard(ClassLoader parent, CompilerConfiguration c) {
            super(parent, c);
            setResourceLoader(name -> null);
        }
        static boolean denied(String name) {
            return name.endsWith(".ASTTestTransformation") || name.startsWith("org.codehaus.groovy.macro.")
                || name.startsWith("org.apache.groovy.macro.");
        }
        @Override public Class loadClass(String name, boolean lookupScriptFiles, boolean preferClassOverScript, boolean resolve) throws ClassNotFoundException {
            if (denied(name)) throw new ClassNotFoundException(name);
            return super.loadClass(name, false, true, resolve);
        }
        @Override public Class loadClass(String name, boolean lookupScriptFiles, boolean preferClassOverScript) throws ClassNotFoundException {
            return loadClass(name, false, true, false);
        }
        @Override protected Class loadClass(String name, boolean resolve) throws ClassNotFoundException {
            return loadClass(name, false, true, resolve);
        }
    }

    static final class Unit extends CompilationUnit {
        Unit(CompilerConfiguration c, GroovyClassLoader loader, GroovyClassLoader transforms) {
            super(c, null, loader, transforms);
            this.errorCollector = new Lenient(c);
        }
        int errors() { return getErrorCollector().getErrorCount(); }
    }

    static CompilerConfiguration config() {
        CompilerConfiguration c = new CompilerConfiguration();
        c.setTolerance(Integer.MAX_VALUE);
        c.setClasspathList(List.of());
        c.setDisabledGlobalASTTransformations(GLOBAL);
        c.setSourceEncoding("UTF-8");
        return c;
    }

    static Unit unit() {
        CompilerConfiguration c = config();
        ClassLoader parent = Judge.class.getClassLoader();
        Unit u = new Unit(c, new Guard(parent, c), new Guard(parent, c));
        u.addPhaseOperation(Judge::stripAstTest, Phases.CONVERSION);
        return u;
    }

    static String read(Path p) {
        try { return Files.readString(p, StandardCharsets.UTF_8); } catch (IOException e) {
            try { return new String(Files.readAllBytes(p), StandardCharsets.ISO_8859_1); } catch (IOException x) { return ""; }
        }
    }

    static String rel(Path p) {
        return corpus.relativize(p).toString().replace('\\', '/');
    }

    public static void main(String[] args) throws Exception {
        corpus = Path.of(args[0]).toRealPath();
        Path out = Path.of(args[1]);
        // Every global AST transformation that the class path offers is turned off.
        for (String res : List.of("META-INF/services/org.codehaus.groovy.transform.ASTTransformation", "META-INF/groovy/org.codehaus.groovy.transform.ASTTransformation")) {
            for (URL url : Collections.list(Judge.class.getClassLoader().getResources(res))) {
                try (BufferedReader r = new BufferedReader(new InputStreamReader(url.openStream(), StandardCharsets.UTF_8))) {
                    r.lines().map(String::trim).filter(l -> !l.isEmpty() && !l.startsWith("#")).forEach(GLOBAL::add);
                }
            }
        }
        System.err.println("global AST transformations turned off: " + GLOBAL);
        List<Path> all;
        try (Stream<Path> s = Files.walk(corpus)) {
            all = s.filter(p -> (p.toString().endsWith(".groovy") || p.toString().endsWith(".java")) && Files.isRegularFile(p))
                .filter(p -> !p.getFileName().toString().equals("module-info.java") && !p.getFileName().toString().equals("package-info.java"))
                .sorted().collect(Collectors.toList());
        }
        Files.createDirectories(out);
        defs = new PrintWriter(Files.newBufferedWriter(out.resolve("defs.tsv")));
        refs = new PrintWriter(Files.newBufferedWriter(out.resolve("refs.tsv")));
        bases = new PrintWriter(Files.newBufferedWriter(out.resolve("bases.tsv")));
        // Each file is parsed alone first: one that Groovy's parser cannot read is left out. The
        // definitions are written from what the parser read, before any transformation.
        List<Path> files = new ArrayList<>();
        int left = 0;
        for (Path f : all) {
            Unit u = unit();
            SourceUnit su = u.addSource(f.toFile());
            try { u.compile(Phases.CONVERSION); } catch (Throwable t) { /* counted below */ }
            // A file that the parser read keeps its place, also when Groovy finds another error in it.
            if (su.getAST() == null || su.getAST().getClasses().isEmpty() && u.errors() > 0) {
                left++;
                if (f.toString().endsWith(".groovy")) System.err.println("cannot read " + rel(f) + ": " + firstError(u));
                continue;
            }
            files.add(f);
            define(f, su.getAST());
        }
        System.err.println(files.size() + " files read, " + left + " left out");
        // Modules: each folder with a build file. A file belongs to the deepest one around it, or to
        // its repository.
        Map<Path, Module> modules = new TreeMap<>();
        try (Stream<Path> s = Files.walk(corpus)) {
            for (Path p : s.filter(p -> BUILD_FILES.contains(p.getFileName().toString())).collect(Collectors.toList())) {
                modules.computeIfAbsent(p.getParent(), d -> { Module x = new Module(); x.dir = d; return x; });
            }
        }
        for (Path f : files) {
            Path dir = f.getParent();
            Module m = null;
            while (dir != null && dir.startsWith(corpus) && !dir.equals(corpus)) {
                if ((m = modules.get(dir)) != null) break;
                dir = dir.getParent();
            }
            if (m == null) {
                Path repo = corpus.resolve(corpus.relativize(f).getName(0));
                m = modules.computeIfAbsent(repo, d -> { Module x = new Module(); x.dir = d; return x; });
            }
            m.files.add(f);
            Matcher pk = PACKAGE.matcher(read(f));
            Path root = f.getParent();
            if (pk.find()) {
                for (int i = pk.group(1).split("\\.").length; i > 0 && root != null; i--) root = root.getParent();
            }
            if (root != null && !TESTS.matcher(rel(root)).matches()) m.mainRoots.add(root);
        }
        Map<String, Integer> counts = new TreeMap<>();
        for (Module m : modules.values()) {
            if (m.files.stream().noneMatch(f -> f.toString().endsWith(".groovy"))) continue;
            long start = System.currentTimeMillis();
            // The module's own files, then the main code of every other module. A class that two
            // files define, by package and file name, is taken from the first.
            Map<String, Path> byClass = new LinkedHashMap<>();
            for (Path f : m.files) byClass.putIfAbsent(classKey(f), f);
            for (Module x : modules.values()) {
                if (x == m) continue;
                for (Path f : x.files) if (x.mainRoots.stream().anyMatch(f::startsWith)) byClass.putIfAbsent(classKey(f), f);
            }
            int errors = judge(new ArrayList<>(byClass.values()), new HashSet<>(m.files), counts);
            System.err.println(rel(m.dir) + ": " + m.files.size() + " files, " + byClass.size() + " read, " + errors + " errors, " + (System.currentTimeMillis() - start) / 1000 + " s");
        }
        defs.close(); refs.close(); bases.close();
        System.err.println(counts);
    }

    static String firstError(Unit u) {
        if (u.errors() == 0) return "no tree";
        StringWriter w = new StringWriter();
        u.getErrorCollector().getError(0).write(new PrintWriter(w));
        return w.toString().lines().filter(l -> !l.isBlank()).findFirst().orElse("").trim();
    }

    static String classKey(Path f) {
        Matcher pk = PACKAGE.matcher(read(f));
        return (pk.find() ? pk.group(1) + "." : "") + f.getFileName();
    }

    /** Takes out @ASTTest, whose closure the compiler would run, before any transformation. */
    static void stripAstTest(SourceUnit source) {
        ModuleNode m = source.getAST();
        if (m == null) return;
        Set<String> names = new HashSet<>(Set.of("ASTTest", "groovy.transform.ASTTest"));
        for (ImportNode i : m.getImports()) if (i.getClassName() != null && i.getClassName().equals("groovy.transform.ASTTest")) names.add(i.getAlias());
        ClassCodeVisitorSupport strip = new ClassCodeVisitorSupport() {
            @Override protected SourceUnit getSourceUnit() { return source; }
            @Override public void visitAnnotations(AnnotatedNode node) {
                node.getAnnotations().removeIf(a -> names.contains(a.getClassNode().getName()));
                super.visitAnnotations(node);
            }
            @Override protected void visitConstructorOrMethod(MethodNode node, boolean ctor) {
                for (Parameter p : node.getParameters()) visitAnnotations(p);
                super.visitConstructorOrMethod(node, ctor);
            }
            @Override public void visitDeclarationExpression(DeclarationExpression e) {
                visitAnnotations(e);
                super.visitDeclarationExpression(e);
            }
        };
        for (ClassNode c : m.getClasses()) strip.visitClass(c);
        if (m.getStatementBlock() != null) m.getStatementBlock().visit(strip);
        for (MethodNode mn : m.getMethods()) strip.visitMethod(mn);
    }

    // ---------- names ----------

    /** The name of a class inside its file, as Outer.Inner; "" for a script, whose methods are the
     *  file's own; null for an anonymous or local class */
    static String qual(ClassNode c) {
        if (c == null) return null;
        c = c.redirect();
        if (c instanceof InnerClassNode ic) {
            if (ic.isAnonymous() || ic.getEnclosingMethod() != null) return null;
            String name = c.getName();
            // The helpers that the compiler makes for a trait belong to the trait.
            if (name.contains("$Trait$")) return qual(ic.getOuterClass());
            String up = qual(ic.getOuterClass());
            if (up == null) return null;
            String own = name.substring(name.lastIndexOf('$') + 1);
            return up.isEmpty() ? own : up + "." + own;
        }
        // A script file, and not a class that extends Script: the compiler knows the second only
        // after it reads the parents, and the name must not change between the two passes.
        if (c.getMethods().stream().anyMatch(MethodNode::isScriptBody)) return "";
        return c.getNameWithoutPackage();
    }

    static final Map<ModuleNode, String> FILES = new IdentityHashMap<>();

    static String fileOf(ClassNode c) {
        ModuleNode m = c.getModule();
        if (m == null) return null;
        String f = FILES.get(m);
        if (f != null) return f;
        SourceUnit su = m.getContext();
        if (su == null || su.getName() == null) return null;
        Path p = Path.of(su.getName());
        if (!p.isAbsolute() || !p.startsWith(corpus)) return null;
        f = rel(p);
        FILES.put(m, f);
        return f;
    }

    /** What a class means: file::Name in the corpus, "outside", or "" when the compiler does not know it */
    static String meaning(ClassNode c) {
        if (c == null) return "";
        while (c.isArray()) c = c.getComponentType();
        if (c.isGenericsPlaceHolder()) return "value";
        ClassNode r = c.redirect();
        if (r.isPrimaryClassNode()) {
            String f = fileOf(r), q = qual(r);
            return f == null || q == null || q.isEmpty() ? "" : f + "::" + q;
        }
        if (r instanceof DecompiledClassNode || r.isResolved()) return "outside";
        return "";
    }

    /** What a member means: file::Class.member, "outside", or "" */
    static String meaning(ClassNode owner, String member) {
        if (owner == null) return "";
        ClassNode r = owner.redirect();
        if (!r.isPrimaryClassNode()) return meaning(r);
        String f = fileOf(r), q = qual(r);
        if (f == null || q == null) return "";
        return f + "::" + (q.isEmpty() ? member : q + "." + member);
    }

    static String meaning(MethodNode m) {
        if (m == null) return "";
        if (m instanceof ExtensionMethodNode) return "outside";
        // A constructor stands for its class.
        if (m instanceof ConstructorNode) return meaning(m.getDeclaringClass());
        ClassNode owner = m.getDeclaringClass();
        // A method that the compiler copies into a class from one of its traits is the trait's.
        if (m.getLineNumber() <= 0 && owner.redirect().isPrimaryClassNode()) {
            for (ClassNode i : owner.redirect().getAllInterfaces()) {
                if (i.redirect().isPrimaryClassNode() && Traits.isTrait(i.redirect()) && !i.redirect().getDeclaredMethods(m.getName()).isEmpty()) { owner = i; break; }
            }
        }
        return meaning(owner, m.getName());
    }

    // ---------- definitions ----------

    static final class Text {
        final String text;
        final int[] starts;
        Text(String text) {
            this.text = text;
            List<Integer> s = new ArrayList<>(List.of(0));
            for (int i = 0; i < text.length(); i++) if (text.charAt(i) == '\n') s.add(i + 1);
            starts = s.stream().mapToInt(Integer::intValue).toArray();
        }
        int offset(int line, int col) {
            if (line < 1 || line > starts.length) return -1;
            return Math.min(text.length(), starts[line - 1] + Math.max(0, col - 1));
        }
        int line(int offset) {
            int i = Arrays.binarySearch(starts, offset);
            return i >= 0 ? i + 1 : -i - 1;
        }
        /** The line where `regex`'s first group is found, from a node's start to its end */
        int find(ASTNode from, ASTNode to, String regex) {
            int a = offset(from.getLineNumber(), from.getColumnNumber());
            int b = to.getLastLineNumber() > 0 ? offset(to.getLastLineNumber(), to.getLastColumnNumber()) : text.length();
            if (a < 0) return -1;
            Matcher m = Pattern.compile(regex).matcher(text);
            m.region(a, Math.max(a, Math.min(text.length(), b)));
            return m.find() ? line(m.start(1)) : -1;
        }
    }

    static void define(Path path, ModuleNode m) {
        String file = rel(path);
        boolean java = file.endsWith(".java");
        Text text = new Text(read(path));
        Set<String> seen = new HashSet<>();
        for (ClassNode c : m.getClasses()) {
            String q = qual(c);
            if (q == null) continue;
            String prefix = q.isEmpty() ? "" : q + ".";
            if (!q.isEmpty() && c.getLineNumber() > 0) {
                String kind = c.isAnnotationDefinition() || c.isInterface() ? "interface" : c.isEnum() ? "enum" : "class";
                int at = text.find(c, c, "\\b(?:class|interface|trait|enum|record)\\s+(" + Pattern.quote(c.getNameWithoutPackage().replaceAll(".*\\$", "")) + ")\\b");
                write(file, q, kind, at > 0 ? at : c.getLineNumber(), c.getLineNumber(), c.getLastLineNumber(), seen);
            }
            for (ConstructorNode k : c.getDeclaredConstructors()) {
                if (k.getLineNumber() <= 0) continue;
                String simple = c.getNameWithoutPackage().replaceAll(".*\\$", "");
                int at = text.find(k, k, "\\b(" + Pattern.quote(simple) + ")\\s*\\(");
                write(file, prefix + "constructor", "function", at > 0 ? at : k.getLineNumber(), k.getLineNumber(), k.getLastLineNumber(), seen);
            }
            for (MethodNode mn : c.getMethods()) {
                if (mn.getLineNumber() <= 0 || mn.isScriptBody() || mn.getName().equals("<clinit>")) continue;
                int at = text.find(mn, mn, "(?:\\b|[\"'])(" + Pattern.quote(mn.getName()) + ")[\"']?\\s*\\(");
                write(file, prefix + mn.getName(), "function", at > 0 ? at : mn.getLineNumber(), mn.getLineNumber(), mn.getLastLineNumber(), seen);
            }
            Set<String> props = new HashSet<>();
            for (PropertyNode p : c.getProperties()) {
                props.add(p.getName());
                if (p.getLineNumber() <= 0 || q.isEmpty()) continue;
                int at = text.find(p, p, "\\b(" + Pattern.quote(p.getName()) + ")\\b(?!\\s*\\()");
                write(file, prefix + p.getName(), java ? "field" : "property", at > 0 ? at : p.getLineNumber(), p.getLineNumber(), p.getLastLineNumber(), seen);
            }
            for (FieldNode f : c.getFields()) {
                if (f.getLineNumber() <= 0 || props.contains(f.getName()) || q.isEmpty()) continue;
                boolean constant = (f.getModifiers() & 0x4000) != 0;
                int at = text.find(f, f, "\\b(" + Pattern.quote(f.getName()) + ")\\b(?!\\s*\\()");
                write(file, prefix + f.getName(), constant ? "member" : "field", at > 0 ? at : f.getLineNumber(), f.getLineNumber(), f.getLastLineNumber(), seen);
            }
        }
    }

    static void write(String file, String name, String kind, int at, int start, int end, Set<String> seen) {
        if (!seen.add(name + "\t" + at)) return;
        defs.println(file + "\t" + name + "\t" + kind + "\t" + at + "\t" + Math.min(start, at) + "\t" + Math.max(end, at));
    }

    // ---------- judging ----------

    static int judge(List<Path> files, Set<Path> own, Map<String, Integer> counts) {
        FILES.clear();
        Unit u = unit();
        List<SourceUnit> mine = new ArrayList<>();
        for (Path f : files) {
            SourceUnit su = u.addSource(f.toFile());
            if (own.contains(f)) mine.add(su);
        }
        try { u.compile(Phases.CANONICALIZATION); } catch (Throwable t) { System.err.println("  compiler stopped: " + t); }
        // The type checker, on each class of the module's own files, as @TypeChecked would run it
        int broken = 0;
        for (SourceUnit su : mine) {
            if (su.getAST() == null) continue;
            for (ClassNode c : su.getAST().getClasses()) {
                if (c instanceof InnerClassNode) continue;
                try {
                    StaticTypeCheckingVisitor v = new StaticTypeCheckingVisitor(su, c);
                    v.setCompilationUnit(u);
                    v.initialize();
                    v.visitClass(c);
                    v.performSecondPass();
                } catch (Throwable t) {
                    broken++;
                }
            }
        }
        if (broken > 0) System.err.println("  the type checker stopped in " + broken + " classes");
        for (SourceUnit su : mine) {
            if (su.getAST() == null) continue;
            Path p = Path.of(su.getName());
            String file = rel(p);
            for (ClassNode c : su.getAST().getClasses()) {
                String q = qual(c);
                if (q == null || q.isEmpty()) continue;
                List<ClassNode> parents = new ArrayList<>(Arrays.asList(c.getUnresolvedInterfaces()));
                if (c.getUnresolvedSuperClass() != null) parents.add(c.getUnresolvedSuperClass());
                Set<String> written = new HashSet<>();
                for (ClassNode b : parents) {
                    String m = meaning(b);
                    if (m.contains("::") && written.add(m)) bases.println(file + "::" + q + "\t" + m);
                }
            }
            if (file.endsWith(".groovy")) {
                try { new Uses(su, file, counts).visitModule(su.getAST()); } catch (Throwable t) { System.err.println("  cannot judge " + file + ": " + t); }
            }
        }
        return u.errors();
    }

    /** A member that `obj.name` reads: a property, a field, or a getter */
    record Member(String kind, String name, String meaning) {}

    static final class Uses extends ClassCodeVisitorSupport {
        final SourceUnit source; final String file; final Map<String, Integer> counts;
        final Set<String> rows = new HashSet<>();
        ClassNode current;
        String outer = "";
        /** The left side of `def x = ...` and `int x`, which defines `x` */
        final Set<Expression> defining = Collections.newSetFromMap(new IdentityHashMap<>());
        /** The left side of `a.b = ...`, which writes `b`, and of `a.b += ...`, which reads it too */
        final Set<Expression> written = Collections.newSetFromMap(new IdentityHashMap<>());
        final Set<Expression> readToo = Collections.newSetFromMap(new IdentityHashMap<>());

        @Override public void visitBinaryExpression(BinaryExpression b) {
            if (!(b instanceof DeclarationExpression) && org.codehaus.groovy.syntax.Types.isAssignment(b.getOperation().getType())) {
                written.add(b.getLeftExpression());
                if (!b.getOperation().getText().equals("=")) readToo.add(b.getLeftExpression());
            }
            super.visitBinaryExpression(b);
        }

        Uses(SourceUnit source, String file, Map<String, Integer> counts) { this.source = source; this.file = file; this.counts = counts; }

        @Override protected SourceUnit getSourceUnit() { return source; }

        void use(ASTNode at, String name, String kind, String meaning) {
            int line = at.getLineNumber();
            if (line <= 0 || name == null || name.isEmpty()) return;
            String row = file + "\t" + line + "\t" + Math.max(0, at.getColumnNumber() - 1) + "\t" + name + "\t" + kind + "\t" + outer + "\t" + meaning;
            if (!rows.add(row)) return;
            counts.merge(kind + " " + (meaning.contains("::") ? "code" : meaning.isEmpty() ? "unknown" : meaning), 1, Integer::sum);
            refs.println(row);
        }

        void visitModule(ModuleNode m) {
            for (ImportNode i : m.getImports()) {
                if (i.getType() != null) use(i, i.getType().getNameWithoutPackage().replaceAll(".*\\$", ""), "import", meaning(i.getType()));
            }
            for (ImportNode i : m.getStaticImports().values()) {
                ClassNode owner = i.getType();
                String name = i.getFieldName();
                if (owner == null || name == null) continue;
                boolean method = !owner.redirect().getMethods(name).isEmpty();
                boolean field = owner.redirect().getField(name) != null || owner.redirect().getProperty(name) != null;
                use(i, name, "import", method || field ? meaning(owner, name) : meaning(owner).equals("outside") ? "outside" : "");
            }
            for (ClassNode c : m.getClasses()) {
                current = c;
                outer = "";
                visitClass(c);
                for (ClassNode p : c.getUnresolvedInterfaces()) type(p);
                if (c.getUnresolvedSuperClass() != null && c.getUnresolvedSuperClass().getLineNumber() > 0) type(c.getUnresolvedSuperClass());
            }
        }

        @Override public void visitImports(ModuleNode node) {}

        @Override public void visitAnnotations(AnnotatedNode node) {
            for (AnnotationNode a : node.getAnnotations()) {
                if (a.getLineNumber() > 0) use(a, a.getClassNode().getNameWithoutPackage().replaceAll(".*\\$", ""), "type", meaning(a.getClassNode()));
                for (Expression e : a.getMembers().values()) e.visit(this);
            }
        }

        /** The name of the outermost function around a method's code, as in defs.tsv */
        String outerOf(MethodNode m) {
            ClassNode c = m.getDeclaringClass();
            // In an anonymous or local class, the method around the class
            while (c instanceof InnerClassNode ic && (ic.isAnonymous() || ic.getEnclosingMethod() != null)) {
                if (ic.getEnclosingMethod() == null) return outer;
                m = ic.getEnclosingMethod();
                c = m.getDeclaringClass();
            }
            if (m.getName().equals("<clinit>") || m.isScriptBody() || m.getLineNumber() <= 0) return "";
            String q = qual(c);
            if (q == null) return "";
            String name = m instanceof ConstructorNode ? "constructor" : m.getName();
            return q.isEmpty() ? name : q + "." + name;
        }

        @Override protected void visitConstructorOrMethod(MethodNode node, boolean ctor) {
            String saved = outer;
            outer = outerOf(node);
            if (node.getLineNumber() > 0) {
                if (!ctor && node.getReturnType() != null) type(node.getReturnType());
                for (Parameter p : node.getParameters()) {
                    type(p.getOriginType());
                    visitAnnotations(p);
                    if (p.hasInitialExpression()) p.getInitialExpression().visit(this);
                }
                if (node.getExceptions() != null) for (ClassNode e : node.getExceptions()) type(e);
            }
            super.visitConstructorOrMethod(node, ctor);
            outer = saved;
        }

        @Override public void visitField(FieldNode node) {
            if (node.getLineNumber() > 0) type(node.getOriginType());
            super.visitField(node);
        }

        @Override public void visitProperty(PropertyNode node) {
            if (node.getLineNumber() > 0) type(node.getOriginType());
            super.visitProperty(node);
        }

        /** A type as written in the code, with the types inside its <...> */
        void type(ClassNode t) {
            if (t == null) return;
            if (t.isArray()) { type(t.getComponentType()); return; }
            if (t.getLineNumber() > 0 && !t.isGenericsPlaceHolder() && !ClassHelper.isPrimitiveType(t) && !ClassHelper.isDynamicTyped(t)) {
                use(t, t.getUnresolvedName().replaceAll(".*[.$]", ""), "type", meaning(t));
            }
            GenericsType[] gs = t.getGenericsTypes();
            if (gs == null) return;
            for (GenericsType g : gs) {
                if (g.getType() != null && !g.isPlaceholder() && !g.isWildcard()) type(g.getType());
                if (g.getUpperBounds() != null) for (ClassNode b : g.getUpperBounds()) type(b);
                if (g.getLowerBound() != null) type(g.getLowerBound());
            }
        }

        // ---------- calls ----------

        @Override public void visitMethodCallExpression(MethodCallExpression call) {
            String name = call.getMethodAsString();
            if (name != null) {
                MethodNode target = call.getNodeMetaData(StaticTypesMarker.DIRECT_METHOD_CALL_TARGET);
                ASTNode at = call.getMethod().getLineNumber() > 0 ? call.getMethod() : call;
                use(at, name, "call", meaning(target));
            }
            super.visitMethodCallExpression(call);
        }

        @Override public void visitStaticMethodCallExpression(StaticMethodCallExpression call) {
            MethodNode target = call.getNodeMetaData(StaticTypesMarker.DIRECT_METHOD_CALL_TARGET);
            use(call, call.getMethod(), "call", meaning(target));
            super.visitStaticMethodCallExpression(call);
        }

        @Override public void visitConstructorCallExpression(ConstructorCallExpression call) {
            MethodNode target = call.getNodeMetaData(StaticTypesMarker.DIRECT_METHOD_CALL_TARGET);
            if (call.isSpecialCall()) {
                ClassNode c = target != null ? target.getDeclaringClass() : call.isSuperCall() ? current.getUnresolvedSuperClass() : current;
                use(call, "constructor", "call", meaning(c));
            } else {
                ClassNode type = call.getType();
                // An anonymous class: the constructor of its parent
                if (call.isUsingAnonymousInnerClass()) {
                    ClassNode up = type.getUnresolvedSuperClass();
                    type = up != null && !up.getName().equals("java.lang.Object") ? up : type.getUnresolvedInterfaces().length > 0 ? type.getUnresolvedInterfaces()[0] : up;
                }
                if (type != null) {
                    String name = type.getUnresolvedName().replaceAll(".*[.$]", "");
                    use(call, name, "new", meaning(type));
                    GenericsType[] gs = type.getGenericsTypes();
                    if (gs != null) for (GenericsType g : gs) if (g.getType() != null && !g.isPlaceholder() && !g.isWildcard()) type(g.getType());
                    // `new Manifest(port: 'north')` sets the properties it names.
                    named(call.getArguments(), type);
                }
            }
            super.visitConstructorCallExpression(call);
        }

        void named(Expression args, ClassNode type) {
            MapExpression map = null;
            if (args instanceof MapExpression m) map = m;
            if (args instanceof TupleExpression t && t.getExpressions().size() == 1 && t.getExpression(0) instanceof MapExpression m) map = m;
            if (map == null) return;
            for (MapEntryExpression e : map.getMapEntryExpressions()) {
                if (!(e.getKeyExpression() instanceof ConstantExpression k) || !(k.getValue() instanceof String key)) continue;
                Member m = member(type, key, false, true, true);
                if (m != null) use(k, m.name(), m.kind(), m.meaning());
            }
        }

        // ---------- names and members ----------

        @Override public void visitDeclarationExpression(DeclarationExpression d) {
            visitAnnotations(d);
            if (d.isMultipleAssignmentDeclaration()) {
                for (Expression e : d.getTupleExpression().getExpressions()) {
                    defining.add(e);
                    if (e instanceof VariableExpression v) type(v.getOriginType());
                }
            } else {
                defining.add(d.getLeftExpression());
                type(d.getVariableExpression().getOriginType());
            }
            d.getLeftExpression().visit(this);
            d.getRightExpression().visit(this);
        }

        @Override public void visitClosureExpression(ClosureExpression c) {
            if (c.getParameters() != null) for (Parameter p : c.getParameters()) type(p.getOriginType());
            super.visitClosureExpression(c);
        }

        @Override public void visitForLoop(ForStatement loop) {
            if (loop.getVariable() != null && loop.getVariable() != ForStatement.FOR_LOOP_DUMMY) type(loop.getVariable().getOriginType());
            super.visitForLoop(loop);
        }

        @Override public void visitCatchStatement(CatchStatement c) {
            type(c.getVariable().getOriginType());
            super.visitCatchStatement(c);
        }

        @Override public void visitCastExpression(CastExpression c) {
            type(c.getType());
            super.visitCastExpression(c);
        }

        @Override public void visitClassExpression(ClassExpression c) {
            if (c.getLineNumber() > 0) use(c, c.getType().getUnresolvedName().replaceAll(".*[.$]", ""), "type", meaning(c.getType()));
        }

        @Override public void visitVariableExpression(VariableExpression v) {
            if (defining.contains(v) || v.isThisExpression() || v.isSuperExpression()) return;
            Variable av = v.getAccessedVariable();
            String name = v.getName();
            if (av instanceof PropertyNode p) use(v, name, "ref", meaning(p.getDeclaringClass(), p.getName()));
            else if (av instanceof FieldNode f) use(v, name, "ref", meaning(f.getDeclaringClass(), f.getName()));
            else if (av instanceof Parameter || av instanceof VariableExpression) use(v, name, "ref", "value");
            else use(v, name, "ref", "");
        }

        @Override public void visitPropertyExpression(PropertyExpression p) {
            read(p, false);
            super.visitPropertyExpression(p);
        }

        @Override public void visitAttributeExpression(AttributeExpression p) {
            read(p, true);
            super.visitAttributeExpression(p);
        }

        void read(PropertyExpression p, boolean field) {
            String name = p.getPropertyAsString();
            if (name == null || name.equals("class") || name.equals("this") || name.equals("super")) return;
            ClassNode owner = typeOf(p.getObjectExpression());
            if (owner != null && p.isSpreadSafe()) owner = item(owner);
            ASTNode at = p.getProperty().getLineNumber() > 0 ? p.getProperty() : p;
            boolean write = written.contains(p);
            for (boolean setting : write && readToo.contains(p) ? List.of(true, false) : List.of(write)) {
                Member m = owner == null ? null : member(owner, name, field, !inside(owner), setting);
                if (m != null) use(at, m.name(), m.kind(), m.meaning());
                else use(at, name, "ref", owner != null && meaning(owner).equals("outside") ? "outside" : "");
            }
        }

        /** Whether the code is in the class, or a class inside it */
        boolean inside(ClassNode owner) {
            for (ClassNode c = current; c != null; c = c instanceof InnerClassNode ic ? ic.getOuterClass() : null) {
                if (c.redirect() == owner.redirect()) return true;
            }
            return false;
        }

        /** The type of the things of a list, as Crate for List<Crate> */
        static ClassNode item(ClassNode list) {
            if (list.isArray()) return list.getComponentType();
            GenericsType[] gs = list.getGenericsTypes();
            if (gs != null && gs.length == 1 && gs[0].getType() != null && !gs[0].isPlaceholder()) return gs[0].getType();
            return null;
        }

        /** What the type checker says an expression is */
        ClassNode typeOf(Expression e) {
            if (e instanceof ClassExpression c) return c.getType();
            ClassNode t = e.getNodeMetaData(StaticTypesMarker.INFERRED_TYPE);
            if (t != null) return ClassHelper.isDynamicTyped(t) || t.getName().equals("java.lang.Object") ? null : t;
            if (e instanceof VariableExpression v) {
                if (v.isThisExpression()) return current;
                if (v.isSuperExpression()) return current.getUnresolvedSuperClass();
                Variable av = v.getAccessedVariable();
                if (av != null && !av.isDynamicTyped() && av.getOriginType() != null) return av.getOriginType();
            }
            return null;
        }

        /** What `name` of `owner` is, as Groovy reads `obj.name`, or writes it with `setting`: in each
         *  class from the owner up, a getter or setter written in the code wins from outside the class,
         *  then a property, then a field */
        Member member(ClassNode owner, String name, boolean field, boolean outside, boolean setting) {
            String cap = name.isEmpty() ? name : Character.toUpperCase(name.charAt(0)) + name.substring(1);
            List<String> accessors = setting ? List.of("set" + cap) : List.of("get" + cap, "is" + cap);
            int params = setting ? 1 : 0;
            Deque<ClassNode> todo = new ArrayDeque<>(List.of(owner.redirect()));
            Set<ClassNode> seen = new HashSet<>();
            while (!todo.isEmpty()) {
                ClassNode c = todo.pop().redirect();
                if (!seen.add(c)) continue;
                if (!field) {
                    for (String g : accessors) {
                        for (MethodNode m : c.getDeclaredMethods(g)) {
                            if (m.getParameters().length == params && m.getLineNumber() > 0 && (outside || c.getDeclaredField(name) == null)) return new Member("call", g, meaning(m));
                        }
                    }
                    PropertyNode p = c.getProperty(name);
                    if (p != null) return new Member("ref", name, meaning(c, name));
                }
                FieldNode f = c.getDeclaredField(name);
                if (f != null && !f.isSynthetic()) return new Member("ref", name, meaning(c, name));
                if (!field) {
                    for (String g : accessors) {
                        for (MethodNode m : c.getDeclaredMethods(g)) if (m.getParameters().length == params) return new Member("call", g, meaning(m));
                    }
                }
                if (c.getUnresolvedSuperClass() != null) todo.add(c.getUnresolvedSuperClass());
                todo.addAll(Arrays.asList(c.getUnresolvedInterfaces()));
            }
            return null;
        }
    }
}
