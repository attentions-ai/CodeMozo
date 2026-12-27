"""One scorer for all tools and all languages. Prints totals, and examples when SHOW is set.

    python3 -I score.py <judged folder> <results folder>

The judged folder holds what a language's judge says: defs.tsv (every definition), refs.tsv (what
each name means), bases.tsv (parent classes) and, for Kotlin, twins.tsv. README.md gives their
columns. The results folder holds the maps that maps.sh builds: cz.json, g1.json, g2.json,
cbm-all.db and cbm-apart/, and the two that maps_more.sh builds: cg-all.db and gn-all.tsv. A tool
whose map is missing is left out.

Every link of every tool becomes (file, outermost function around the use, target file, target
name). Places are looked up by file and line, so it does not matter how a tool writes its names.

Environment, all optional:
  SAMPLE=4000          how many links of each tool are judged right or wrong
  SHOW=n               print n wrong and n missed calls of each tool
  MISSED=<file>        write the calls CodeMozo misses: file, line, target file, target name
  WRONG=<file>         write CodeMozo's call links the judge calls wrong
  IMPORT_MISSED=<file>, IMPORT_WRONG=<file>, FIELD_MISSED=<file>, FIELD_WRONG=<file>
                       the same for imports and for uses of fields
"""
import glob, json, os, random, sqlite3, sys
from collections import Counter, defaultdict
from pathlib import Path

J, R = sys.argv[1], sys.argv[2]
SHOW = int(os.environ.get("SHOW", "0"))
SAMPLE = int(os.environ.get("SAMPLE", "4000"))

# ---------- what the compiler says ----------
defs = defaultdict(list)
for line in open(f"{J}/defs.tsv"):
    f, name, kind, at, start, end = line.rstrip("\n").split("\t")
    defs[f].append((name, kind, int(at), int(start), int(end)))
names_at, around, all_names, kind_of, line_of = {}, {}, {}, {}, {}
names_on = defaultdict(lambda: defaultdict(list))  # every definition on each line, as `attr_accessor :a`
for f, ds in defs.items():
    names_at[f], around[f] = {}, {}
    for name, kind, at, start, end in ds:
        names_on[f][at].append(name)
    for name, kind, at, start, end in ds:
        for line in range(start, at + 1):
            names_at[f].setdefault(line, name)
    for name, kind, at, start, end in ds:
        names_at[f][at] = name
        kind_of[f, name], line_of[f, name] = kind, at
    # A view's own code, "render", covers the whole file: the methods of its @code blocks come first.
    for name, kind, at, start, end in sorted(ds, key=lambda d: (d[0] == "render", d[3], -d[4])):
        if kind == "function":
            for line in range(start, end + 1):
                around[f].setdefault(line, name)
    all_names[f] = {d[0] for d in ds}

refs = defaultdict(list)  # (file, outer, short name) -> meanings, one per place
uses = []  # (file, line, kind, outer, meanings)
for line in open(f"{J}/refs.tsv"):
    f, ln, col, name, kind, outer, meaning = line.rstrip("\n").split("\t")
    said = None if meaning == "" else set(meaning.split("|"))
    refs[f, outer, name].append((kind, said))
    uses.append((f, int(ln), kind, outer, said))
files = set(defs) | {u[0] for u in uses}
# A constructor that the compiler wrote is not in the code: its uses are on the line of its class.
for f, ln, kind, outer, said in uses:
    if outer.endswith(".constructor") and (f, outer) not in kind_of and (f, outer[: -len(".constructor")]) in line_of:
        around.setdefault(f, {}).setdefault(line_of[f, outer[: -len(".constructor")]], outer)
parents = defaultdict(set)
for line in open(f"{J}/bases.tsv"):
    child, parent = line.rstrip("\n").split("\t")
    parents[child].add(parent)

# Kotlin: an `expect` declaration of shared code and the `actual` one of a platform are one API.
twin_pairs = set()
if os.path.exists(f"{J}/twins.tsv"):
    for line in open(f"{J}/twins.tsv"):
        a, b = line.rstrip("\n").split("\t")
        twin_pairs.add((a, b))

repo = lambda f: f.split("/")[0]


def is_test(f):
    parts = f.split("/")[1:]
    return any(p.startswith("test") or p in ("__tests__", "spec", "e2e", "integration", "fixtures") for p in parts[:-1]) or \
        any(x in parts[-1] for x in (".spec.", ".test.", "_test.", "Test.", "Tests."))


def top_of(file, name):
    return around.get(file, {}).get(line_of.get((file, name), -1), "")


def named(file, line, label):
    """The definition at this place, when the tool's name for it fits. A tool may start a definition
    at its attributes or decorators, a few lines above its name."""
    if not str(line).lstrip("-").isdigit():
        return ""
    short = str(label).strip(".()").split(".")[-1].split("(")[0].split("::")[-1]
    at = names_at.get(file, {})
    # PowerBuilder ignores case.
    pb = file.rsplit(".", 1)[-1].lower() in ("sru", "srw", "srf", "srm", "sra", "srs", "srx")
    on = names_on.get(file, {})
    for ln in range(int(line), int(line) + 12):
        for name in [*on.get(ln, ()), at.get(ln, "")]:
            if name and (short == name.split(".")[-1] or pb and short.lower() == name.split(".")[-1].lower()):
                return name
    return ""


def plain(name):
    """`Ship.constructor` is the class"""
    return name[: -len(".constructor")] if name.endswith(".constructor") else name


twins_of = defaultdict(set)
for a, b in twin_pairs:
    twins_of[a].add(b)


def ancestors(cls):
    done, todo = {cls}, [cls]
    while todo:
        top = todo.pop()
        for p in parents.get(top, set()) | twins_of.get(top, set()):
            if p not in done:
                done.add(p)
                todo.append(p)
    return done


def expect_actual(have):
    """Kotlin: a link to the shared `expect` declaration is one to each platform's `actual` one."""
    return {(f, o, *b.split("::", 1)) for f, o, tf, tn in have for b in twins_of.get(f"{tf}::{tn}", ())}


def twins(f):
    """A .d.ts file describes the JavaScript file beside it: a link to either is the same."""
    for d, codes in ((".d.ts", (".js", ".mjs", ".cjs")), (".d.mts", (".mjs",)), (".d.cts", (".cjs",))):
        if f.endswith(d):
            return {f[: -len(d)] + c for c in codes}
    for c, d in ((".js", ".d.ts"), (".mjs", ".d.mts"), (".cjs", ".d.cts"), (".mjs", ".d.ts"), (".cjs", ".d.ts")):
        if f.endswith(c):
            return {f[: -len(c)] + d}
    return set()


def twin_of(a, b):
    (fa, na), (fb, nb) = a, b
    return fb in twins(fa) and plain(na).split(".")[-1] == plain(nb).split(".")[-1]


def same_family(a, b):
    """The same method of a parent and a child class, or a class and its constructor. Either answer is fair."""
    (fa, na), (fb, nb) = a, b
    if (fa, plain(na)) == (fb, plain(nb)) or twin_of(a, b):
        return True
    if (f"{fa}::{plain(na)}", f"{fb}::{plain(nb)}") in twin_pairs:
        return True
    (ca, _, ma), (cb, _, mb) = na.rpartition("."), nb.rpartition(".")
    if not (ca and cb) or ma != mb:
        return False
    x, y = f"{fa}::{ca}", f"{fb}::{cb}"
    return x in ancestors(y) or y in ancestors(x)


# ---------- the tools ----------
def codemozo(path):
    out = set()
    for l in json.load(open(path)):
        kind = {"import": "import", "call": "call", "web": "web"}.get(l["kind"], "other")
        # Both ends by place: the use by its line, the target by the line of its definition
        outer = around.get(l["from"], {}).get(l["line"], "")
        target = named(l["to"], l.get("to_line", -1), l["name"]) or plain(l["name"])
        out.add((kind, l["from"], outer, l["to"], plain(target), l["line"]))
    return out


def graphify(path, merged):
    g = json.load(open(path))
    nodes = {}
    for n in g["nodes"]:
        f = n.get("source_file") or ""
        if merged and f:
            f = f"{n.get('repo')}/{f}"
        line = str(n.get("source_location") or "").lstrip("L").split("-")[0]
        nodes[n["id"]] = (f, named(f, line, n.get("label")))
    out = set()
    for e in g.get("links") or g.get("edges"):
        kind = {"calls": "call", "indirect_call": "call", "imports": "import", "imports_from": "import", "re_exports": "import"}.get(e["relation"], "other")
        if e["relation"] in ("contains", "method", "rationale_for", "defines"):
            continue
        (ff, fn), (tf, tn) = nodes.get(e["source"], ("", "")), nodes.get(e["target"], ("", ""))
        line = str(e.get("source_location") or "").lstrip("L").split("-")[0]
        if ff in files and tf in files:
            out.add((kind, ff, top_of(ff, fn) if fn else "", tf, plain(tn), int(line) if line.isdigit() else 0))
    return out


def cbm(paths, separate):
    out, routes, calls = set(), defaultdict(set), []
    for path in paths:
        pre = f"{Path(path).stem}/" if separate else ""
        db = sqlite3.connect(f"file:{path}?immutable=1", uri=True)
        spot = {}
        for i, label, name, f, line in db.execute("select id,label,name,file_path,start_line from nodes"):
            f = pre + (f or "")
            spot[i] = (f, named(f, line, name), label, name)
        for s, t, kind, props in db.execute("select source_id,target_id,type,properties from edges"):
            props = json.loads(props or "{}")
            a, b = spot[s], spot[t]
            if kind.startswith("CROSS_") and props.get("target_file"):
                tf = f"{props['target_project']}/{props['target_file']}"
                tn = [n for n in all_names.get(tf, ()) if n.split(".")[-1] == props.get("target_function")]
                if kind == "CROSS_HTTP_CALLS" and a[2] != "Route":
                    out.add(("web", a[0], top_of(a[0], a[1]), tf, tn[0] if tn else "", props.get("line", 0)))
                continue
            if kind == "HANDLES":
                routes[pre, t].add((a[0], a[1]))
            if kind == "HTTP_CALLS":
                calls.append((pre, a, t, props.get("line", 0)))
            k = {"CALLS": "call", "IMPORTS": "import"}.get(kind)
            if not k and kind in ("USAGE", "CALL_REFERENCE", "INHERITS", "DECORATES", "OVERRIDE", "IMPLEMENTS", "RAISES", "THROWS", "TESTS"):
                k = "other"
            if k and a[0] in files and b[0] in files:
                out.add((k, a[0], top_of(a[0], a[1]), b[0], plain(b[1]), props.get("line", 0)))
    for pre, a, t, line in calls:
        for f, n in routes.get((pre, t), ()):
            out.add(("web", a[0], top_of(a[0], a[1]), f, n, line))
    return out


def codegraph(path):
    """CodeGraph's own database, all repositories read as one folder"""
    out = set()
    db = sqlite3.connect(f"file:{path}?immutable=1", uri=True)
    spot = {}
    for i, name, f, line in db.execute("select id,name,file_path,start_line from nodes"):
        spot[i] = (f or "", named(f or "", line, name))
    for s, t, kind, line in db.execute("select source,target,kind,line from edges where kind != 'contains'"):
        a, b = spot.get(s), spot.get(t)
        if not a or not b:
            continue
        k = {"calls": "call", "instantiates": "call", "imports": "import"}.get(kind, "other")
        if a[0] in files and b[0] in files:
            out.add((k, a[0], top_of(a[0], a[1]) if a[1] else "", b[0], plain(b[1]), line or 0))
    return out


def gitnexus(path):
    """GitNexus's links, as gn_export.py writes them: kind, then file, name and line of both ends"""
    out = set()
    for row in open(path):
        kind, af, an, al, bf, bn, bl = row.rstrip("\n").split("\t")
        k = {"CALLS": "call", "IMPORTS": "import"}.get(kind, "other")
        if af in files and bf in files:
            # `named` looks at this line and the ones after it, so a line counted from 0 is found too.
            a, b = named(af, al, an), named(bf, bl, bn)
            out.add((k, af, top_of(af, a) if a else "", bf, plain(b), 0))
    return out


tools = {}
if os.path.exists(f"{R}/cz.json"):
    tools["CodeMozo"] = codemozo(f"{R}/cz.json")
if os.path.exists(f"{R}/g1.json"):
    tools["Graphify, one folder"] = graphify(f"{R}/g1.json", False)
    tools["Graphify, merged"] = graphify(f"{R}/g2.json", True)
if os.path.exists(f"{R}/cbm-all.db"):
    tools["CBM, one folder"] = cbm([f"{R}/cbm-all.db"], False)
    tools["CBM, cross-repo"] = cbm(sorted(glob.glob(f"{R}/cbm-apart/*.db")), True)
if os.path.exists(f"{R}/gn-all.tsv"):
    tools["GitNexus, one folder"] = gitnexus(f"{R}/gn-all.tsv")
if os.path.exists(f"{R}/cg-all.db"):
    tools["CodeGraph, one folder"] = codegraph(f"{R}/cg-all.db")
print(f"{len(files)} files, {sum(map(len, defs.values()))} definitions, {len({repo(f) for f in files})} repositories")
for name, links in tools.items():
    print(f"  {name:24} {len(links):7} links", dict(Counter(l[0] for l in links)), "between repositories:", sum(repo(l[1]) != repo(l[3]) for l in links))


def known_target(m, optional=False):
    """A meaning written "~file::name" is right, but a tool need not find it."""
    if m.startswith("~"):
        if not optional:
            return None
        m = m[1:]
    if "::" not in m:
        return None
    tf, tn = m.split("::", 1)
    return (tf, plain(tn)) if tn and tn in all_names.get(tf, ()) else None


def verdict(file, outer, tf, tn, kinds):
    """Does the name in that function really mean that target?"""
    short = tn.split(".")[-1]
    if tn.endswith(".constructor") or kind_of.get((tf, tn)) == "class":
        short = plain(tn).split(".")[-1]
    # Ruby: `Ship.new` calls `initialize`.
    if short == "initialize" and tf.endswith(".rb"):
        short = "new"
    here = [s for k, s in refs.get((file, outer, short), ()) if k in kinds][:40]
    if not here:
        return "name not there"
    if any(s and any((t := known_target(m, True)) and (t == (tf, tn) or same_family(t, (tf, tn))) for m in s) for s in here):
        return "right"
    # The compiler read only a .d.ts description of this code, which names no function here.
    if all(s <= {"value"} for s in here if s) and any(t in files for t in twins(tf)):
        return "judge does not know"
    return "wrong" if all(here) else "judge does not know"


# ---------- imports ----------
truth = set()
for f, ln, kind, outer, said in uses:
    if kind == "import" and said:
        for m in said:
            t = known_target(m)
            if t and t[0] != f:
                truth.add((f, *t))
print(f"\nIMPORTS of a definition: {sum(repo(a) == repo(b) for a, b, _ in truth)} inside, {sum(repo(a) != repo(b) for a, b, _ in truth)} between repositories")
for name, links in tools.items():
    use = {(l[1], l[3], l[4]) for l in links if l[4]}
    use |= {(f, t, n) for f, tf, tn in list(use) for t in twins(tf) for n in all_names.get(t, ()) if n.split(".")[-1] == tn.split(".")[-1]}
    use |= {(f, *b.split("::", 1)) for f, tf, tn in list(use) for b in twins_of.get(f"{tf}::{tn}", ())}
    have = sorted({(l[1], l[3], l[4]) for l in links if l[0] == "import" and l[4] in all_names.get(l[3], ()) and l[1] != l[3]})
    told = Counter((repo(f) == repo(tf), verdict(f, outer, tf, tn, {"import"})) for f, tf, tn in have for outer in [""])
    if name == "CodeMozo" and os.environ.get("IMPORT_WRONG"):
        with open(os.environ["IMPORT_WRONG"], "w") as out:
            for f, tf, tn in have:
                if verdict(f, "", tf, tn, {"import"}) == "wrong":
                    out.write(f"{f}\t{tf}\t{tn}\n")
    text = []
    for title, same in (("inside", True), ("between", False)):
        want = {x for x in truth if (repo(x[0]) == repo(x[1])) == same}
        if name == "CodeMozo" and os.environ.get("IMPORT_MISSED"):
            with open(os.environ["IMPORT_MISSED"], "a") as out:
                for x in sorted(want - use):
                    out.write("\t".join(x) + "\n")
        w, r = told[same, "wrong"], told[same, "right"]
        text.append(f"{title}: found {len(want & use) / max(1, len(want)):6.1%}, wrong {w} of {w + r} judged")
    print(f"  {name:24}", " | ".join(text))

# ---------- calls ----------
real = set()
first = {}  # each pair: the first use of it, (line, short name)
for f, ln, kind, outer, said in uses:
    if kind in ("call", "new") and said:
        for m in said:
            t = known_target(m)
            if t and (f, outer) != t and (is_test(f) or not is_test(t[0])):
                real.add((f, outer, *t))
                first.setdefault((f, outer, *t), ln)
inside = {x for x in real if repo(x[0]) == repo(x[2])}
print(f"\nCALLS: the compiler names {len(inside)} uses inside, {len(real - inside)} between repositories (function, target)")
for name, links in tools.items():
    have = {(l[1], l[2], l[3], l[4]) for l in links}
    have |= {(f, o, t, n) for f, o, tf, tn in list(have) if twins(tf) for t in twins(tf) for n in all_names.get(t, ()) if n.split(".")[-1] == tn.split(".")[-1]}
    have |= expect_actual(have)
    by_file = {(l[0], l[2], l[3]) for l in have}
    line = []
    for title, want in (("inside", inside), ("between", real - inside)):
        line.append(f"{title}: found {sum(x in have for x in want) / max(1, len(want)):6.1%} (right file only {sum((x[0], x[2], x[3]) in by_file for x in want) / max(1, len(want)):6.1%})")
    print(f"  {name:24}", " | ".join(line))
    # The pairs a tool misses, for counting their shapes
    if name == "CodeMozo" and os.environ.get("MISSED"):
        with open(os.environ["MISSED"], "w") as out:
            for x in sorted(real - have):
                out.write("\t".join(map(str, (x[0], first[x], x[2], x[3]))) + "\n")

# ---------- field uses ----------
FIELDS = ("field", "property", "member")
real_fields = set()
for f, ln, kind, outer, said in uses:
    if kind == "ref" and said:
        for m in said:
            t = known_target(m)
            if t and kind_of.get(t) in FIELDS and (is_test(f) or not is_test(t[0])):
                real_fields.add((f, outer, *t))
if real_fields:
    inside_f = {x for x in real_fields if repo(x[0]) == repo(x[2])}
    print(f"\nFIELD USES: the compiler names {len(inside_f)} uses inside, {len(real_fields - inside_f)} between repositories (function, field)")
    for name, links in tools.items():
        have = {(l[1], l[2], l[3], l[4]) for l in links}
        have |= expect_actual(have)
        line = []
        for title, want in (("inside", inside_f), ("between", real_fields - inside_f)):
            line.append(f"{title}: found {sum(x in have for x in want) / max(1, len(want)):6.1%}")
        fl = sorted({l for l in links if kind_of.get((l[3], l[4])) in FIELDS})
        picked = random.Random(5).sample(fl, min(SAMPLE, len(fl)))
        c = Counter(verdict(l[1], l[2], l[3], l[4], {"ref", "type", "call"}) for l in picked)
        sure = c["right"] + c["wrong"]
        line.append(f"wrong {c['wrong']} of {sure} judged ({c['wrong'] / max(1, sure):.1%})")
        print(f"  {name:24}", " | ".join(line))
        if name == "CodeMozo" and os.environ.get("FIELD_MISSED"):
            with open(os.environ["FIELD_MISSED"], "w") as out:
                for x in sorted(real_fields - have):
                    out.write("\t".join(map(str, x)) + "\n")
        if name == "CodeMozo" and os.environ.get("FIELD_WRONG"):
            with open(os.environ["FIELD_WRONG"], "w") as out:
                for l in picked:
                    if verdict(l[1], l[2], l[3], l[4], {"ref", "type", "call"}) == "wrong":
                        out.write("\t".join(map(str, (l[1], l[5], l[3], l[4], l[2]))) + "\n")

print("\nARE THE CALL LINKS RIGHT? (a sample of each tool's call links)")
judged = {}
for name, links in tools.items():
    calls = sorted({l for l in links if l[0] == "call" and l[4] in all_names.get(l[3], ())})
    picked = random.Random(5).sample(calls, min(SAMPLE, len(calls)))
    judged[name] = [(l, verdict(l[1], l[2], l[3], l[4], {"call", "new", "ref", "type"})) for l in picked]
    for title, same in (("inside", True), ("between", False)):
        c = Counter(v for l, v in judged[name] if (repo(l[1]) == repo(l[3])) == same)
        sure = c["right"] + c["wrong"]
        print(f"  {name:24} {title:8} wrong {c['wrong']} of {sure} judged ({c['wrong'] / max(1, sure):.1%})", {k: n for k, n in c.items() if k not in ("right", "wrong")})

# The call links of CodeMozo that the judge calls wrong: from file, outer, target file, target name, line
if os.environ.get("WRONG"):
    with open(os.environ["WRONG"], "w") as out:
        for l, v in judged.get("CodeMozo", []):
            if v == "wrong":
                out.write("\t".join(map(str, (l[1], l[5], l[3], l[4], l[2]))) + "\n")

if SHOW:
    for name in tools:
        bad = [l for l, v in judged[name] if v == "wrong"]
        for l in random.Random(1).sample(bad, min(SHOW, len(bad))):
            print("   wrong", name, *l, sep="\t")
        have = {(l[1], l[2], l[3], l[4]) for l in tools[name]}
        miss = sorted(x for x in real if x not in have)
        for l in random.Random(1).sample(miss, min(SHOW, len(miss))):
            print("   missed", name, *l, sep="\t")
