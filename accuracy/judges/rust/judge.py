"""Turns rust-analyzer's SCIP indexes into the scorer's defs.tsv, refs.tsv and bases.tsv.

judge.py <work folder> <scip folder> <out folder>. Each index is named after its repository.
"""
import os
import re
import sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scip  # noqa: E402

WORK, SCIPS, OUT = sys.argv[1:4]
FUNCTIONS = {17, 26, 70, 80}
TYPES = {3, 11, 49, 53, 55}
FIELD, VARIANT, CONSTS, MACRO, MODULE = 15, 12, {8, 82}, 25, 29

TOKEN = re.compile(r"`[^`]*`|[^/#.!:\[\]()]+|[/#.!:\[\]()]")


def descriptors(sym):
    """[(kind, name)] of a SCIP symbol: namespace, type, term, method, macro, typeparam, param"""
    text = sym.split(" ", 4)[4]
    out, i = [], 0
    toks = TOKEN.findall(text)
    while i < len(toks):
        t = toks[i]
        if t == "[":
            out.append(("typeparam", toks[i + 1]))
            i += 3
            continue
        if t == "(":
            out.append(("param", toks[i + 1]))
            i += 3
            continue
        name = t.strip("`")
        nxt = toks[i + 1] if i + 1 < len(toks) else ""
        if nxt == "/":
            out.append(("namespace", name))
            i += 2
        elif nxt == "#":
            out.append(("type", name))
            i += 2
        elif nxt == "!":
            out.append(("macro", name))
            i += 2
        elif nxt == ":":
            out.append(("meta", name))
            i += 2
        elif nxt == "(":
            j = toks.index(")", i + 1)
            out.append(("method", name))
            i = j + 2  # past ")."
        elif nxt == ".":
            out.append(("term", name))
            i += 2
        else:
            i += 1
    return out


def clean_type(t):
    """The name CodeMozo gives the type of an impl block: `Fat<V, 1>` is Fat, `&'a [u8]` is [u8]"""
    t = t.strip("`").strip()
    changed = True
    while changed:
        changed = False
        for p in ("&mut ", "&", "*const ", "*mut ", "dyn ", "impl ", "mut "):
            if t.startswith(p):
                t, changed = t[len(p):].strip(), True
        m = re.match(r"'\w+\s+", t)
        if m:
            t, changed = t[m.end():], True
    base = t.split("<", 1)[0].strip().split("::")[-1]
    return base or t


INLINE = set()  # (package, module path) of each module written inside a file, as `mod tests { }`


def qual(sym):
    """`Type.method` as CodeMozo names it: the modules of files left out, a module written inside a
    file kept, an impl block named by its type"""
    parts, path = [], []
    package = tuple(sym.split(" ", 4)[:4])
    ds = descriptors(sym)
    for k, (kind, name) in enumerate(ds):
        if kind == "namespace":
            path.append(name)
            if (package, tuple(path)) in INLINE:
                parts.append(name)
            continue
        if kind == "type" and name == "impl":
            # impl#[Self][Trait]: the type the methods belong to
            if k + 1 < len(ds) and ds[k + 1][0] == "typeparam":
                parts.append(clean_type(ds[k + 1][1]))
            continue
        if kind == "typeparam" and k > 0 and (ds[k - 1] == ("type", "impl") or (ds[k - 1][0] == "typeparam" and k > 1 and ds[k - 2] == ("type", "impl"))):
            continue
        if kind in ("type", "term", "method"):
            parts.append(name)
    return ".".join(parts)


def impl_of(sym):
    """(self type, trait) of the impl block a symbol is in"""
    ds = descriptors(sym)
    for k, d in enumerate(ds):
        if d == ("type", "impl"):
            params = [clean_type(n) for kind, n in ds[k + 1:k + 3] if kind == "typeparam"]
            return (params + [None, None])[:2]
    return None, None


# ---------- read every index ----------
docs = {}  # path -> document
for name in sorted(os.listdir(SCIPS)):
    repo = name[: -len(".scip")]
    data = open(os.path.join(SCIPS, name), "rb").read()
    for d in scip.documents(data):
        full = os.path.normpath(os.path.join(WORK, repo, d["path"]))
        rel = os.path.relpath(full, WORK)
        if rel.startswith("..") or rel in docs:
            continue
        docs[rel] = d

info = {}  # symbol -> SymbolInformation
for d in docs.values():
    for s in d["symbols"]:
        info.setdefault(s["symbol"], s)

defined = defaultdict(list)  # symbol -> [(file, line, start, end)]
for path, d in docs.items():
    for o in d["occurrences"]:
        if o["roles"] & 1 and not o["symbol"].startswith("local"):
            r, e = o["range"], o["enclosing"] or o["range"]
            line = r[0] + 1
            start, end = e[0] + 1, (e[2] if len(e) == 4 else e[0]) + 1
            defined[o["symbol"]].append((path, line, start, end))


# A module of a file is defined at its first character, one written inside a file where it is.
for d in docs.values():
    for o in d["occurrences"]:
        sym = o["symbol"]
        if o["roles"] & 1 and sym.endswith("/") and not sym.startswith("local") and o["range"][:2] != [0, 0]:
            INLINE.add((tuple(sym.split(" ", 4)[:4]), tuple(n for k, n in descriptors(sym) if k == "namespace")))


def kind_of(sym):
    k = info.get(sym, {}).get("kind", 0)
    if k in FUNCTIONS:
        return "function"
    if k in TYPES:
        return "class"
    if k == FIELD:
        return "field"
    if k == VARIANT or k in CONSTS:
        return "constant"
    return None


# ---------- definitions ----------
os.makedirs(OUT, exist_ok=True)
func_spans = defaultdict(list)  # file -> [(start, end, name)]
with open(os.path.join(OUT, "defs.tsv"), "w") as out:
    for sym, places in sorted(defined.items()):
        kind = kind_of(sym)
        if not kind:
            continue
        name = qual(sym)
        if not name:
            continue
        if kind == "class" and descriptors(sym)[-1] == ("type", "impl"):
            continue
        for path, line, start, end in places:
            out.write(f"{path}\t{name}\t{kind}\t{line}\t{start}\t{end}\n")
            if kind == "function":
                func_spans[path].append((start, end, name))


def outer(path, line):
    """The outermost function around a line, as the scorer counts it"""
    best = None
    for start, end, name in func_spans.get(path, ()):
        if start <= line <= end and (best is None or (start, -end) < (best[0], -best[1])):
            best = (start, end, name)
    return best[2] if best else ""


# ---------- uses ----------
texts = {}


def text(path):
    if path not in texts:
        try:
            texts[path] = open(os.path.join(WORK, path), encoding="utf-8", errors="replace").read().split("\n")
        except OSError:
            texts[path] = []
    return texts[path]


USE = re.compile(r"^\s*(pub(\([^)]*\))?\s+)?use\b")
use_lines = {}


def in_use(path, line0):
    """Whether the line is part of a `use` item"""
    if path not in use_lines:
        lines, inside, marked = text(path), False, set()
        for i, ln in enumerate(lines):
            if not inside and USE.match(ln):
                inside = True
            if inside:
                marked.add(i)
                if ";" in ln:
                    inside = False
        use_lines[path] = marked
    return line0 in use_lines[path]


def called(path, line0, col):
    """Whether `(` follows, maybe after a turbofish `::<...>`"""
    lines = text(path)
    if line0 >= len(lines):
        return False
    rest = lines[line0][col:].lstrip()
    if rest.startswith("::<"):
        depth, i = 0, 2
        while i < len(rest):
            if rest[i] == "<":
                depth += 1
            elif rest[i] == ">":
                depth -= 1
                if depth == 0:
                    rest = rest[i + 1:].lstrip()
                    break
            i += 1
    return rest.startswith("(")


# A crate that the corpus has, but that a repository takes from crates.io in another version:
# what its names mean is not known for sure.
ours = {sym.split(" ")[2] for sym in defined if len(sym.split(" ")) > 3}

with open(os.path.join(OUT, "refs.tsv"), "w") as out:
    for path, d in sorted(docs.items()):
        for o in d["occurrences"]:
            sym, roles, r = o["symbol"], o["roles"], o["range"]
            if roles & 1 or sym.startswith("local") or not sym:
                continue
            k = info.get(sym, {}).get("kind", 0)
            if k in (MACRO, MODULE):
                continue
            line0, col = r[0], r[1]
            end_col = r[3] if len(r) == 4 else r[2]
            name = descriptors(sym)[-1][1] if descriptors(sym) else ""
            if roles & 2 or in_use(path, line0):
                kind = "import"
            elif k in FUNCTIONS and called(path, line0, end_col):
                kind = "call"
            else:
                kind = "ref"
            places = defined.get(sym)
            if places:
                q = qual(sym)
                meaning = "|".join(sorted({f"{p}::{q}" for p, *_ in places}))
            elif len(sym.split(" ")) > 3 and sym.split(" ")[2] in ours:
                meaning = ""
            else:
                meaning = "outside"
            out.write(f"{path}\t{line0 + 1}\t{col}\t{name}\t{kind}\t{outer(path, line0 + 1)}\t{meaning}\n")

# ---------- parents: `impl Trait for Type` ----------
types_by_name = defaultdict(list)
for sym, places in defined.items():
    if kind_of(sym) == "class" and descriptors(sym)[-1][0] == "type" and descriptors(sym)[-1][1] != "impl":
        for p, *_ in places:
            types_by_name[descriptors(sym)[-1][1]].append((p, qual(sym), sym.split(" ")[2]))
pairs = set()
for sym in defined:
    self_ty, trait = impl_of(sym)
    if not (self_ty and trait):
        continue
    pkg = sym.split(" ")[2]
    a = [t for t in types_by_name.get(self_ty, ()) if t[2] == pkg] or types_by_name.get(self_ty, [])
    b = [t for t in types_by_name.get(trait, ()) if t[2] == pkg] or types_by_name.get(trait, [])
    if len(a) == 1:
        for t in b[:3]:
            pairs.add((f"{a[0][0]}::{a[0][1]}", f"{t[0]}::{t[1]}"))
    # The methods of the block are named after its type in the file of the block, as
    # `[u8].as_bytes` or `u32.as_usize`: they belong to the trait too.
    for place, *_ in defined[sym]:
        for t in b[:3]:
            pairs.add((f"{place}::{self_ty}", f"{t[0]}::{t[1]}"))
with open(os.path.join(OUT, "bases.tsv"), "w") as out:
    for child, parent in sorted(pairs):
        out.write(f"{child}\t{parent}\n")
print(len(docs), "files,", sum(len(v) for v in defined.values()), "definitions")
