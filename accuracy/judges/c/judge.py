"""What clang says each name in a C or C++ corpus means. Reads only; builds and runs nothing.

    judge.py <corpus> <out> [c|cpp]

Each repository is parsed file by file with every folder of headers of its own and of the other
repositories, its own first. Writes defs.tsv, refs.tsv and bases.tsv for the scorer.
"""
import os, sys, re, json
from collections import defaultdict
from multiprocessing import Pool
import clang.cindex as ci

for lib in ("/usr/lib/llvm-14/lib/libclang.so.1", "/usr/lib/x86_64-linux-gnu/libclang-14.so.1", "/usr/lib/aarch64-linux-gnu/libclang-14.so.1"):
    if os.path.exists(lib):
        ci.Config.set_library_file(lib)
        break
K = ci.CursorKind
ROOT, OUT = sys.argv[1].rstrip("/"), sys.argv[2]
LANG = sys.argv[3] if len(sys.argv) > 3 else "c"
SKIP = {".git", "build", "out"}
SOURCES = (".c",) if LANG == "c" else (".c", ".cc", ".cpp", ".cxx")
HEADERS = (".h",) if LANG == "c" else (".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp")
TESTS = {"test", "tests", "testing", "example", "examples", "fuzz", "fuzzing", "bench", "benchmarks"}
SHIM = "/tmp/shim"

FUNCTIONS = {K.FUNCTION_DECL, K.CXX_METHOD, K.CONSTRUCTOR, K.DESTRUCTOR, K.FUNCTION_TEMPLATE, K.CONVERSION_FUNCTION}
CLASSES = {K.STRUCT_DECL, K.CLASS_DECL, K.UNION_DECL, K.CLASS_TEMPLATE, K.ENUM_DECL, K.CLASS_TEMPLATE_PARTIAL_SPECIALIZATION}
SCOPES = CLASSES | {K.NAMESPACE}


def files_of(repo):
    out = []
    for d, ds, fs in os.walk(f"{ROOT}/{repo}"):
        ds[:] = [x for x in ds if x not in SKIP]
        out += [f"{d}/{f}" for f in fs]
    return out


def include_dirs():
    """Each repository's folders of headers: its own first, then the others' outside tests."""
    repos = sorted(r for r in os.listdir(ROOT) if os.path.isdir(f"{ROOT}/{r}"))
    dirs = {}
    for r in repos:
        found = {os.path.dirname(f) for f in files_of(r) if f.endswith(HEADERS)}
        # `#include "util/coding.h"` is found from a folder above the header's, up to the repository's.
        if LANG == "cpp":
            for d in list(found):
                while d.count("/") > ROOT.count("/") + 1:
                    d = os.path.dirname(d)
                    found.add(d)
        dirs[r] = sorted(found, key=lambda d: (d.count("/"), d))
    out = {}
    for r in repos:
        others = [d for o in repos if o != r for d in dirs[o] if not set(d[len(ROOT) + 1:].split("/")[1:]) & TESTS]
        out[r] = dirs[r] + others
    return repos, out


def rel(path):
    path = path and os.path.normpath(path)
    return path[len(ROOT) + 1:] if path and path.startswith(ROOT + "/") else None


def qual(c):
    """The name of a definition with the classes and functions around it. C++: a namespace is no
    part of it, as code tools name a class by its file; a constructor is `Ship.constructor`."""
    parts = []
    while c is not None and c.kind != K.TRANSLATION_UNIT:
        if c.kind == K.NAMESPACE and LANG == "cpp":
            pass
        elif c.kind == K.CONSTRUCTOR:
            parts.append("constructor")
        elif c.kind == K.DESTRUCTOR:
            parts.append("finalize")
        elif c.kind in SCOPES or c.kind in FUNCTIONS:
            parts.append(c.spelling or "(anonymous)")
        c = c.semantic_parent
    return ".".join(reversed(parts))


def callee(call):
    """The name a call is written with: `sail` of `ship->sail(1)` and of `fleet::make()`"""
    kids = list(call.get_children())
    c = kids[0] if kids else None
    while c is not None and c.kind in (K.UNEXPOSED_EXPR, K.PAREN_EXPR):
        k = list(c.get_children())
        c = k[0] if k else None
    if c is not None and c.kind in (K.MEMBER_REF_EXPR, K.DECL_REF_EXPR, K.OVERLOADED_DECL_REF):
        return c
    return None


def ident_at(lines, line, col):
    """The name written at this place, to tell code written here from code a macro wrote."""
    if not 0 < line <= len(lines):
        return ""
    m = re.match(r"~?[A-Za-z_]\w*", lines[line - 1][col - 1:])
    return m.group(0).lstrip("~") if m else ""


def parse(job):
    repo, path, args = job
    index = ci.Index.create()
    opts = ci.TranslationUnit.PARSE_DETAILED_PROCESSING_RECORD | ci.TranslationUnit.PARSE_SKIP_FUNCTION_BODIES * 0
    try:
        tu = index.parse(path, args=args, options=opts)
    except ci.TranslationUnitLoadError:
        return [], [], [], 1
    defs, uses, bases = [], [], []
    sources = {}

    def text(f):
        if f not in sources:
            try:
                sources[f] = open(f, errors="replace").read().split("\n")
            except OSError:
                sources[f] = []
        return sources[f]

    def site(c):
        loc = c.location
        f = loc.file.name if loc.file else None
        return (f, loc.line, loc.column) if rel(f) else None

    def target(r):
        """The referenced declaration: its USR, and the repository of the declaration, which
        says which repository's definition the program gets. C++: a function that a template
        makes for some types is the template's."""
        for _ in range(3):
            t = r is not None and ci.conf.lib.clang_getSpecializedCursorTemplate(r)
            if not t or t == r or t.kind not in FUNCTIONS:
                break
            r = t
        if r is None or not r.get_usr():
            return None
        place = site(r)
        # A declaration of the system's, as `memcpy` in <string.h>: what the program links is
        # not in the code read, even when a test of it defines its own.
        if not place:
            return None
        return (r.get_usr(), rel(place[0]).split("/")[0])

    def walk(c, depth=0):
        for ch in c.get_children():
            loc = ch.location
            f = loc.file.name if loc.file else None
            if f is not None and not rel(f):
                continue  # system headers
            k = ch.kind
            here = site(ch)
            if here and (k in FUNCTIONS or k in CLASSES or k == K.MACRO_DEFINITION or k in (K.VAR_DECL, K.FIELD_DECL)) and ch.is_definition():
                ext = ch.extent
                kind = "function" if k in FUNCTIONS else "class" if k in CLASSES else "macro" if k == K.MACRO_DEFINITION else "variable"
                if k == K.VAR_DECL and ch.semantic_parent and ch.semantic_parent.kind in FUNCTIONS:
                    pass
                elif ch.spelling:
                    defs.append((rel(here[0]), qual(ch) if k != K.MACRO_DEFINITION else ch.spelling, kind, here[1], ext.start.line, ext.end.line, f"macro:{ch.spelling}:{rel(here[0])}:{here[1]}" if k == K.MACRO_DEFINITION else ch.get_usr(), ch.spelling))
                if k in CLASSES:
                    for b in ch.get_children():
                        if b.kind == K.CXX_BASE_SPECIFIER and b.referenced is not None:
                            bases.append((ch.get_usr(), b.referenced.get_usr()))
            if here and k == K.CALL_EXPR and ch.referenced is not None and ch.referenced.kind in FUNCTIONS:
                r = ch.referenced
                name = callee(ch) if r.kind != K.CONSTRUCTOR and LANG == "cpp" else None
                at = (name and site(name)) or here
                written = ident_at(text(at[0]), at[1], at[2])
                if r.kind == K.CONSTRUCTOR and LANG == "cpp":
                    # A class made where the code says so: `Ship(1)`, `new Ship(1)`, `Ship s(1)` and
                    # `Ship s{1}`, and not a copy that the compiler makes
                    said = written == r.spelling or (c.kind == K.VAR_DECL and any(t.spelling in ("(", "{") for t in ch.get_tokens()))
                    if said:
                        uses.append((rel(at[0]), at[1], at[2], r.spelling, "new", target(r)))
                elif written == r.spelling or (r.kind == K.CONSTRUCTOR and written):
                    kind = "new" if r.kind == K.CONSTRUCTOR else "call"
                    uses.append((rel(at[0]), at[1], at[2], r.spelling, kind, target(r)))
            elif here and k == K.DECL_REF_EXPR and ch.referenced is not None and ch.referenced.kind in FUNCTIONS:
                # A function named and not called, as a pointer to it. A callee's own name is a
                # DECL_REF_EXPR inside the CALL_EXPR at the same place: that one is the call.
                pass
            elif here and k == K.MEMBER_REF_EXPR and ch.referenced is not None and ch.referenced.kind == K.FIELD_DECL:
                written = ident_at(text(here[0]), here[1], here[2])
                if written == ch.referenced.spelling:
                    uses.append((rel(here[0]), here[1], here[2], written, "field", target(ch.referenced)))
            elif here and k == K.MACRO_INSTANTIATION and ch.referenced is not None and site(ch.referenced):
                written = ident_at(text(here[0]), here[1], here[2])
                d = site(ch.referenced)
                after = text(d[0])[d[1] - 1][d[2] - 1 + len(ch.spelling):][:1] if 0 < d[1] <= len(text(d[0])) else ""
                if written == ch.spelling:
                    # `#define MAX(a, b)` is called; `#define LIMIT 10` is a constant.
                    kind = "call" if after == "(" else "ref"
                    uses.append((rel(here[0]), here[1], here[2], written, kind, (f"macro:{ch.spelling}:{rel(d[0])}:{d[1]}", rel(d[0]).split("/")[0])))
            walk(ch, depth + 1)

    walk(tu.cursor)
    errors = [f"{rel(path)}: {rel(d.location.file.name) if d.location.file else ''}:{d.location.line} {d.spelling[:90]}" for d in tu.diagnostics if d.severity >= ci.Diagnostic.Error]
    if os.environ.get("ONLY") and os.environ["ONLY"] in path:
        print("\n".join(errors[:12]), file=sys.stderr)
    return defs, uses, bases, errors


def main():
    os.makedirs(SHIM, exist_ok=True)
    # Headers that a build writes: their prebuilt copies, for the judge only, or what CMake would
    # write from a template with every option off
    for d, ds, fs in os.walk(ROOT):
        for f in fs:
            if f.endswith(".h.prebuilt"):
                open(f"{SHIM}/{f[: -len('.prebuilt')]}", "w").write(open(f"{d}/{f}").read())
            elif f.endswith(".h.in") and not os.path.exists(f"{SHIM}/{f[:-3]}"):
                t = open(f"{d}/{f}", errors="replace").read()
                # What the build finds, as leveldb finding snappy: `CMAKE_ON="HAVE_SNAPPY ..."`
                for on in os.environ.get("CMAKE_ON", "").split():
                    t = re.sub(rf"#cmakedefine01\s+{on}\b", f"#define {on} 1", t)
                t = re.sub(r"#cmakedefine01\s+(\w+)", r"#define \1 0", t)
                t = re.sub(r"#cmakedefine\s+(\w+).*", r"/* #undef \1 */", t)
                t = re.sub(r"\$\{\w+\}|@\w+@", "0", t)
                open(f"{SHIM}/{f[:-3]}", "w").write(t)
    repos, dirs = include_dirs()
    std = ["-x", "c", "-std=gnu11"] if LANG == "c" else ["-x", "c++", "-std=c++17"]
    # The settings that the projects' own builds give, as `-DLEVELDB_PLATFORM_POSIX`
    std += os.environ.get("DEFINES", "").split()
    jobs = []
    for r in repos:
        args = std + ["-ferror-limit=0", "-Wno-everything", "-D_GNU_SOURCE"] + [f"-I{d}" for d in dirs[r]] + [f"-I{SHIM}"]
        for f in sorted(files_of(r)):
            if f.endswith(SOURCES):
                jobs.append((r, f, args))
    defs, uses, bases, errors, broken = [], [], [], [], set()
    with Pool(int(os.environ.get("JOBS", "6"))) as pool:
        for d, u, b, e in pool.imap_unordered(parse, jobs, chunksize=2):
            defs += d
            bases += b
            errors += e
            # A file that clang cannot read, as code for another processor, gives no answers.
            if len(e) >= 20:
                broken.add(e[0].split(": ", 1)[0])
                continue
            uses += u
    # Every definition once
    seen, rows = set(), []
    by_usr = defaultdict(set)
    for f, q, kind, at, start, end, usr, short in defs:
        if (f, q, at) in seen:
            continue
        seen.add((f, q, at))
        rows.append((f, q, kind, at, start, end))
        by_usr[usr].add((f, q, at))
    repo = lambda f: f.split("/")[0]

    def meaning(f, said):
        if not said or said[0] not in by_usr:
            return ""
        usr, declared_in = said
        found = sorted(by_usr[usr])
        mine = [d for d in found if repo(d[0]) == repo(f)]
        # Another repository's definition, when the declaration the code uses is there
        found = mine or [d for d in found if repo(d[0]) == declared_in]
        if len(found) > 1:
            same = [d for d in found if os.path.dirname(d[0]) == os.path.dirname(f)]
            found = same if len(same) == 1 else found
        if len(found) == 1:
            return f"{found[0][0]}::{found[0][1]}"
        return "|".join(f"~{d[0]}::{d[1]}" for d in found)

    funcs = defaultdict(list)
    for f, q, kind, at, start, end in rows:
        if kind == "function":
            funcs[f].append((start, end, q))
    for f in funcs:
        funcs[f].sort(key=lambda x: (x[0], -x[1]))

    def outer(f, line):
        for start, end, q in funcs.get(f, ()):
            if start <= line <= end:
                return q
        return ""

    with open(f"{OUT}/defs.tsv", "w") as out:
        for r in sorted(rows):
            out.write("\t".join(map(str, r)) + "\n")
    with open(f"{OUT}/broken.txt", "w") as out:
        out.write("".join(f"{f}\n" for f in sorted(broken)))
    done = set()
    with open(f"{OUT}/refs.tsv", "w") as out:
        for f, line, col, name, kind, usr in sorted(uses, key=lambda u: u[:5]):
            if (f, line, col, kind) in done:
                continue
            done.add((f, line, col, kind))
            out.write("\t".join(map(str, (f, line, col, name, kind, outer(f, line), meaning(f, usr)))) + "\n")
    names = {usr: sorted(ds)[0] for usr, ds in by_usr.items()}
    with open(f"{OUT}/bases.tsv", "w") as out:
        for c, p in sorted(set(bases)):
            if c in names and p in names:
                out.write(f"{names[c][0]}::{names[c][1]}\t{names[p][0]}::{names[p][1]}\n")
    if os.environ.get("DIAG"):
        from collections import Counter
        for m, n in Counter(e.split(": ", 1)[1] for e in errors).most_common(25):
            print(n, m, file=sys.stderr)
        for m, n in Counter(e.split(": ", 1)[0].split("/")[0] for e in errors).most_common(10):
            print(n, m, file=sys.stderr)
        for m, n in Counter(e.split(": ", 1)[0] for e in errors).most_common(15):
            print(n, m, file=sys.stderr)
    print(f"{len(jobs)} files, {len(errors)} errors, {len(rows)} definitions, {len(done)} uses, {sum(1 for u in uses if u[5] and u[5][0] in by_usr)} with a definition", file=sys.stderr)


if __name__ == "__main__":
    main()
