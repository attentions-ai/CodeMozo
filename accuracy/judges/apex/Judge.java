import com.nawforce.apexlink.api.Org;
import com.nawforce.apexlink.rpc.LocationLink;
import io.github.apexdevtools.apexparser.ApexLexer;
import io.github.apexdevtools.apexparser.ApexParser;
import io.github.apexdevtools.apexparser.ApexParser.*;
import io.github.apexdevtools.apexparser.ApexParserBaseListener;
import io.github.apexdevtools.apexparser.CaseInsensitiveInputStream;
import org.antlr.v4.runtime.*;
import org.antlr.v4.runtime.tree.ParseTreeWalker;

import java.io.PrintWriter;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;

/**
 * Judge.java /corpus /out group...  where a group is "repo,repo|own,own": repositories deployed together, and
 * the ones whose uses are judged in that group. Definitions come from the Apex parser; what each call and
 * `new` means comes from apex-ls, which resolves it as the Apex compiler does. Nothing is run.
 */
public class Judge {
    record Def(String file, String name, String kind, int line, int col, int start, int end) {}
    record Use(int line, int col, String name, String kind) {}
    record Parent(String cls, String text, int line, int col, List<String> around) {}
    static class Parsed { List<Def> defs = new ArrayList<>(); List<Use> uses = new ArrayList<>(); List<Parent> parents = new ArrayList<>(); }

    static final Map<String, Parsed> parsed = new TreeMap<>();
    static final Set<String> codeNames = new HashSet<>();

    public static void main(String[] args) throws Exception {
        Path corpus = Path.of(args[0]), out = Path.of(args[1]);
        List<String[]> groups = new ArrayList<>();
        Set<String> repos = new TreeSet<>();
        for (int i = 2; i < args.length; i++) {
            String[] g = args[i].split("\\|");
            groups.add(g);
            repos.addAll(List.of(g[0].split(",")));
        }
        for (String repo : repos) {
            try (Stream<Path> files = Files.walk(corpus.resolve(repo))) {
                for (Path p : files.filter(Judge::isApex).sorted().toList()) {
                    String rel = corpus.relativize(p).toString();
                    Parsed found = parse(Files.readString(p), rel.endsWith(".trigger"), rel);
                    parsed.put(rel, found);
                    for (Def d : found.defs) codeNames.add(last(d.name).toLowerCase());
                }
            }
        }
        System.err.println("parsed " + parsed.size() + " files");
        try (PrintWriter defs = new PrintWriter(out.resolve("defs.tsv").toFile());
             PrintWriter refs = new PrintWriter(out.resolve("refs.tsv").toFile());
             PrintWriter bases = new PrintWriter(out.resolve("bases.tsv").toFile())) {
            for (Parsed p : parsed.values())
                for (Def d : p.defs) defs.println(String.join("\t", d.file, d.name, d.kind, "" + d.line, "" + d.start, "" + d.end));
            int n = 0;
            for (String[] g : groups) {
                Path work = Path.of("/work/g" + (n++));
                List<String> inGroup = List.of(g[0].split(","));
                Set<String> own = Set.of(g[1].split(","));
                Files.createDirectories(work);
                List<String> dirs = new ArrayList<>();
                for (String repo : inGroup) {
                    new ProcessBuilder("cp", "-r", corpus.resolve(repo).toString(), work.resolve(repo).toString()).inheritIO().start().waitFor();
                    String project = Files.readString(corpus.resolve(repo).resolve("sfdx-project.json"));
                    var m = java.util.regex.Pattern.compile("\"path\"\\s*:\\s*\"([^\"]+)\"").matcher(project);
                    while (m.find()) dirs.add("{\"path\": \"" + repo + "/" + m.group(1).replaceFirst("^\\./", "").replaceAll("/$", "") + "\"}");
                }
                Files.writeString(work.resolve("sfdx-project.json"),
                    "{\"packageDirectories\": [" + String.join(", ", dirs) + "], \"namespace\": \"\", \"sourceApiVersion\": \"64.0\"}");
                long t = System.currentTimeMillis();
                Org org = Org.newOrg(work.toString());
                System.err.println("group " + String.join(",", inGroup) + ": org ready in " + (System.currentTimeMillis() - t) + " ms");
                Map<String, Def> byName = new HashMap<>();
                for (var e : parsed.entrySet()) {
                    if (!inGroup.contains(e.getKey().split("/")[0])) continue;
                    for (Def d : e.getValue().defs) if (d.kind.equals("class")) byName.merge(d.name.toLowerCase(), d, (a, b) -> null);
                }
                for (var e : parsed.entrySet()) {
                    String rel = e.getKey();
                    if (!own.contains(rel.split("/")[0])) continue;
                    String path = work.resolve(rel).toString();
                    Parsed p = e.getValue();
                    for (Use u : p.uses) {
                        String meaning = meaning(org, path, work, u);
                        refs.println(String.join("\t", rel, "" + u.line, "" + u.col, u.name, u.kind, outer(p, u.line), meaning));
                    }
                    for (Parent b : p.parents) {
                        Def d = parent(org, path, work, b, byName);
                        if (d != null) bases.println(rel + "::" + b.cls + "\t" + d.file + "::" + d.name);
                    }
                }
            }
        }
    }

    static boolean isApex(Path p) {
        String s = p.toString();
        return Files.isRegularFile(p) && (s.endsWith(".cls") || s.endsWith(".trigger"));
    }

    static String last(String name) {
        String[] parts = name.split("\\.");
        return parts[parts.length - 1].equals("constructor") && parts.length > 1 ? parts[parts.length - 2] : parts[parts.length - 1];
    }

    /** What a call or `new` means: file::Name, "outside" when no code has that name, or "" when unknown */
    static String meaning(Org org, String path, Path work, Use u) {
        LocationLink[] found = org.getDefinition(path, u.line, u.col, null);
        for (LocationLink l : found) {
            String file = work.relativize(Path.of(l.targetPath())).toString();
            Def d = defAt(file, l.targetSelection().startLine(), l.targetSelection().startPosition(), u.name);
            if (d == null) continue;
            String name = d.name.endsWith(".constructor") ? d.name.substring(0, d.name.length() - ".constructor".length()) : d.name;
            // `values()` of an enum, `getSObjectType()` of a record: apex-ls points at the type
            if (d.kind.equals("class") && u.kind.equals("call") && !last(d.name).equalsIgnoreCase(u.name)
                && !u.name.equals("this") && !u.name.equals("super")) return "outside";
            return file + "::" + name;
        }
        if (found.length == 0 && !codeNames.contains(u.name.toLowerCase())) return "outside";
        return "";
    }

    static Def defAt(String file, int line, int col, String name) {
        Parsed p = parsed.get(file);
        if (p == null) return null;
        for (Def d : p.defs) if (d.line == line && d.col == col) return d;
        for (Def d : p.defs) if (d.line == line && last(d.name).equalsIgnoreCase(name)) return d;
        return null;
    }

    /** The innermost function around a line, as the other judges say it; none outside functions */
    static String outer(Parsed p, int line) {
        Def best = null;
        for (Def d : p.defs)
            if (d.kind.equals("function") && d.start <= line && line <= d.end && (best == null || d.start >= best.start)) best = d;
        return best == null ? "" : best.name;
    }

    static Def parent(Org org, String path, Path work, Parent b, Map<String, Def> byName) {
        for (LocationLink l : org.getDefinition(path, b.line, b.col, null)) {
            Def d = defAt(work.relativize(Path.of(l.targetPath())).toString(), l.targetSelection().startLine(), l.targetSelection().startPosition(), last(b.text));
            if (d != null && d.kind.equals("class")) return d;
        }
        // A name is looked up in the classes around, then among all classes, as the compiler does.
        String text = b.text.toLowerCase();
        for (String outer : b.around) {
            Def d = byName.get((outer + "." + text).toLowerCase());
            if (d != null) return d;
        }
        return byName.get(text);
    }

    static Parsed parse(String text, boolean trigger, String rel) {
        ApexLexer lexer = new ApexLexer(new CaseInsensitiveInputStream(CharStreams.fromString(text)));
        ApexParser parser = new ApexParser(new CommonTokenStream(lexer));
        parser.removeErrorListeners();
        lexer.removeErrorListeners();
        Parsed out = new Parsed();
        Deque<String> classes = new ArrayDeque<>();
        ApexParserBaseListener listener = new ApexParserBaseListener() {
            String inside(String name) { return classes.isEmpty() ? name : classes.peek() + "." + name; }
            void def(String name, String kind, Token at, ParserRuleContext range) {
                out.defs.add(new Def(rel, name, kind, at.getLine(), at.getCharPositionInLine(), range.getStart().getLine(), range.getStop().getLine()));
            }
            List<String> around() { return new ArrayList<>(classes); }
            void parentOf(String cls, TypeRefContext t) {
                if (t == null || t.typeName().isEmpty()) return;
                TypeNameContext lastName = t.typeName(t.typeName().size() - 1);
                Token at = lastName.id() != null ? lastName.id().getStart() : lastName.getStart();
                String name = t.typeName().stream().map(n -> n.id() != null ? n.id().getText() : n.getText()).collect(Collectors.joining("."));
                out.parents.add(new Parent(cls, name, at.getLine(), at.getCharPositionInLine(), around()));
            }
            @Override public void enterTriggerUnit(TriggerUnitContext c) {
                def(c.id(0).getText(), "function", c.id(0).getStart(), c);
            }
            @Override public void enterClassDeclaration(ClassDeclarationContext c) {
                String name = inside(c.id().getText());
                def(name, "class", c.id().getStart(), c);
                parentOf(name, c.typeRef());
                if (c.typeList() != null) for (TypeRefContext t : c.typeList().typeRef()) parentOf(name, t);
                classes.push(name);
            }
            @Override public void exitClassDeclaration(ClassDeclarationContext c) { classes.pop(); }
            @Override public void enterInterfaceDeclaration(InterfaceDeclarationContext c) {
                String name = inside(c.id().getText());
                def(name, "class", c.id().getStart(), c);
                if (c.typeList() != null) for (TypeRefContext t : c.typeList().typeRef()) parentOf(name, t);
                classes.push(name);
            }
            @Override public void exitInterfaceDeclaration(InterfaceDeclarationContext c) { classes.pop(); }
            @Override public void enterEnumDeclaration(EnumDeclarationContext c) {
                def(inside(c.id().getText()), "class", c.id().getStart(), c);
            }
            @Override public void enterMethodDeclaration(MethodDeclarationContext c) {
                def(inside(c.id().getText()), "function", c.id().getStart(), c);
            }
            @Override public void enterInterfaceMethodDeclaration(InterfaceMethodDeclarationContext c) {
                def(inside(c.id().getText()), "function", c.id().getStart(), c);
            }
            @Override public void enterConstructorDeclaration(ConstructorDeclarationContext c) {
                def(inside("constructor"), "function", c.qualifiedName().getStart(), c);
            }
            @Override public void enterPropertyDeclaration(PropertyDeclarationContext c) {
                def(inside(c.id().getText()), "field", c.id().getStart(), c);
            }
            @Override public void enterFieldDeclaration(FieldDeclarationContext c) {
                for (VariableDeclaratorContext v : c.variableDeclarators().variableDeclarator())
                    def(inside(v.id().getText()), "field", v.id().getStart(), c);
            }
            @Override public void enterMethodCall(MethodCallContext c) {
                Token at = c.id() != null ? c.id().getStart() : c.getStart();
                String name = c.id() != null ? c.id().getText() : at.getText().toLowerCase();
                out.uses.add(new Use(at.getLine(), at.getCharPositionInLine(), name, "call"));
            }
            @Override public void enterDotMethodCall(DotMethodCallContext c) {
                Token at = c.anyId().getStart();
                out.uses.add(new Use(at.getLine(), at.getCharPositionInLine(), c.anyId().getText(), "call"));
            }
            @Override public void enterCreator(CreatorContext c) {
                if (c.classCreatorRest() == null) return;
                List<IdCreatedNamePairContext> parts = c.createdName().idCreatedNamePair();
                AnyIdContext id = parts.get(parts.size() - 1).anyId();
                out.uses.add(new Use(id.getStart().getLine(), id.getStart().getCharPositionInLine(), id.getText(), "new"));
            }
        };
        ParseTreeWalker.DEFAULT.walk(listener, trigger ? parser.triggerUnit() : parser.compilationUnit());
        return out;
    }
}
