"""Scores the links of CodeMozo, Graphify, codebase-memory-mcp, GitNexus and CodeGraph in Python code. Prints totals, and
examples when SHOW is set.

    python3 -I python_score.py <corpus folder> <results folder> <call sites>

The corpus folder holds one folder per repository. The results folder is what maps.sh wrote: cz.json,
g1.json, g2.json, cbm-all.db and cbm-apart/, and what maps_more.sh wrote, when it is there: cg-all.db
and gn-all.tsv. Every link becomes (file, outermost function around the
use, target file, target name). The places of symbols are looked up by file and line with Python's own
parser, so it does not matter how a tool writes its names.

Judge for imports: imports.json in the results folder, as import_answers.py writes it. Judge for calls:
Jedi, asked about <call sites> call sites picked at random. JEDI_PATH is a folder that holds jedi and
parso, when they are not installed. web.json in the results folder, when there, lists the web calls
that must be found. It writes what the judges said to judged.json in the results folder.

WORKERS=n sets how many processes ask Jedi; the default is one for each core. Each one holds the code
and Jedi's memory, so with many cores and five tools a container can run out of memory and stop
without a word: give it fewer then, such as WORKERS=4.
"""
import ast, glob, json, os, random, sqlite3, sys
from collections import Counter, defaultdict
from multiprocessing import Pool
from pathlib import Path

if os.environ.get("JEDI_PATH"):
    sys.path.insert(0, os.environ["JEDI_PATH"])
ROOT = Path(sys.argv[1])
R = Path(sys.argv[2])
SITES = int(sys.argv[3])
SHOW = int(os.environ.get("SHOW", "0"))
WORKERS = int(os.environ.get("WORKERS", "0")) or None
repos = sorted(p.name for p in ROOT.iterdir() if p.is_dir())

# ---------- the code ----------
trees, defined, around = {}, {}, {}


def walk(node, prefix, outer, names, where):
    for child in ast.iter_child_nodes(node):
        if isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            full = prefix + child.name
            first = min([child.lineno, *[d.lineno for d in child.decorator_list]])
            for line in range(first, child.lineno + 1):
                names.setdefault(line, full)
            names[child.lineno] = full
            top = outer or (None if isinstance(child, ast.ClassDef) else full)
            for line in range(child.lineno, child.end_lineno + 1):
                where[line] = top or ""
            walk(child, full + ".", top, names, where)
        else:
            walk(child, prefix, outer, names, where)


for path in sorted(ROOT.glob("*/**/*.py")):
    inside = path.relative_to(ROOT).as_posix()
    if any(x in inside for x in ("/.git/", "/node_modules/", "/.venv/", "/venv/", "/site-packages/")):
        continue
    try:
        trees[inside] = ast.parse(path.read_bytes())
    except (SyntaxError, ValueError):
        continue
    defined[inside], around[inside] = {}, {}
    walk(trees[inside], "", None, defined[inside], around[inside])
all_names = {f: set(d.values()) for f, d in defined.items()}
repo = lambda f: f.split("/")[0]


def top_of(file, name):
    """`A.b.inner` -> `A.b`: the outermost function"""
    lines = [l for l, n in defined.get(file, {}).items() if n == name]
    return around[file].get(max(lines), "") if lines else ""


def named(file, line, label):
    """The definition at this place, when the tool's name for it fits"""
    name = defined.get(file, {}).get(int(line), "") if str(line).isdigit() else ""
    return name if name and str(label).strip(".()").split(".")[-1].split("(")[0] == name.split(".")[-1] else ""


bases = defaultdict(set)  # class name -> names of its parent classes
for tree in trees.values():
    for n in ast.walk(tree):
        if isinstance(n, ast.ClassDef):
            for b in n.bases:
                b = b.value if isinstance(b, ast.Subscript) else b
                bases[n.name].add(b.id if isinstance(b, ast.Name) else getattr(b, "attr", ""))


def parents(name):
    done, todo = {name}, [name]
    while todo:
        for b in bases.get(todo.pop(), ()):
            if b and b not in done:
                done.add(b)
                todo.append(b)
    return done


def same_family(a, b):
    """The same method of a parent and a child class. Either answer is fair."""
    (ca, _, ma), (cb, _, mb) = a.rpartition("."), b.rpartition(".")
    return bool(ca and cb) and ma == mb and (ca in parents(cb) or cb in parents(ca))


is_test = lambda f: any(p.startswith("test") or p == "conftest.py" for p in f.split("/")[1:])

# ---------- the tools ----------
# Each gives a set of (kind, from file, from function, to file, to name)
def codemozo(path):
    out = set()
    for l in json.load(open(path)):
        kind = {"import": "import", "call": "call", "web": "web"}.get(l["kind"], "other")
        out.add((kind, l["from"], top_of(l["from"], l["from_name"]), l["to"], l["name"], l["line"]))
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
        kind = {"calls": "call", "indirect_call": "call", "imports": "import", "re_exports": "import"}.get(e["relation"], "other")
        if e["relation"] in ("contains", "method", "rationale_for"):
            continue
        (ff, fn), (tf, tn) = nodes.get(e["source"], ("", "")), nodes.get(e["target"], ("", ""))
        line = str(e.get("source_location") or "").lstrip("L").split("-")[0]
        if ff in trees and tf in trees:
            out.add((kind, ff, top_of(ff, fn) if fn else "", tf, tn, int(line) if line.isdigit() else 0))
    return out


def cbm(files, separate):
    out, routes, calls = set(), defaultdict(set), []
    for path in files:
        pre = f"{Path(path).stem}/" if separate else ""
        db = sqlite3.connect(path)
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
            if k and a[0] in trees and b[0] in trees:
                out.add((k, a[0], top_of(a[0], a[1]), b[0], b[1], props.get("line", 0)))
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
        if a[0] in trees and b[0] in trees:
            out.add((k, a[0], top_of(a[0], a[1]) if a[1] else "", b[0], b[1], line or 0))
    return out


def gitnexus(path):
    """GitNexus's links, as gn_export.py writes them: kind, then file, name and line of both ends"""
    def place(f, line, name):
        # GitNexus counts the lines of Python code from 0: look at the next line too.
        return named(f, line, name) or (named(f, int(line) + 1, name) if line.isdigit() else "")
    out = set()
    for row in open(path):
        kind, af, an, al, bf, bn, bl = row.rstrip("\n").split("\t")
        k = {"CALLS": "call", "IMPORTS": "import"}.get(kind, "other")
        if af in trees and bf in trees:
            a, b = place(af, al, an), place(bf, bl, bn)
            out.add((k, af, top_of(af, a) if a else "", bf, b, 0))
    return out


tools = {"CodeMozo": codemozo(R / "cz.json"),
         "Graphify, one folder": graphify(R / "g1.json", False),
         "Graphify, merged": graphify(R / "g2.json", True)}
if os.path.exists(R / "cbm-all.db"):
    tools["codebase-memory, one folder"] = cbm([R / "cbm-all.db"], False)
apart = [f for f in glob.glob(str(R / "cbm-apart" / "*.db")) if Path(f).stem in repos]
if apart:
    tools["codebase-memory, cross-repo"] = cbm(apart, True)
if os.path.exists(R / "gn-all.tsv"):
    tools["GitNexus, one folder"] = gitnexus(R / "gn-all.tsv")
if os.path.exists(R / "cg-all.db"):
    tools["CodeGraph, one folder"] = codegraph(R / "cg-all.db")
for name, links in tools.items():
    print(f"{name:30} {len(links):7} links", dict(Counter(l[0] for l in links)), "between repositories:", sum(repo(l[1]) != repo(l[3]) for l in links))

# ---------- imports ----------
answers = json.load(open(R / "imports.json"))["links"] if os.path.exists(R / "imports.json") else []
truth = {(a["from"], a["to"], a["name"]) for a in answers if a["name"] in all_names.get(a["to"], ()) and a["from"] != a["to"]}
print(f"\nIMPORTS of a function or class: {sum(repo(a) == repo(b) for a, b, _ in truth)} inside, {sum(repo(a) != repo(b) for a, b, _ in truth)} between repositories")
for name, links in tools.items():
    use = {(l[1], l[3], l[4]) for l in links if l[4]}  # any link from that file to it counts as found
    text = []
    for title, pick in (("inside", lambda x: repo(x[0]) == repo(x[1])), ("between", lambda x: repo(x[0]) != repo(x[1]))):
        want = {x for x in truth if pick(x)}
        have = {(l[1], l[3], l[4]) for l in links if l[0] == "import" and l[4] in all_names.get(l[3], ()) and l[1] != l[3] and pick((l[1], l[3]))}
        text.append(f"{title}: found {len(want & use) / max(1, len(want)):6.1%}, import links that are wrong {len(have - want)} of {len(have)}")
    print(f"  {name:30}", " | ".join(text))

# ---------- web calls ----------
if os.path.exists(R / "web.json"):
    want = {tuple(x) for x in json.load(open(R / "web.json"))}
    print(f"\nWEB CALLS: {len(want)} right answers (file of the call, route)")
    for name, links in tools.items():
        have = {(l[1], l[3], l[4]) for l in links if l[0] == "web"}
        near = {(f, t) for f, t, _ in want}
        print(f"  {name:30} found {len(have & want)} of {len(want)}, the right service but not the route {len({h for h in have - want if (h[0], h[1]) in near})}, all web links made {len(have)}, not among the right answers {len(have - want)}")

# ---------- calls ----------
import jedi  # noqa: E402

jedi.settings.fast_parser = True
short = {n.split(".")[-1] for s in all_names.values() for n in s}
shared = sorted({str(ROOT / r) for r in repos})


def script_of(file):
    top = [p for p in (ROOT / file).parents if p.is_relative_to(ROOT / repo(file)) and not (p / "__init__.py").exists()]
    return jedi.Script(path=ROOT / file, project=jedi.Project(ROOT / repo(file), added_sys_path=[*map(str, top), *shared], smart_sys_path=False))


def meaning(script, line, column):
    """What Jedi says: the places in the read code, or None when it does not know."""
    try:
        got = script.goto(line, column, follow_imports=True, follow_builtin_imports=True)
    except Exception:
        return None
    out = set()
    for d in got:
        if d.type == "param" or not d.module_path:
            if d.module_path is None and d.in_builtin_module():
                out.add(("outside", d.name))
            continue
        p = Path(d.module_path)
        if p.is_relative_to(ROOT):
            f = p.relative_to(ROOT).as_posix()
            n = defined.get(f, {}).get(d.line)
            if n and d.type in ("function", "class"):
                out.add((f, n))
        else:
            out.add(("outside", d.name))
    return out or None


def ask_calls(batch):
    file, spots = batch
    script = script_of(file)
    return [(file, line, fn, name, meaning(script, line, column)) for line, column, fn, name in spots]


def ask_links(batch):
    """For each link: does the name in that function really mean that target?"""
    file, links = batch
    script, out = script_of(file), []
    spots = defaultdict(list)
    for n in ast.walk(trees[file]):
        if isinstance(n, ast.Name):
            spots[n.id].append((n.lineno, n.col_offset))
        elif isinstance(n, ast.Attribute):
            spots[n.attr].append((n.end_lineno, n.end_col_offset - len(n.attr)))
    for tool, link in links:
        _, _, fn, tf, tn, _ = link
        want = tn.split(".")[-1]
        if want in ("__init__", "__enter__", "__exit__", "__aenter__", "__aexit__", "__call__"):
            out.append((tool, link, "hidden call"))
            continue
        here = [(l, c) for l, c in spots.get(want, ()) if around[file].get(l, "") == fn][:25]
        said = [meaning(script, l, c) for l, c in here]
        # Jedi also follows what tests pass in. Real code does not depend on a test's fake class.
        said = [s and ({t for t in s if t[0] == "outside" or is_test(file) or not is_test(t[0])} or None) for s in said]
        if any(s and any((tf, tn) == t or t[0] != "outside" and same_family(tn, t[1]) for t in s) for s in said):
            verdict = "right"
        elif not here:
            verdict = "name not there"
        elif all(s for s in said):
            verdict = "wrong"
        else:
            verdict = "jedi does not know"
        out.append((tool, link, verdict))
    return out


def grouped(items, key):
    by = defaultdict(list)
    for i in items:
        by[key(i)].append(i)
    return by


if __name__ == "__main__":
    sites = []
    for file, tree in trees.items():
        for n in ast.walk(tree):
            if isinstance(n, ast.Call):
                f = n.func
                if isinstance(f, ast.Name):
                    spot = (f.lineno, f.col_offset, f.id)
                elif isinstance(f, ast.Attribute):
                    spot = (f.end_lineno, f.end_col_offset - len(f.attr), f.attr)
                else:
                    continue
                if spot[2] in short:
                    sites.append((file, *spot))
    total = len(sites)
    sites = random.Random(11).sample(sites, min(SITES, total))
    by = {f: [(l, c, around[f].get(l, ""), n) for _, l, c, n in s] for f, s in grouped(sites, lambda s: s[0]).items()}
    with Pool(WORKERS) as pool:
        told = [r for part in pool.imap_unordered(ask_calls, sorted(by.items())) for r in part]
    real = [(f, fn, t) for f, line, fn, name, said in told for t in (said or ()) if t[0] != "outside"]
    # A function that calls itself is no dependency.
    real = {(f, fn, tf, tn) for f, fn, (tf, tn) in real if (f, fn) != (tf, tn) and (is_test(f) or not is_test(tf))}
    inside = {x for x in real if repo(x[0]) == repo(x[2])}
    print(f"\nCALLS: {len(sites)} of {total} call sites asked; Jedi names {len(inside)} uses inside, {len(real - inside)} between repositories")
    for name, links in tools.items():
        have = {(l[1], l[2], l[3], l[4]) for l in links}
        files = {(l[1], l[3], l[4]) for l in links}
        line = []
        for title, want in (("inside", inside), ("between", real - inside)):
            line.append(f"{title}: found {sum(x in have for x in want) / max(1, len(want)):6.1%} (right file only: {sum((x[0], x[2], x[3]) in files for x in want) / max(1, len(want)):6.1%})")
        print(f"  {name:30}", " | ".join(line))
    picked = []
    for name, links in tools.items():
        calls = sorted({l for l in links if l[0] == "call" and l[4] and l[1] in trees})
        picked += [(name, l) for l in random.Random(5).sample(calls, min(SITES // 2, len(calls)))]
    with Pool(WORKERS) as pool:
        judged = [r for part in pool.imap_unordered(ask_links, sorted(grouped(picked, lambda x: x[1][1]).items())) for r in part]
    print("\nARE THE CALL LINKS RIGHT? (a sample of each tool's call links, asked to Jedi)")
    for name in tools:
        for title, same in (("inside", True), ("between", False)):
            c = Counter(v for t, l, v in judged if t == name and (repo(l[1]) == repo(l[3])) == same)
            sure = c["right"] + c["wrong"]
            print(f"  {name:30} {title:8} wrong {c['wrong']} of {sure} judged ({c['wrong'] / max(1, sure):.1%})", {k: n for k, n in c.items() if k not in ("right", "wrong")})
    if SHOW:
        for name in tools:
            bad = sorted(l for t, l, v in judged if t == name and v == "wrong")
            for l in random.Random(1).sample(bad, min(SHOW, len(bad))):
                print("   wrong", name, *l)
            have = {(l[1], l[2], l[3], l[4]) for l in tools[name]}
            miss = sorted(x for x in real if x not in have)
            for l in random.Random(1).sample(miss, min(SHOW, len(miss))):
                print("   missed", name, *l)
    json.dump([sorted(map(list, real)), [[t, list(l), v] for t, l, v in judged]], open(R / "judged.json", "w"))
