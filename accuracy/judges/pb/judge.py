"""A judge for PowerScript, written apart from CodeMozo: its own tokenizer, its own reading of objects,
and PowerBuilder's rules for names. No compiler for PowerBuilder runs here, so this is the reference.

    python3 -I judge.py <corpus of text files> <out folder>

Writes defs.tsv, refs.tsv and bases.tsv as score2.py reads them. A call whose meaning is not clear
from the declared types (a dynamic call on an unknown object, the result of a call) gets no meaning.
"""
import os, re, sys
from collections import defaultdict

ROOT, OUT = sys.argv[1], sys.argv[2]
KINDS = ("sru", "srw", "srf", "srm", "sra", "srs", "srx")
KEYWORDS = set("""if then else elseif end for to step next do while until loop choose case is return exit continue
and or not create destroy call halt goto try catch finally throw throws this parent super true false function subroutine
event type global shared local public private protected system constant ref readonly using within from post trigger
dynamic static on forward variables prototypes library alias rpcfunc descriptor autoinstantiate native close
select selectblob update updateblob insert delete declare fetch open commit rollback connect disconnect execute prepare
describe into values set where""".split())
SQL = set("select selectblob update updateblob insert delete declare fetch open close commit rollback connect disconnect execute prepare describe".split())
GLOBALS = {"sqlca", "sqlda", "sqlsa", "error", "message"}

# ---------- tokens ----------
TOKEN = re.compile(r"""
  (?P<ws>[ \t\r\f\v ﻿]+)
 |(?P<cont>&[ \t\r]*\n)
 |(?P<nl>\n)
 |(?P<line>//[^\n]*)
 |(?P<block>/\*)
 |(?P<str>"(?:[^"~\n]|~.|&[ \t\r]*\n)*"|'(?:[^'~\n]|~.|&[ \t\r]*\n)*')
 |(?P<enum>[A-Za-z_][\w$#%-]*!)
 |(?P<num>\d+(?:\.\d*)?(?:[eE][+-]?\d+)?|\.\d+)
 |(?P<id>[^\W\d][\w$#%-]*|\#[\w$#%-]+)
 |(?P<op>::|\+\+|--|\+=|-=|\*=|/=|\^=|<>|<=|>=|[-+*/^=<>(),.\[\]{}:;`!@&~])
""", re.X | re.U)


def tokens(text):
    """Statements, each a list of (kind, text, line). A statement ends at `;` or the end of a line."""
    out, cur, line, i = [], [], 1, 0
    while i < len(text):
        m = TOKEN.match(text, i)
        if not m:
            i += 1
            continue
        kind, val = m.lastgroup, m.group()
        if kind == "block":
            depth, j = 1, m.end()
            while j < len(text) and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            line += text.count("\n", i, j)
            i = j
            continue
        if kind in ("nl",) or (kind == "op" and val == ";"):
            if cur:
                out.append(cur)
            cur = []
        elif kind not in ("ws", "line", "cont"):
            cur.append((kind, val, line))
        line += val.count("\n")
        i = m.end()
    if cur:
        out.append(cur)
    return out


def low(t):
    return t[1].lower()


# ---------- reading objects ----------
class Cls:
    def __init__(s, file, name, line, ancestor, within):
        s.file, s.name, s.line, s.ancestor, s.within = file, name, line, ancestor, within
        s.full = name
        s.funcs = defaultdict(list)  # lower name -> [(defname, arity, line)]
        s.events = {}  # lower name -> (defname, line)
        s.vars = {}  # lower name -> type (lower)
        s.parent = None  # Cls it is within


class Obj:
    """One file"""
    def __init__(s, path):
        s.path = path
        s.classes = []  # Cls; the object first once known
        s.main = None
        s.shared = {}
        s.globals = {}  # global variables declared here: lower name -> type
        s.gfuncs = defaultdict(list)  # global functions: lower -> [(defname, arity, line)]
        s.bodies = []  # (Cls or None, defname, params {lower: type}, statements, start, end)
        s.defs = []  # (name, kind, at, start, end)


def params_of(toks):
    """`(ref long al_x, string as_y[])` -> ({name: type}, count)"""
    out, depth, cur, n = {}, 0, [], 0
    inside = False
    for t in toks:
        if t[1] == "(" and depth == 0:
            depth, inside = 1, True
            continue
        if not inside:
            continue
        if t[1] == "(":
            depth += 1
        if t[1] == ")":
            depth -= 1
            if depth == 0:
                break
        if t[1] == "," and depth == 1:
            if cur:
                out[cur[-1].lower()] = cur[-2].lower() if len(cur) > 1 else ""
                n += 1
            cur = []
            continue
        if t[0] == "id" and low(t) not in ("ref", "readonly"):
            cur.append(t[1])
    if cur:
        out[cur[-1].lower()] = cur[-2].lower() if len(cur) > 1 else ""
        n += 1
    return out, n


def declaration(st):
    """`[access] [constant] type name [= v], name2[n]` -> [(name, type)] or None"""
    toks = [t for t in st]
    while toks and low(toks[0]) in ("public", "private", "protected", "privatewrite", "protectedwrite", "privateread", "protectedread", "constant", "global", "shared"):
        toks = toks[1:]
    if len(toks) < 2 or toks[0][0] != "id" or low(toks[0]) in KEYWORDS:
        return None
    ty = low(toks[0])
    i = 1
    if i < len(toks) and toks[i][1] == "{":  # decimal{2}
        while i < len(toks) and toks[i][1] != "}":
            i += 1
        i += 1
    if i >= len(toks) or toks[i][0] != "id":
        return None
    out, depth, expect = [], 0, True
    for t in toks[i:]:
        if t[1] in "([{":
            depth += 1
        elif t[1] in ")]}":
            depth -= 1
        elif depth == 0 and t[1] == ",":
            expect = True
        elif depth == 0 and expect:
            if t[0] != "id":
                return None
            out.append((t[1], ty))
            expect = False
        elif depth == 0 and t[1] not in ("=",) and not out:
            return None
    # `a = b` is an assignment, not a declaration: a declaration has a type then a name.
    if len(toks) > i + 1 and toks[i + 1][1] not in ("=", ",", "[") and toks[i + 1][1] != "":
        return None
    return out


def read(path, text):
    o = Obj(path)
    sts = tokens(text)
    within_of = {}
    i = 0
    cur = None  # the class whose events follow

    def find_class(name):
        for c in o.classes:
            if c.name.lower() == name.lower():
                return c
        return None

    def body_until(i, ends):
        """Statements of a body up to `end <one of ends>`; returns (statements, index after, end line)"""
        start = i
        while i < len(sts):
            s = sts[i]
            if len(s) >= 2 and low(s[0]) == "end" and low(s[1]) in ends:
                return sts[start:i], i + 1, s[0][2]
            i += 1
        return sts[start:], i, sts[-1][0][2]

    while i < len(sts):
        s = sts[i]
        w = [low(t) for t in s]
        if w[0] == "start" and len(w) > 3 and w[1:4] == ["of", "powerbuilder", "binary"]:
            break
        if w[:1] == ["forward"] and len(w) == 1:
            i += 1
            while i < len(sts) and [low(t) for t in sts[i][:2]] != ["end", "forward"]:
                x = [low(t) for t in sts[i]]
                if "type" in x[:2] and "within" in x:
                    nm = sts[i][x.index("type") + 1][1]
                    within_of[nm.lower()] = x[x.index("within") + 1]
                elif x[:1] == ["global"] and len(x) == 3:
                    if x[1] != x[2]:
                        o.globals[x[2]] = x[1]
                i += 1
            i += 1
            continue
        if ("type" in w[:2]) and len(w) > 3 and w[w.index("type") + 2:w.index("type") + 3] == ["from"] and w[0] in ("type", "global", "local"):
            k = w.index("type")
            name = s[k + 1][1]
            anc = [s[k + 3][1]]
            j = k + 4
            while j + 1 < len(s) and s[j][1] == "`":
                anc.append(s[j + 1][1])
                j += 2
            within = w[w.index("within") + 1] if "within" in w else None
            glob = w[0] == "global"
            if not glob and within is None:
                within = within_of.get(name.lower())
            if o.path.lower().endswith(".srf") and glob:
                # the global function's object: no class
                i += 1
                while i < len(sts) and [low(t) for t in sts[i][:2]] != ["end", "type"]:
                    i += 1
                i += 1
                cur = None
                continue
            c = Cls(path, name, s[k + 1][2], [a.lower() for a in anc], within)
            o.classes.append(c)
            if glob and o.main is None:
                o.main = c
            cur = c
            i += 1
            while i < len(sts) and [low(t) for t in sts[i][:2]] != ["end", "type"]:
                x = sts[i]
                xw = [low(t) for t in x]
                if "event" in xw[:2]:
                    e = xw.index("event")
                    if e + 1 < len(x):
                        n = e + 1
                        if xw[n] == "type":
                            n += 2
                            while n < len(x) and x[n][1] == "{":
                                while x[n][1] != "}":
                                    n += 1
                                n += 1
                        if n < len(x):
                            c.events.setdefault(xw[n], (x[n][1], x[n][2], True))
                else:
                    d = declaration(x)
                    if d:
                        for nm, ty in d:
                            if nm.lower() != ty:
                                c.vars[nm.lower()] = ty
                i += 1
            i += 1
            continue
        if len(w) >= 2 and w[1] == "variables" and w[0] in ("type", "shared", "global"):
            scope = w[0]
            i += 1
            while i < len(sts) and [low(t) for t in sts[i][:2]] != ["end", "variables"]:
                x = sts[i]
                if x and x[-1][1] == ":":
                    i += 1
                    continue
                if x and len(x) >= 2 and x[1][1] == ":" and low(x[0]) in ("public", "private", "protected"):
                    x = x[2:]
                d = declaration(x) if x else None
                for nm, ty in d or []:
                    if scope == "global":
                        if nm.lower() != ty:
                            o.globals[nm.lower()] = ty
                    elif scope == "shared":
                        o.shared[nm.lower()] = ty
                    else:
                        target = o.main or (o.classes[0] if o.classes else None)
                        if target:
                            target.vars[nm.lower()] = ty
                i += 1
            i += 1
            continue
        if len(w) >= 2 and w[1] == "prototypes":
            i += 1
            while i < len(sts) and [low(t) for t in sts[i][:2]] != ["end", "prototypes"]:
                x = sts[i]
                xw = [low(t) for t in x]
                if ("library" in xw or "rpcfunc" in xw) and ("function" in xw or "subroutine" in xw):
                    k = xw.index("function") + 2 if "function" in xw else xw.index("subroutine") + 1
                    if k < len(x):
                        nm = x[k][1]
                        _, n = params_of(x[k + 1:])
                        target = o.main or (o.classes[0] if o.classes else None)
                        if target:
                            target.funcs[nm.lower()].append((f"{target.name}.{nm}", n, x[k][2]))
                        else:
                            o.gfuncs[nm.lower()].append((nm, n, x[k][2]))
                i += 1
            i += 1
            continue
        fk = None
        for kw in ("function", "subroutine"):
            if kw in w[:2] and w[0] in (kw, "public", "private", "protected", "global"):
                fk = kw
        if fk:
            k = w.index(fk) + (2 if fk == "function" else 1)
            while k < len(s) and s[k][1] == "{":
                while s[k][1] != "}":
                    k += 1
                k += 1
            nm = s[k][1]
            ps, n = params_of(s[k + 1:])
            body, i, end = body_until(i + 1, (fk,))
            owner = None if o.path.lower().endswith(".srf") or w[0] == "global" else (o.main or (o.classes[0] if o.classes else None))
            if owner:
                dn = f"{owner.full_name()}.{nm}" if hasattr(owner, "full_name") else f"{owner.name}.{nm}"
                owner.funcs[nm.lower()].append((dn, n, s[k][2]))
            else:
                dn = nm
                o.gfuncs[nm.lower()].append((nm, n, s[k][2]))
            o.bodies.append([owner, dn, ps, body, s[k][2], end])
            continue
        if "event" in w[:2] and w[0] in ("event", "public", "private", "protected"):
            k = w.index("event") + 1
            if w[k] == "type":
                k += 2
                while k < len(s) and s[k][1] == "{":
                    while s[k][1] != "}":
                        k += 1
                    k += 1
            owner = cur
            if k + 1 < len(s) and s[k + 1][1] == "::":
                ctrl = s[k][1]
                owner = find_class(ctrl)
                if owner is None:
                    main = o.main
                    owner = Cls(path, ctrl, s[k][2], [main.ancestor[0] if main else "", ctrl.lower()] if main else [], main.name.lower() if main else None)
                    owner.inherited_control = True
                    o.classes.append(owner)
                k += 2
            nm = s[k][1]
            ps, _ = params_of(s[k + 1:])
            body, i, end = body_until(i + 1, ("event",))
            if owner is not None:
                owner.events[nm.lower()] = (nm, s[k][2], False)
                o.bodies.append([owner, ("EVENT", nm), ps, body, s[k][2], end])
            continue
        if w[0] == "on" and len(s) >= 2:
            if len(s) >= 4 and s[2][1] == ".":
                owner, nm = find_class(s[1][1]), s[3][1]
            else:
                owner, nm = cur, s[1][1]
            body, i, end = body_until(i + 1, ("on",))
            if owner is not None:
                owner.events.setdefault(nm.lower(), (nm, s[1][2], False))
                o.bodies.append([owner, ("EVENT", nm), {}, body, s[0][2], end])
            continue
        if w[0] == "global" and len(w) == 3 and s[1][0] == "id" and s[2][0] == "id":
            if w[1] != w[2]:
                o.globals[w[2]] = w[1]
        i += 1
    # nest the classes: full names
    by = {c.name.lower(): c for c in o.classes}
    for c in o.classes:
        if c is o.main:
            continue
        host = by.get(c.within) if c.within else None
        c.parent = host if host is not None and host is not c else o.main
    for c in o.classes:
        names, x, seen = [], c, set()
        while x is not None and id(x) not in seen:
            seen.add(id(x))
            names.append(x.name)
            x = x.parent
        c.full = ".".join(reversed(names))
    # names of functions written before the classes were nested. Overloads share the spelling of
    # the first, as they share a name.
    for c in o.classes:
        for k, lst in c.funcs.items():
            first = lst[0][0].split('.')[-1]
            c.funcs[k] = [(f"{c.full}.{first}", n, ln) for d, n, ln in lst]
    for b in o.bodies:
        owner, dn = b[0], b[1]
        if isinstance(dn, tuple):
            b[1] = f"{owner.full}.{dn[1]}"
        elif owner is not None:
            lst = owner.funcs.get(dn.split('.')[-1].lower())
            b[1] = lst[0][0] if lst else f"{owner.full}.{dn.split('.')[-1]}"
    return o


# ---------- the corpus ----------
def library(path):
    """(repo, library key) of a file: `x.pbl/` or `ws_objects/x.pbl.src/`"""
    lowp = path.lower()
    for mark in (".pbl.src/", ".pbl/"):
        at = lowp.rfind(mark)
        if at >= 0:
            key = lowp[: at + 4]
            if mark == ".pbl.src/" and "ws_objects/" in key:
                b, a = key.rsplit("ws_objects/", 1)
                key = b + a
            return key
    return None


import importlib.util
# pbl.py, beside this file, reads the source of each object out of a .pbl library.
_spec = importlib.util.spec_from_file_location("pbl", os.path.join(os.path.dirname(os.path.abspath(__file__)), "pbl.py"))
pbl = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(pbl)


def decode(body, uni):
    if uni:
        text = body.decode("utf-16-le", errors="replace")
    else:
        try:
            text = body.decode("utf-8")
        except UnicodeDecodeError:
            text = body.decode("latin-1")
    return text.replace("\x00", "").lstrip("\ufeff")


objs = {}
TEXT = {}
libraries = []  # (full path, path from the root) of each .pbl file
targets = defaultdict(list)  # repo -> [set of library keys]
for repo in sorted(os.listdir(ROOT)):
    rd = os.path.join(ROOT, repo)
    if not os.path.isdir(rd):
        continue
    for d, _, fs in os.walk(rd):
        for f in fs:
            full = os.path.join(d, f)
            rel = os.path.relpath(full, ROOT).replace(os.sep, "/")
            ext = f.rsplit(".", 1)[-1].lower()
            if ext in KINDS:
                raw = open(full, "rb").read()
                text = decode(raw[2:], True) if raw[:2] == b"\xff\xfe" else decode(raw, False)
                TEXT[rel] = text
                objs[rel] = read(rel, text)
            elif ext == "pbl":
                libraries.append((full, rel))
            elif ext in ("pbt", "pbproj"):
                text = open(full, encoding="utf-8", errors="replace").read()
                here = os.path.dirname(rel)
                if ext == "pbt":
                    m = re.search(r'(?im)^\s*liblist\s+"([^"]*)"', text)
                    libs = m.group(1).split(";") if m else []
                else:
                    libs = re.findall(r'<Library\s+Path="([^"]*)"', text)
                keys = []  # in the order PowerBuilder looks in them
                for lib in libs:
                    lib = lib.replace("\\\\", "/").replace("\\", "/").strip()
                    if not lib:
                        continue
                    parts = []
                    for p in (here + "/" + lib).split("/"):
                        if p in ("", "."):
                            continue
                        if p == "..":
                            parts and parts.pop()
                        else:
                            parts.append(p)
                    key = "/".join(parts).lower()
                    if key not in keys:
                        keys.append(key)
                targets[repo].append(keys)

# The objects of a library, unless the repository has the object as a file
exported = {(library(p), p.rsplit("/", 1)[-1].lower()) for p in objs}
for full, rel in libraries:
    entries, uni = pbl.read(full)
    for name, (body, _comment, _size) in entries.items():
        lname = name.lower()
        if lname.rsplit(".", 1)[-1] not in KINDS or (rel.lower(), lname) in exported or (None, lname) in exported:
            continue
        v = f"{rel}/{name}"
        TEXT[v] = decode(body, uni)
        objs[v] = read(v, TEXT[v])

repo_of = lambda p: p.split("/")[0]
lib_of = {p: library(p) for p in objs}
libs_in_repo = defaultdict(set)
for p, k in lib_of.items():
    if k:
        libs_in_repo[repo_of(p)].add(k)
# a library named outside the repository is found by its file name, if one library has it
for repo, ts in targets.items():
    for t in ts:
        for k in list(t):
            if k not in libs_in_repo[repo]:
                same = [x for x in libs_in_repo[repo] if x.rsplit("/", 1)[-1] == k.rsplit("/", 1)[-1]]
                if len(same) == 1 and same[0] not in t:
                    t[t.index(k)] = same[0]


def sees(path):
    """The library keys that code in this file sees, or None for every library of the repository"""
    k = lib_of[path]
    if not k:
        return None
    seen = {k}
    found = False
    for t in targets[repo_of(path)]:
        if k in t:
            seen |= set(t)
            found = True
    return seen if found else None


objects_by_name = defaultdict(list)  # (repo, lower name) -> [Cls] of top level objects
gfuncs = defaultdict(list)  # (repo, lower) -> [(path, defname, arity)]
gvars = defaultdict(list)  # (repo, lower) -> [(path, type)]
for p, o in objs.items():
    if o.main:
        objects_by_name[repo_of(p), o.main.name.lower()].append(o.main)
    # PowerBuilder finds a global function by the name of its object, which is the file's name
    named_as = p.rsplit("/", 1)[-1].rsplit(".", 1)[0].lower()
    for k, lst in o.gfuncs.items():
        if p.lower().endswith(".srf") and k != named_as:
            continue
        for dn, n, ln in lst:
            gfuncs[repo_of(p), k].append((p, dn, n))
    for k, ty in o.globals.items():
        gvars[repo_of(p), k].append((p, ty))


def visible(path, items, where=lambda x: x):
    """The items that this file's code gets: each target that lists its library takes the item of
    the first library in its list that has one"""
    s = sees(path)
    if s is None:
        return items
    out = []
    for t in targets[repo_of(path)]:
        if lib_of[path] not in t:
            continue
        ranked = [(t.index(lib_of[where(x)]), i) for i, x in enumerate(items) if lib_of[where(x)] in t]
        if ranked:
            best = min(r for r, _ in ranked)
            for r, i in ranked:
                if r == best and items[i] not in out:
                    out.append(items[i])
    return out


def classes_named(path, name):
    if not name:
        return []
    found = objects_by_name.get((repo_of(path), name.lower()), [])
    return visible(path, found, lambda c: c.file)


def direct(c):
    """The classes that `c` says it inherits from: one, or one per target that has it"""
    if not c.ancestor:
        return []
    if len(c.ancestor) == 1:
        return classes_named(c.file, c.ancestor[0])
    # `w_anc`cb_ok`: the control of the ancestor window
    return [x for w in classes_named(c.file, c.ancestor[0]) for x in objs[w.file].classes if x.name.lower() == c.ancestor[-1] and x is not w]


def ancestors(c, path, depth=0):
    """Every class that `c` inherits from, nearest first. An ancestor that two targets name
    differently is each of them."""
    out, todo, seen = [], [c], {id(c)}
    while todo:
        x = todo.pop(0)
        for a in direct(x):
            if id(a) not in seen:
                seen.add(id(a))
                out.append(a)
                todo.append(a)
    return out


def chain(c):
    return [c] + ancestors(c, c.file)


def own(x, name, event, arity):
    if event:
        if name in x.events:
            return [(x.file, f"{x.full}.{x.events[name][0]}")]
        return []
    lst = x.funcs.get(name, [])
    return [(x.file, d[0]) for d in lst if arity is None or d[1] == arity]


def members(c, name, event, arity, depth=0):
    """Definitions of `name` that `c` sees: its own, or else the nearest of each ancestor that the
    targets give it"""
    name = name.lower()
    found = own(c, name, event, arity)
    if found or depth > 30:
        return found
    out = []
    for a in direct(c):
        for m in members(a, name, event, arity, depth + 1):
            if m not in out:
                out.append(m)
    return out


def control(c, name):
    """A control `name` of class `c` (or of an ancestor): the class"""
    for x in chain(c):
        for y in objs[x.file].classes:
            if y.name.lower() == name and y.parent is x:
                # the descendant may write the control again
                for z in objs[c.file].classes:
                    if z.name.lower() == name and z.parent is c:
                        return z
                return y
    return None


def var_type(c, name):
    """The type of a variable of `c` or its ancestors, and the file that declares it: the type
    means what it means where the variable is declared"""
    for x in chain(c):
        if name in x.vars:
            return x.vars[name], x.file
    return None, None


# ---------- calls ----------
defs_out, refs_out, bases_out = [], [], set()
unknown = 0
skipped_files = 0
for p, o in objs.items():
    end_of_file = len(TEXT[p].split("\n")) + 1
    for c in o.classes:
        defs_out.append((p, c.full, "class", c.line, c.line, end_of_file if c is o.main else c.line))
        for a in direct(c):
            bases_out.add((f"{p}::{c.full}", f"{a.file}::{a.full}"))
        for k, ty in c.vars.items():
            pass
        for nm, (spelled, ln, declared) in c.events.items():
            if declared and not any(isinstance(b[1], str) and b[0] is c and b[1].split(".")[-1].lower() == nm for b in o.bodies):
                defs_out.append((p, f"{c.full}.{spelled}", "function", ln, ln, ln))
        for k, lst in c.funcs.items():
            for dn, n, ln in lst:
                if not any(b[1] == dn and b[4] == ln for b in o.bodies):
                    defs_out.append((p, dn, "function", ln, ln, ln))
    for b in o.bodies:
        owner, dn, ps, body, start, end = b
        defs_out.append((p, dn, "function", start, start, end))

    # A library that no target lists is built by none: no compiler would say what its names mean.
    if lib_of[p] and sees(p) is None:
        skipped_files += 1
        continue
    for owner, dn, ps, body, start, end in o.bodies:
        local = dict(ps)
        for st in body:
            d = declaration(st)
            if d and not any(t[1] == "(" for t in st[:2]):
                for nm, ty in d:
                    local[nm.lower()] = ty

        def type_of_name(n):
            """The classes a name stands for, as an object"""
            n = n.lower()
            if n == "this":
                return [owner] if owner else []
            if n == "parent":
                return [owner.parent] if owner and owner.parent else []
            ty = local.get(n)
            where = p
            if ty is None and owner is not None:
                x = owner
                while x is not None and ty is None:
                    ty, where = var_type(x, n)
                    where = where or p
                    if ty is None:
                        ctl = control(x, n)
                        if ctl:
                            return [ctl]
                    x = x.parent
            if ty is None:
                ty = o.shared.get(n)
            if ty is None:
                gs = visible(p, gvars.get((repo_of(p), n), []), lambda g: g[0])
                out = []
                for g, t in gs:
                    out.extend(x for x in classes_named(g, t) if x not in out)
                if gs:
                    return out
            if ty is None:
                # the object itself, as `w_main.of_x()`
                return classes_named(p, n)
            return classes_named(where, ty)

        def receiver(toks):
            """The classes of the object before `.`: a plain chain of names"""
            names = []
            j = len(toks) - 1
            while j >= 0:
                t = toks[j]
                if t[1] == "]":
                    depth = 0
                    while j >= 0:
                        if toks[j][1] == "]":
                            depth += 1
                        elif toks[j][1] == "[":
                            depth -= 1
                            if depth == 0:
                                break
                        j -= 1
                    j -= 1
                    continue
                if t[0] == "id":
                    names.append(t[1])
                    j -= 1
                    if j >= 0 and toks[j][1] == ".":
                        j -= 1
                        continue
                    if j >= 0 and toks[j][1] == "::":
                        return None
                    break
                if t[1] == ")":
                    return None
                return None
            if not names:
                return None
            names.reverse()
            cls = type_of_name(names[0])
            for n in names[1:]:
                nxt = []
                for c in cls:
                    ty, where = var_type(c, n.lower())
                    if ty:
                        nxt.extend(classes_named(where, ty))
                    else:
                        ctl = control(c, n.lower())
                        if ctl:
                            nxt.append(ctl)
                cls = nxt
            return cls

        def arity(toks, j):
            """Arguments of the call whose `(` is at j"""
            depth, n, empty = 0, 0, True
            for t in toks[j:]:
                if t[1] in "([{":
                    depth += 1
                    continue
                if t[1] in ")]}":
                    depth -= 1
                    if depth == 0:
                        break
                    continue
                if depth == 1:
                    empty = False
                    if t[1] == ",":
                        n += 1
            return 0 if empty else n + 1

        def emit(t, kind, short, found):
            global unknown
            meaning = "|".join(sorted({f"{f}::{d}" for f, d in found}))
            if not found:
                unknown += 1
            refs_out.append((p, t[2], 0, short, kind, dn, meaning))

        for st in body:
            w = [low(t) for t in st]
            if w and w[0] in SQL and w[0] not in ("update", "delete", "close", "open") or (w and w[0] in ("update", "delete", "close", "open") and not any(t[1] in ("(", ".", "=") for t in st[:2])):
                continue
            for j, t in enumerate(st):
                # `create n_x`
                if low(t) == "create" and j + 1 < len(st) and st[j + 1][0] == "id" and low(st[j + 1]) != "using":
                    nested = [x for x in o.classes if x is not o.main and x.name.lower() == low(st[j + 1])]
                    cls = nested or classes_named(p, st[j + 1][1])
                    if cls:
                        refs_out.append((p, st[j + 1][2], 0, cls[0].name, "new", dn, "|".join(f"{c.file}::{c.full}" for c in cls)))
                    continue
                # `call super::ue_x`
                if low(t) == "call" and j + 3 < len(st):
                    k = j + 1
                    anc = []
                    while k < len(st) and st[k][1] != "::":
                        if st[k][0] == "id":
                            anc.append(low(st[k]))
                        k += 1
                    if k + 1 < len(st):
                        nm = st[k + 1]
                        base = ancestors(owner, p) if owner and anc == ["super"] else []
                        if anc and anc != ["super"]:
                            base = [x for x in classes_named(p, anc[0])]
                            if len(anc) > 1:
                                base = [y for x in base for y in objs[x.file].classes if y.name.lower() == anc[-1] and y.parent is x]
                        found = []
                        for x in (direct(owner) if owner and anc == ["super"] else base):
                            for m in members(x, nm[1], True, None) or members(x, nm[1], False, None):
                                if m not in found:
                                    found.append(m)
                        if found or base:
                            emit(nm, "call", found[0][1].split(".")[-1] if found else nm[1], found)
                    continue
                if t[0] != "id" or j + 1 >= len(st) or st[j + 1][1] != "(":
                    continue
                name = t[1]
                if low(t) in KEYWORDS and low(t) not in ("open", "close", "update", "delete", "describe", "select"):
                    continue
                # what comes before: call kinds, then `.` or `::`
                k = j - 1
                event = False
                dyn = False
                while k >= 0 and low(st[k]) in ("event", "function", "post", "trigger", "dynamic", "static"):
                    event |= low(st[k]) == "event"
                    dyn |= low(st[k]) == "dynamic"
                    k -= 1
                n = arity(st, j + 1)
                # `Open(w_main)` and the like: PowerBuilder's function, which opens the window and
                # runs its open event
                if low(t) in ("open", "openwithparm", "opensheet", "opensheetwithparm") and not event and (k < 0 or st[k][1] not in (".", "::")):
                    if j + 3 < len(st) and st[j + 2][0] == "id" and st[j + 3][1] in (",", ")"):
                        cls = type_of_name(st[j + 2][1])
                        found = []
                        for c in cls:
                            for m in members(c, "open", True, None):
                                if m not in found:
                                    found.append(m)
                        if found:
                            emit(st[j + 2], "call", "open", found)
                    continue
                if k >= 0 and st[k][1] == ".":
                    cls = receiver(st[:k])
                    if cls is None:
                        continue
                    found = []
                    for c in cls:
                        found += members(c, name, event, None if dyn or event else n)
                    if not found and not cls:
                        continue
                    if not found:
                        # a function of PowerBuilder's own class, as dw_1.Retrieve()
                        continue
                    emit(t, "call", found[0][1].split(".")[-1], found)
                elif k >= 0 and st[k][1] == "::":
                    if k == 0 or st[k - 1][0] != "id" and low(st[k - 1]) != "super":
                        # `::f()`: the global function
                        found = [(f, d) for f, d, a in visible(p, gfuncs.get((repo_of(p), name.lower()), []), lambda g: g[0])]
                        if found:
                            emit(t, "call", found[0][1], found)
                        continue
                    anc = low(st[k - 1])
                    if anc == "super":
                        base = direct(owner) if owner else []
                    else:
                        base = classes_named(p, anc)
                    found = []
                    for x in base:
                        found += members(x, name, event, None if event else n)
                    if found:
                        emit(t, "call", found[0][1].split(".")[-1], found)
                else:
                    # unqualified: the object's functions and events, then the window's, then global
                    found = []
                    x = owner
                    while x is not None and not found:
                        found = members(x, name, event, n)
                        x = x.parent
                    if not found:
                        found = [(f, d) for f, d, a in visible(p, gfuncs.get((repo_of(p), name.lower()), []), lambda g: g[0]) if a == n]
                    if found:
                        emit(t, "call", found[0][1].split(".")[-1], found)

os.makedirs(OUT, exist_ok=True)
with open(f"{OUT}/defs.tsv", "w") as f:
    for d in defs_out:
        f.write("\t".join(map(str, d)) + "\n")
with open(f"{OUT}/refs.tsv", "w") as f:
    for r in refs_out:
        f.write("\t".join(map(str, r)) + "\n")
with open(f"{OUT}/bases.tsv", "w") as f:
    for a, b in sorted(bases_out):
        f.write(f"{a}\t{b}\n")
print(f"{skipped_files} files are in libraries that no target lists: their uses are not judged")
print(f"{len(objs)} files, {len(defs_out)} definitions, {len(refs_out)} uses ({unknown} without a meaning), {len(bases_out)} parents")
