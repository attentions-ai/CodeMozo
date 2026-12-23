"""Scores the call links of CodeMozo, Graphify and CBM for a language that has no judge that knows types.

    python3 -I rules_score.py <language> <corpus folder> <results folder>

<language> is one of: swift scala lua elixir haskell ocaml bash r powershell dart zig erlang elm
groovy julia objc fsharp. The results folder holds the maps that maps.sh builds: cz.json, cz.db,
g1.json and cbm-all.db.

Every call link of every tool becomes (file of the use, line of the use, name, file of the target, line
of the target). The code itself is the judge, by rules that know nothing of any tool:

  wrong    the name is not on the line of the use, or not at the target's definition
  right    a plain call `f(...)`, or a call on `self`, of a name that the file defines once, linked to
           that definition; or `M.f()` linked to `f` of a file or module named M
  unclear  everything else: a call on a variable, a name the file defines more than once, a call that
           leaves the file. SHEET=<file> writes a sample of these for a hand check, and LABELS=<file>
           reads the checks back.

Elixir writes three uses without the name that they mean, and the rules read them as the code does:
`use Ship` calls `__using__` of the module Ship, `alias Harbor.Ship, as: S` makes `S` mean Ship, and
`%__MODULE__{}` makes the struct of the module that the line is in.

Recall is counted on the calls that are clearly right: those of all tools together, by these rules
and by the hand checks.

Environment, all optional:
  SHEET=<file>       write a sample of each tool's unclear links, without the tools' names, to check by hand
  SHEET_TOOLS=...    the tools to sample, as CodeMozo,Graphify,CBM
  PER=n              how many links of each tool to sample (12), or to print with MISSED (10)
  LABELS=<file>      the hand checks: one line per link, its key from the sheet, a tab, right or wrong
  JSON=<file>        write the totals as JSON
  WHY=1              print why each link was judged as it was
  MISSED=<tool>      print a sample of the calls that tool misses; MISSED_ALL=1 also those that leave
                     the file, MISSED_TO=1 with their targets
"""
import json, os, random, re, sqlite3, sys
from collections import Counter, defaultdict

LANG, C, R = sys.argv[1], sys.argv[2], sys.argv[3]
EXT = {"swift": ".swift", "scala": ".scala .sc", "lua": ".lua", "elixir": ".ex .exs", "haskell": ".hs",
       "ocaml": ".ml .mli", "bash": ".sh .bash", "r": ".r", "powershell": ".ps1 .psm1", "dart": ".dart",
       "zig": ".zig", "erlang": ".erl .hrl", "elm": ".elm", "groovy": ".groovy .gradle", "julia": ".jl",
       "objc": ".m .mm", "fsharp": ".fs .fsx"}[LANG].split()
ANY_CASE = LANG == "powershell"
SELF = {"self", "this", "Self", "$this", "__MODULE__"}
mine = lambda f: any(f.lower().endswith(e) for e in EXT)
fold = (lambda s: s.lower()) if ANY_CASE else (lambda s: s)

cache = {}
def text(f, n):
    if f not in cache:
        try:
            cache[f] = open(os.path.join(C, f), errors="replace").read().split("\n")
        except OSError:
            cache[f] = []
    ls = cache[f]
    return ls[n - 1] if 0 < n <= len(ls) else ""

def short(label, arity=False):
    """`arity`: the name may end in how many arguments it takes, as CodeMozo's Elixir `f/2`"""
    s = str(label).strip(".()").split("(")[0]
    if LANG == "objc":
        # `-spin:`, `+policyWithMode:`, `-[Winch spin:]`: the first part of the selector
        s = s.lstrip("-+[").split(" ")[-1].split(":")[0]
        return s.split(".")[-1]
    if LANG == "erlang" or arity:
        s = re.sub(r"/\d+$", "", s)
    return re.split(r"[.:]+|::|#", s)[-1]

defs = defaultdict(set)      # (file, name) -> lines, from every tool
calls = defaultdict(set)     # tool -> {(file, line, name, target file, target line)}
quals = {}                   # (file, line) -> qualified names that tools give the definition

# ---------- CodeMozo ----------
db = sqlite3.connect(f"file:{R}/cz.db?immutable=1", uri=True) if os.path.exists(f"{R}/cz.db") else None
for l in json.load(open(f"{R}/cz.json")):
    if l["kind"] == "call" and mine(l["from"]):
        calls["CodeMozo"].add((l["from"], l["line"], short(l["name"], LANG == "elixir"), l["to"], l.get("to_line", 0)))
        quals.setdefault((l["to"], l.get("to_line", 0)), set()).add(l["name"])

# ---------- Graphify ----------
g = json.load(open(f"{R}/g1.json"))
nodes = {}
for n in g["nodes"]:
    f = n.get("source_file") or ""
    line = str(n.get("source_location") or "").lstrip("L").split("-")[0]
    nodes[n["id"]] = (f, int(line) if line.isdigit() else 0, short(n.get("label", "")))
    if f and line.isdigit() and n.get("file_type") == "code":
        defs[f, fold(short(n.get("label", "")))].add(int(line))
for e in g.get("links") or g.get("edges"):
    if e["relation"] not in ("calls", "indirect_call"):
        continue
    (ff, _, _), (tf, tl, tn) = nodes.get(e["source"], ("", 0, "")), nodes.get(e["target"], ("", 0, ""))
    for seen in [e, *e.get("also_seen", [])]:
        f = seen.get("source_file") or ff
        line = str(seen.get("source_location") or "").lstrip("L").split("-")[0]
        if mine(f) and line.isdigit() and tf:
            calls["Graphify"].add((f, int(line), tn, tf, tl))

# ---------- CBM ----------
cb = sqlite3.connect(f"file:{R}/cbm-all.db?immutable=1", uri=True)
cb.text_factory = lambda b: b.decode(errors="replace")
spot = {}
for i, label, name, qn, f, line in cb.execute("select id,label,name,qualified_name,file_path,start_line from nodes"):
    spot[i] = (f or "", line or 0, short(name))
    if label in ("Function", "Method", "Class", "Interface", "Module", "Type", "Struct", "Enum", "Trait", "Protocol"):
        defs[f, fold(short(name))].add(line or 0)
        quals.setdefault((f, line or 0), set()).add(qn)
for s, t, props in cb.execute("select source_id,target_id,properties from edges where type='CALLS'"):
    p = json.loads(props or "{}")
    (ff, _, _), (tf, tl, tn) = spot[s], spot[t]
    if mine(ff) and p.get("line") and tf:
        calls["CBM"].add((ff, p["line"], tn, tf, tl))

# CodeMozo's own definitions count too: every tool's view of what is defined is pooled.
if db:
    q = "select r.name || '/' || f.path, s.line, s.name from symbol s join file f on f.id = s.file join repository r on r.id = f.repository where s.kind != 'module'"
    for path, line, name in db.execute(q):
        defs[path, fold(short(name, LANG == "elixir"))].add(line)

# A Swift `extension T` adds to a type, and is not the type that `T(...)` makes.
if LANG == "swift":
    ext = re.compile(r"\s*(?:@\w+(?:\([^)]*\))?\s+)*(?:(?:public|private|internal|fileprivate|open|package)\s+)*extension\b")
    for k in list(defs):
        defs[k] = {l for l in defs[k] if not ext.match(text(k[0], l))}

# A test block, as Zig's `test "std.ArrayList" {`, Elixir's `test "x" do`, Julia's `@testset "x"`
# or Bats' `@test "x"`, is no definition that a call means, whatever name a tool gives it.
block = re.compile(r"""\s*@?(test|testset|describe|context|it)\s*\(?\s*["']""")
for k in list(defs):
    defs[k] = {l for l in defs[k] if not block.match(text(k[0], l))}

# ---------- the rules ----------
def word(name, line):
    return re.search(r"(?<![\w$])" + re.escape(name) + r"(?![\w])", line, re.I if ANY_CASE else 0)

def fold_key(name):
    """Julia's `sort!` and Elixir's `valid?`: a tool may give the name without its mark"""
    return fold(name.rstrip("!?") if LANG in ("julia", "elixir") else name)

def use_key(c):
    name = selector(c[2], c[0], c[1]) if LANG == "objc" and c[2] and not word(c[2], text(c[0], c[1])) else c[2]
    return (c[0], c[1], fold_key(name))

DOTS = [r"\?\.", r"!\.", r"\."] + {"lua": [":"], "erlang": [":"], "r": [r"\$", "::", "@"], "powershell": ["::"],
                                        "dart": [r"\.\."]}.get(LANG, [])
SEP = "(" + "|".join(sorted(DOTS, key=len, reverse=True)) + ")"

def place(name, f, line):
    """The line of the use, from the one a tool gives: a call over several lines may be given by its first"""
    for k in range(0, 4):
        if k:
            # Only while the statement goes on
            prev, nxt = text(f, line + k - 1).rstrip(), text(f, line + k).lstrip()
            depth = sum(text(f, line + j).count(o) - text(f, line + j).count(c) for j in range(k) for o, c in ("()", "[]"))
            if not (depth > 0 or prev.endswith(tuple("([{,.=+-*/&|\\:?<>")) or nxt.startswith(tuple(".)]?:|&+-"))):
                return None
        if word(name, text(f, line + k)):
            return text(f, line + k)
    return None

def receivers(name, line):
    """What each use of the name on the line is on"""
    flags = re.I if ANY_CASE else 0
    return [receiver_at(line[: m.start()].rstrip()) for m in re.finditer(r"(?<![\w$])" + re.escape(name) + r"(?![\w])", line, flags)]

def receiver_at(before):
    if LANG == "objc" and re.search(r"\[\s*([\w$]+)\s*$", before):    # `[self spin:1]`
        return re.search(r"\[\s*([\w$]+)\s*$", before).group(1)
    if LANG == "objc" and re.search(r"\]\s*$", before):                  # `[[self alloc] init]`
        return "]"
    if re.fullmatch(r"\s*" + SEP, before):
        return "..."
    m2 = re.search(r"([\w$]+|\)|\]|\})\s*" + SEP + r"\s*$", before)
    return m2.group(1) if m2 else None

def file_defs(f, name):
    return {l for l in defs.get((f, fold(name)), ()) if l > 0}

def near(lines, at):
    return any(abs(at - l) <= 3 for l in lines)

def of_target(on, name, tf, tl):
    """Whether `on` names the file, module or class that the target is in"""
    stem = os.path.splitext(os.path.basename(tf))[0]
    # OCaml's `Lwt_unix` is `lwt_unix.ml`.
    if on.lower() == stem.lower():
        return True
    pat = r"(^|[./:])" + re.escape(on) + r"[.:/]+" + re.escape(name) + r"$"
    return any(re.search(pat, q, re.I if ANY_CASE else 0) for k in range(-1, 4) for q in quals.get((tf, tl + k), ()))

def selector(name, f, line):
    """Objective-C: a tool may write `evaluateServerTrust:forDomain:` as `evaluateServerTrustforDomain`.
    The first part of the selector, when the parts on the line make the name."""
    # The parts in order, with other messages between them, as `[a x:[b y:1] z:2]` for `xz`
    parts = re.findall(r"(\w+)\s*:", " ".join(text(f, line + k) for k in range(0, 30)))
    for i, first in enumerate(parts):
        rest = name[len(first):] if name.startswith(first) else None
        for p in parts[i + 1:]:
            if not rest:
                break
            if rest.startswith(p):
                rest = rest[len(p):]
        if rest == "":
            return first
    return name

def module_at(f, line):
    """Elixir: the full name of the module that a line is in, from the `defmodule` lines above it.
    A module whose `end`, as far in as its `defmodule`, comes before the line is not around it."""
    names, indent = [], None
    for n in range(line, 0, -1):
        t = text(f, n)
        m = re.match(r"(\s*)defmodule\s+([\w.]+)", t)
        if indent is None:
            indent = len(t) - len(t.lstrip()) + (1 if m else 0)
        if m and len(m.group(1)) < indent:
            closed = re.compile(re.escape(m.group(1)) + r"end\b")
            if any(closed.match(text(f, k)) for k in range(n + 1, line)):
                continue
            names.insert(0, m.group(2))
            indent = len(m.group(1))
    return ".".join(names)

as_names = {}
def aliases(f):
    """Elixir: what each `alias Harbor.Ship, as: S` of a file names, as {"S": "Harbor.Ship"}"""
    if f not in as_names:
        text(f, 1)
        whole = "\n".join(cache[f])
        as_names[f] = {a: x for x, a in re.findall(r"\balias\s+([\w.]+)\s*,\s*as:\s*([A-Z]\w*)", whole)}
    return as_names[f]

def same_module(written, full):
    """Whether `Ship` or `Harbor.Ship`, as the code writes it, can name the module `Harbor.Ship`"""
    return bool(full) and (full == written or full.endswith("." + written) or written.endswith("." + full))

def elixir(c):
    """Elixir: the verdict for a use written without the name that it means, or None"""
    f, line, name, tf, tl = c
    t = text(f, line)
    m = re.match(r"\s*use\s+([A-Z][\w.]*)", t)
    if name == "__using__" and m:
        written = aliases(f).get(m.group(1), m.group(1))
        if not re.match(r"\s*defmacro\s+__using__\b", text(tf, tl)):
            return "wrong", "no such definition there"
        if same_module(written, module_at(tf, tl)):
            return "right", "use of the module of the target"
        return "wrong", "use of another module"
    target = re.match(r"\s*defmodule\s+([\w.]+)", text(tf, tl))
    if not target or "%" not in t:
        return None
    if "%__MODULE__" in t and tf == f and module_at(f, line) == module_at(tf, tl):
        return "right", "struct of the module that the line is in"
    for w in re.findall(r"%([A-Z]\w*)\s*\{", t):
        if w in aliases(f) and aliases(f)[w].split(".")[-1] == name and same_module(aliases(f)[w], module_at(tf, tl)):
            return "right", "struct of the module that an alias names"
    return None

def judge(c):
    f, line, name, tf, tl = c
    if LANG == "elixir" and name and not word(name, text(f, line)):
        verdict = elixir(c)
        if verdict:
            return verdict
    if LANG == "objc" and name and not word(name, text(f, line)):
        name = selector(name, f, line)
        if name != c[2]:
            # The definition is written in parts too
            tl_text = " ".join(text(tf, tl + k) for k in range(0, 4))
            if not word(name, tl_text):
                return "wrong", "no such definition there"
    at = place(name, f, line) if name else None
    if at is None:
        return "wrong", "name not at the use"
    if not any(word(name, text(tf, tl + k)) for k in range(-1, 4)):
        return "wrong", "no such definition there"
    if block.match(text(tf, tl)):
        return "wrong", "a test block, which no call means"
    ons = receivers(name, at)
    # Of the uses of the name on the line, the one that fits the target best
    on_target = [o for o in ons if o and o not in SELF and of_target(o, name, tf, tl)]
    plain = [o for o in ons if o is None or o in SELF]
    if on_target:
        on = on_target[0]
    elif tf == f and plain:
        on = plain[0]
    else:
        on = ons[0]
    here = file_defs(f, name)
    # Julia's `Base.parent(x::SubDataFrame) = ...` adds a method to a function of another module:
    # which method a plain `parent(y)` runs depends on the type of `y`.
    if LANG == "julia" and (on is None or on in SELF) and re.match(r"\s*(function\s+)?[A-Z]\w*(\.\w+)*\.(\w+[!?]?|\(.+?\))\s*[({]", text(tf, tl)):
        return "unclear", "a method of a function of another module"
    if tf == f:
        if on is None or on in SELF:
            if len(here) == 1 and near(here, tl):
                return "right", "plain call, one definition in the file"
            return "unclear", "same file, the name is defined %d times" % len(here)
        if of_target(on, name, tf, tl):
            return "right", "call on the module or class of the target"
        return "unclear", "same file, call on " + ("a value" if on in ")]}" else "a variable")
    if on and on not in SELF and of_target(on, name, tf, tl):
        return "right", "call on the module or class of the target"
    if (on is None or on in SELF) and here and not near(here, tl):
        # It may be nested in something else of the file, and not seen where the use is.
        return "unclear", "leaves the file, which has a definition of the name too"
    return "unclear", "leaves the file, " + ("plain call" if on is None else "call on " + ("self" if on in SELF else "a variable"))

labels = {}
if os.environ.get("LABELS") and os.path.exists(os.environ["LABELS"]):
    for row in open(os.environ["LABELS"]):
        k, v = row.rstrip("\n").split("\t")[:2]
        labels[k] = v

key = lambda c: f"{c[0]}:{c[1]}:{c[2]}->{c[3]}:{c[4]}"
verdicts = {}
for tool, cs in calls.items():
    for c in cs:
        if c not in verdicts:
            v, why = judge(c)
            if v == "unclear" and key(c) in labels and labels[key(c)] in ("right", "wrong"):
                v, why = labels[key(c)], "checked by hand"
            verdicts[c] = (v, why)

# The pool of uses known to be calls of the code itself, and what each means
truth = defaultdict(set)
for c, (v, _) in verdicts.items():
    if v == "right":
        truth[use_key(c)].add((c[3], c[4]))

print(f"{LANG}: {len({c[0] for cs in calls.values() for c in cs})} files with calls, {len(truth)} uses known right")
inside_truth = {u for u, ts in truth.items() if any(t[0] == u[0] for t in ts)}
print(f"  {'tool':9} {'calls':>6} {'inside':>7} {'leave':>6} {'right':>6} {'wrong':>6} {'unclear':>8} {'wrong %':>8} {'recall in':>9} {'recall all':>10} {'est. wrong':>10}")
out = {}
for tool in ("CodeMozo", "Graphify", "CBM"):
    cs = calls.get(tool, set())
    v = Counter(verdicts[c][0] for c in cs)
    inside = sum(c[0] == c[3] for c in cs)
    hit = {use_key(c) for c in cs if (c[3], c[4]) in truth.get(use_key(c), ())}
    found, found_in = len(hit), len(hit & inside_truth)
    judged = v["right"] + v["wrong"]
    wp = 100 * v["wrong"] / judged if judged else 0
    rc = 100 * found / len(truth) if truth else 0
    ri = 100 * found_in / len(inside_truth) if inside_truth else 0
    # The unclear ones, as wrong as the hand-checked sample of them
    hand = Counter(verdicts[c][0] for c in cs if verdicts[c][1] == "checked by hand")
    share = hand["wrong"] / (hand["right"] + hand["wrong"]) if hand["right"] + hand["wrong"] else None
    if cs and not v["unclear"]:
        share = 0.0
    est = (v["wrong"] + share * v["unclear"]) / len(cs) * 100 if share is not None and cs else None
    shown = f"{est:9.1f}%" if est is not None else f"{'-':>10}"
    print(f"  {tool:9} {len(cs):6} {inside:7} {len(cs) - inside:6} {v['right']:6} {v['wrong']:6} {v['unclear']:8} {wp:7.1f}% {ri:8.1f}% {rc:9.1f}% {shown} {'(' + str(hand['right']) + '/' + str(hand['wrong']) + ')' if hand else ''}")
    out[tool] = dict(calls=len(cs), inside=inside, right=v["right"], wrong=v["wrong"], unclear=v["unclear"], found=found, found_in=found_in,
                     hand_right=hand["right"], hand_wrong=hand["wrong"], est_wrong=est)
    if os.environ.get("WHY"):
        for why, n in Counter(verdicts[c][1] for c in cs).most_common():
            print(f"      {n:6}  {why}")
out["pool"], out["pool_in"] = len(truth), len(inside_truth)
if os.environ.get("MISSED"):
    have = {use_key(c) for c in calls.get(os.environ["MISSED"], ())}
    random.seed(5)
    # MISSED_ALL=1: also the calls that leave the file
    gone = sorted(u for u in (truth if os.environ.get("MISSED_ALL") else inside_truth) if u not in have)
    for f, line, name in random.sample(gone, min(int(os.environ.get("PER", "10")), len(gone))):
        to = " -> " + ",".join(sorted({t for t, _ in truth[(f, line, name)]})) if os.environ.get("MISSED_TO") else ""
        print(f"  missed {f}:{line} {name}{to} | {text(f, line).strip()[:140]}")
if os.environ.get("JSON"):
    json.dump(out, open(os.environ["JSON"], "w"))

# A sample of the unclear ones of each tool, for a hand check: without the tools' names, in no
# order, each link once
if os.environ.get("SHEET"):
    random.seed(7)
    n = int(os.environ.get("PER", "12"))
    picked = set()
    for tool in os.environ.get("SHEET_TOOLS", "CodeMozo,Graphify,CBM").split(","):
        todo = sorted(c for c in calls.get(tool, ()) if verdicts[c][0] == "unclear" and key(c) not in labels)
        picked.update(random.sample(todo, min(n, len(todo))))
    picked = sorted(picked)
    random.shuffle(picked)
    with open(os.environ["SHEET"], "w") as w:
        for c in picked:
            f, line, name, tf, tl = c
            w.write(f"## {key(c)}\n   call of `{name}` in {f}, line {line}; said to mean the definition in {tf}, line {tl}\n")
            for k in range(-3, 2):
                w.write(f"    {'>' if k == 0 else ' '} {line + k:5} | {text(f, line + k).rstrip()[:170]}\n")
            w.write(f"    def {tl:5} | {text(tf, tl).rstrip()[:170]}\n")
