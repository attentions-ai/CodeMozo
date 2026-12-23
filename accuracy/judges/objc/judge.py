"""What clang says each name in an Objective-C corpus means. Reads only; builds and runs nothing.

    judge.py <corpus> <out>

Each .m file is parsed for iOS with the headers of every repository, its own first, and of Apple's
SDK, mounted at /sdk/ios. A file with many errors, as one for macOS only, is parsed again for macOS
when /sdk/mac is there. /sdk/ios-tests and /sdk/mac-tests may hold XCTest.framework for the tests.
A file that still has many errors gives no answers. Writes defs.tsv, refs.tsv and bases.tsv.

Headers are found as a build of each library as a framework finds them:
- `#import <CocoaAsyncSocket/GCDAsyncSocket.h>` is the header GCDAsyncSocket.h of the repository
  CocoaAsyncSocket, wherever it is in it, as a framework puts its headers in one folder.
- `@import CocoaAsyncSocket;` imports the framework's own header, <CocoaAsyncSocket/CocoaAsyncSocket.h>,
  and `@import Kit.Part;` imports <Kit/Part.h>.
- A header in <...> that is nowhere, as <Cocoa/Cocoa.h> for iOS, is an empty file, so clang reads on.

- A method is named by its class and its whole selector, as `Davit.lower:by:`, also in a category.
  A message means the method that the class writes with its code, wherever the class declares it.
- `ship.name` and `ship->name` are uses of the property or instance variable that the code declares.
  An instance variable that the compiler makes for a property, as `_name`, is in no code: its uses
  mean the property. One that holds a property, by `@synthesize name` or `@synthesize name = name`,
  means the property too.
- A macro is a definition: `#define LIMIT 10` is a constant, and `#define LOG(x) ...` is called.
- A message to `id<Sails>` means the method that the protocol `Sails` declares; one to a bare `id`
  is not known, as clang then picks any method with that selector.
- `[Ship alloc]` and `[Ship new]` use the class `Ship`, as `new`. What the system declares, as
  `NSLog` or `-[NSObject init]`, is `outside`.
"""
import os, sys, re
from collections import defaultdict
from multiprocessing import Pool
import clang.cindex as ci

for lib in ("/usr/lib/llvm-19/lib/libclang.so.1", "/usr/lib/aarch64-linux-gnu/libclang-19.so.1", "/usr/lib/x86_64-linux-gnu/libclang-19.so.1"):
    if os.path.exists(lib):
        ci.Config.set_library_file(lib)
        break
K = ci.CursorKind
# The class that a message goes to, which these Python bindings do not give
receiver_type = ci.conf.lib.clang_Cursor_getReceiverType
receiver_type.argtypes, receiver_type.restype, receiver_type.errcheck = [ci.Cursor], ci.Type, ci.Type.from_result
ROOT, OUT = os.path.realpath(sys.argv[1].rstrip("/")), sys.argv[2]
SKIP = {".git", "build", "out"}
TESTS = {"test", "tests", "testing", "example", "examples", "fuzz", "bench", "benchmarks"}
SHIM = "/tmp/shim"
# Each platform: its target, and its SDK
PLATFORMS = {"ios": "arm64-apple-ios15.0", "mac": "arm64-apple-macos12.0"}
CLANG = "/usr/lib/llvm-19/lib/clang/19/include"

METHODS = {K.OBJC_INSTANCE_METHOD_DECL, K.OBJC_CLASS_METHOD_DECL}
FUNCTIONS = {K.FUNCTION_DECL} | METHODS
CONTAINERS = {K.OBJC_INTERFACE_DECL, K.OBJC_CATEGORY_DECL, K.OBJC_PROTOCOL_DECL, K.OBJC_IMPLEMENTATION_DECL, K.OBJC_CATEGORY_IMPL_DECL}
STRUCTS = {K.STRUCT_DECL, K.UNION_DECL, K.ENUM_DECL}
MAKERS = {"alloc", "new", "allocWithZone:"}


def files_of(repo):
    """The files of a repository. A link to another file is not read: CodeMozo reads none."""
    out = []
    for d, ds, fs in os.walk(f"{ROOT}/{repo}"):
        ds[:] = [x for x in ds if x not in SKIP]
        out += [f"{d}/{f}" for f in fs if not os.path.islink(f"{d}/{f}")]
    return out


def include_dirs():
    """Each repository's folders of headers and the folders above them, as a compiler finds
    `#import <CocoaLumberjack/DDLog.h>`: its own first, then the others' outside tests. A folder of
    links to headers counts too, as a compiler sees it."""
    repos = sorted(r for r in os.listdir(ROOT) if os.path.isdir(f"{ROOT}/{r}"))
    dirs = {}
    for r in repos:
        found = set()
        for d, ds, fs in os.walk(f"{ROOT}/{r}"):
            ds[:] = [x for x in ds if x not in SKIP]
            if any(f.endswith(".h") for f in fs):
                found.add(d)
        for d in list(found):
            while d.count("/") > ROOT.count("/") + 1:
                d = os.path.dirname(d)
                found.add(d)
        dirs[r] = sorted(found, key=lambda d: (d.count("/"), d))
    out = {}
    for r in repos:
        others = [d for o in repos if o != r for d in dirs[o] if not set(d[len(ROOT) + 1:].split("/")[1:]) & TESTS]
        out[r] = dirs[r] + others + [ROOT]
    return repos, out


def rel(path):
    """The place of a file in the corpus, also when the code reached it through a link"""
    path = path and os.path.realpath(path)
    return path[len(ROOT) + 1:] if path and path.startswith(ROOT + "/") else None


def owner(c):
    """The class that a method, property or instance variable belongs to: a category's is the class
    it adds to, and a protocol is a class"""
    p = c.semantic_parent
    if p is None:
        return ""
    if p.kind in (K.OBJC_CATEGORY_DECL, K.OBJC_CATEGORY_IMPL_DECL):
        for ch in p.get_children():
            if ch.kind == K.OBJC_CLASS_REF:
                return ch.spelling
        return ""
    if p.kind in CONTAINERS or p.kind in STRUCTS:
        return p.spelling
    return ""


def class_of(c):
    """The class that a method or property is declared in: a category's is the class it adds to,
    and a protocol's is none"""
    p = c.semantic_parent
    if p is None:
        return None
    if p.kind in (K.OBJC_INTERFACE_DECL, K.OBJC_IMPLEMENTATION_DECL):
        return p.get_usr()
    if p.kind in (K.OBJC_CATEGORY_DECL, K.OBJC_CATEGORY_IMPL_DECL):
        for ch in p.get_children():
            if ch.kind == K.OBJC_CLASS_REF and ch.referenced is not None:
                return ch.referenced.get_usr()
    return None


def impl_class(c):
    """The class that an @implementation writes: its own, or the one its category adds to"""
    if c.kind == K.OBJC_IMPLEMENTATION_DECL:
        return c.get_usr()
    for ch in c.get_children():
        if ch.kind == K.OBJC_CLASS_REF and ch.referenced is not None:
            return ch.referenced.get_usr()
    return None


def made_by_self(c):
    """Is this `[self alloc]` or `[self new]`, which a class method writes to make its own class?"""
    while c is not None and c.kind in (K.UNEXPOSED_EXPR, K.PAREN_EXPR):
        kids = list(c.get_children())
        c = kids[0] if len(kids) == 1 else None
    if c is None or c.kind != K.OBJC_MESSAGE_EXPR or c.spelling not in MAKERS:
        return False
    kids = list(c.get_children())
    return bool(kids) and kids[0].spelling == "self" and receiver_type(c).get_canonical().spelling == "Class"


def class_of_type(t):
    """The class of `Ship *`, `Ship<Sails> *` and of the class `Ship` itself; none of `id`"""
    try:
        t = t.get_canonical()
        if t.kind == ci.TypeKind.OBJCOBJECTPOINTER:
            t = t.get_pointee()
        d = t.get_declaration()
        return d.get_usr() if d is not None and d.kind == K.OBJC_INTERFACE_DECL else None
    except ValueError:
        return None


def qual(c):
    """`Davit.lower:by:` for a method, `Davit.boat` for a property, and a function by its name"""
    if c.kind in METHODS or c.kind in (K.OBJC_PROPERTY_DECL, K.OBJC_IVAR_DECL, K.FIELD_DECL):
        return f"{owner(c)}.{c.spelling}"
    return c.spelling


def ident_at(lines, line, col):
    """The name written at this place, to tell code written here from code a macro wrote."""
    if not 0 < line <= len(lines):
        return ""
    m = re.match(r"[A-Za-z_]\w*", lines[line - 1][col - 1:])
    return m.group(0) if m else ""


def platform_args(platform):
    args = ["-target", PLATFORMS[platform], "-isysroot", f"/sdk/{platform}"]
    if os.path.isdir(f"/sdk/{platform}-tests"):
        args += ["-F", f"/sdk/{platform}-tests"]
    return args + ["-isystem", f"{SHIM}/{platform}"]


def parse(job):
    """Parse for iOS, and for macOS when the file has many errors for iOS"""
    repo, path, args, unsaved = job
    first = parse_for(path, args + platform_args("ios"), unsaved)
    if len(first[-1]) >= 20 and os.path.isdir("/sdk/mac"):
        second = parse_for(path, args + platform_args("mac"), unsaved)
        if len(second[-1]) < len(first[-1]):
            return second
    return first


def parse_for(path, args, unsaved):
    index = ci.Index.create()
    opts = ci.TranslationUnit.PARSE_DETAILED_PROCESSING_RECORD
    try:
        tu = index.parse(path, args=args, options=opts, unsaved_files=unsaved)
    except ci.TranslationUnitLoadError:
        return [], [], [], [], [f"{rel(path)}: cannot parse"] * 20
    defs, uses, bases, holds = [], [], [], []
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
        """The declaration a use names: its USR, and its repository, which says which repository's
        definition the program gets"""
        if r is None or not r.get_usr():
            return None
        place = site(r)
        # A declaration of the system's, as `NSLog` or `-[NSObject init]`
        if not place:
            return ("outside", None)
        return (r.get_usr(), rel(place[0]).split("/")[0])

    def walk(c, here_class=None):
        """here_class: the class whose @implementation the code is in"""
        for ch in c.get_children():
            loc = ch.location
            f = loc.file.name if loc.file else None
            if f is not None and not rel(f):
                continue  # system headers
            try:
                k = ch.kind
            except ValueError:
                # A kind that these Python bindings do not know: nothing, but what is inside it
                walk(ch, here_class)
                continue
            here = site(ch)
            parent = ch.semantic_parent.kind if ch.semantic_parent is not None and k in METHODS else None
            # A protocol's method is what a message to `id<Lowering>` means.
            if here and (ch.is_definition() or k in (K.OBJC_INTERFACE_DECL, K.MACRO_DEFINITION) or parent == K.OBJC_PROTOCOL_DECL) and ch.spelling and (
                k in FUNCTIONS or k in (K.OBJC_INTERFACE_DECL, K.OBJC_PROTOCOL_DECL) or k in STRUCTS or k == K.MACRO_DEFINITION
                or k in (K.VAR_DECL, K.FIELD_DECL)
            ):
                ext = ch.extent
                kind = ("function" if k in FUNCTIONS else "class" if k in STRUCTS or k in (K.OBJC_INTERFACE_DECL, K.OBJC_PROTOCOL_DECL)
                        else "macro" if k == K.MACRO_DEFINITION else "field" if k == K.FIELD_DECL else "variable")
                # A method declared in an @interface is no definition: the one in @implementation is.
                inside = k not in METHODS or parent in (K.OBJC_IMPLEMENTATION_DECL, K.OBJC_CATEGORY_IMPL_DECL, K.OBJC_PROTOCOL_DECL)
                local = k == K.VAR_DECL and ch.semantic_parent is not None and ch.semantic_parent.kind in FUNCTIONS
                if inside and not local:
                    usr = f"macro:{ch.spelling}:{rel(here[0])}:{here[1]}" if k == K.MACRO_DEFINITION else ch.get_usr()
                    defs.append((rel(here[0]), qual(ch), kind, here[1], ext.start.line, ext.end.line, usr))
            # Properties and instance variables that the code declares
            if here and k in (K.OBJC_PROPERTY_DECL, K.OBJC_IVAR_DECL) and ch.spelling:
                ext = ch.extent
                kind = "property" if k == K.OBJC_PROPERTY_DECL else "field"
                defs.append((rel(here[0]), qual(ch), kind, here[1], ext.start.line, ext.end.line, ch.get_usr()))
            # `@synthesize name = name`: the instance variable that holds the property. In
            # `@synthesize name;` it has the name of the property.
            if k == K.OBJC_SYNTHESIZE_DECL and ch.referenced is not None:
                prop = ch.referenced.get_usr()
                named = [v.referenced.get_usr() for v in ch.get_children() if v.kind == K.MEMBER_REF and v.referenced is not None]
                for ivar in named or [re.sub(r"\(py\)([^()]+)$", r"@\1", prop)]:
                    holds.append((ivar, prop))
            # Parents: the class's class, and its protocols and those of its categories
            if k in (K.OBJC_INTERFACE_DECL, K.OBJC_PROTOCOL_DECL, K.OBJC_CATEGORY_DECL):
                child = ch.get_usr() if k != K.OBJC_CATEGORY_DECL else next((x.referenced.get_usr() for x in ch.get_children() if x.kind == K.OBJC_CLASS_REF and x.referenced is not None), None)
                for b in ch.get_children():
                    if child and b.kind in (K.OBJC_SUPER_CLASS_REF, K.OBJC_PROTOCOL_REF) and b.referenced is not None:
                        bases.append((child, b.referenced.get_usr(), b.kind == K.OBJC_SUPER_CLASS_REF))
            if here and k == K.CALL_EXPR and ch.referenced is not None and ch.referenced.kind == K.FUNCTION_DECL:
                r = ch.referenced
                written = ident_at(text(here[0]), here[1], here[2])
                if written == r.spelling:
                    uses.append((rel(here[0]), here[1], here[2], r.spelling, "call", target(r)))
            elif here and k == K.OBJC_MESSAGE_EXPR and ch.referenced is not None and ch.referenced.kind in METHODS:
                r = ch.referenced
                # A message written in the code starts with `[` at its place; one a macro wrote does not.
                lines = text(here[0])
                written = lines[here[1] - 1][here[2] - 1:here[2]] if 0 < here[1] <= len(lines) else ""
                if written == "[":
                    # The method that runs is the one the receiver's class writes, or a parent of it.
                    kind = "cm" if r.kind == K.OBJC_CLASS_METHOD_DECL else "im"
                    recv = receiver_type(ch)
                    cls = class_of_type(recv)
                    said = target(r)
                    if not cls:
                        bare = recv.get_canonical().spelling  # `id` and `Class`, without a protocol
                        kids = list(ch.get_children())
                        if bare == "Class" and kids and kids[0].spelling == "self" and here_class:
                            cls = here_class  # `[self make]` in a class method
                        elif bare == "id" and kids and made_by_self(kids[0]) and here_class:
                            cls = here_class  # `[[self alloc] initWithBoat:boat]` in a class method
                        elif bare in ("id", "Class") or r.semantic_parent is None or r.semantic_parent.kind != K.OBJC_PROTOCOL_DECL:
                            # A message to a bare `id`: clang picks one of the methods with this selector.
                            said = None
                    uses.append((rel(here[0]), here[1], here[2], r.spelling, "call", ("message", cls, kind, r.spelling, said)))
                    # `[Ship alloc]` and `[Ship new]` use the class.
                    if r.spelling in MAKERS:
                        kids = list(ch.get_children())
                        if kids and kids[0].kind == K.OBJC_CLASS_REF and kids[0].referenced is not None:
                            at = site(kids[0])
                            if at and ident_at(text(at[0]), at[1], at[2]) == kids[0].spelling:
                                uses.append((rel(at[0]), at[1], at[2], kids[0].spelling, "new", target(kids[0].referenced)))
            elif here and k in (K.MEMBER_REF_EXPR, K.DECL_REF_EXPR) and ch.referenced is not None and ch.referenced.kind in (K.OBJC_PROPERTY_DECL, K.OBJC_IVAR_DECL, K.FIELD_DECL):
                written = ident_at(text(here[0]), here[1], here[2])
                if written == ch.referenced.spelling:
                    said = target(ch.referenced)
                    if said and said[0] != "outside" and ch.referenced.kind == K.OBJC_PROPERTY_DECL:
                        # `ship.name` runs the getter `name` where the class writes one.
                        said = ("property", class_of(ch.referenced), written, said)
                    elif said and said[0] != "outside" and ch.referenced.kind == K.OBJC_IVAR_DECL:
                        said = ("ivar", said)
                    uses.append((rel(here[0]), here[1], here[2], written, "ref", said))
            elif here and k == K.MACRO_INSTANTIATION and ch.referenced is not None and site(ch.referenced):
                written = ident_at(text(here[0]), here[1], here[2])
                d = site(ch.referenced)
                after = text(d[0])[d[1] - 1][d[2] - 1 + len(ch.spelling):][:1] if 0 < d[1] <= len(text(d[0])) else ""
                if written == ch.spelling:
                    # `#define MAX(a, b)` is called; `#define LIMIT 10` is a constant.
                    kind = "call" if after == "(" else "ref"
                    uses.append((rel(here[0]), here[1], here[2], written, kind, (f"macro:{ch.spelling}:{rel(d[0])}:{d[1]}", rel(d[0]).split("/")[0])))
            walk(ch, impl_class(ch) if k in (K.OBJC_IMPLEMENTATION_DECL, K.OBJC_CATEGORY_IMPL_DECL) else here_class)

    walk(tu.cursor)
    # The errors in the corpus's code: one in a header of the system says nothing of this file.
    errors = [f"{rel(path)}: {rel(d.location.file.name)}:{d.location.line} {d.spelling[:90]}" for d in tu.diagnostics
              if d.severity >= ci.Diagnostic.Error and (d.severity == ci.Diagnostic.Fatal or d.location.file and rel(d.location.file.name))]
    if os.environ.get("ONLY") and os.environ["ONLY"] in path:
        print("\n".join(errors[:30]), file=sys.stderr)
    return defs, uses, bases, holds, errors


IMPORT = re.compile(r"^([ \t]*)@import[ \t]+([A-Za-z_][\w.]*)[ \t]*;", re.M)


def module_header(name):
    """The header that `@import Kit;` and `@import Kit.Part;` import"""
    parts = name.split(".")
    return f"{parts[0]}/{parts[-1]}.h"


def modules(repos):
    """Each file that imports a module, with `@import Kit;` written as `#import <Kit/Kit.h>` on the
    same line, at its own path and at each link to it"""
    out = {}
    for r in repos:
        for f in files_of(r):
            if f.endswith((".m", ".h")):
                text = open(f, errors="replace").read()
                if IMPORT.search(text):
                    out[f] = IMPORT.sub(lambda m: f"{m.group(1)}#import <{module_header(m.group(2))}>", text)
    for d, ds, fs in os.walk(ROOT):
        for x in fs:
            p = f"{d}/{x}"
            if os.path.islink(p) and os.path.realpath(p) in out:
                out[p] = out[os.path.realpath(p)]
    return sorted(out.items())


def stand_ins(repos, dirs, rewritten):
    """For each header in <...> that no folder of headers has: the header of a repository of that
    name, as <CocoaAsyncSocket/GCDAsyncSocket.h>, or else an empty file, as <Cocoa/Cocoa.h> for iOS"""
    wanted = set()
    for r in repos:
        for f in files_of(r):
            if f.endswith((".m", ".h", ".mm")):
                text = dict(rewritten).get(f) or open(f, errors="replace").read()
                for m in re.finditer(r'^\s*#\s*(?:import|include)\s*<([^>]+)>', text, re.M):
                    wanted.add(m.group(1))
    corpus = sorted({d for ds in dirs.values() for d in ds})
    by_name = {r.lower(): r for r in repos}
    kits = forwarded = 0
    for w in sorted(wanted):
        if any(os.path.exists(f"{d}/{w}") for d in corpus):
            continue
        kit, _, name = w.partition("/")
        repo = by_name.get(kit.lower())
        if repo and name:
            have = [f for f in files_of(repo) if f.endswith("/" + name)]
            have.sort(key=lambda f: (bool(set(f[len(ROOT) + 1:].lower().split("/")) & TESTS), f"/{kit}/" not in f, len(f)))
            if have:
                os.makedirs(os.path.dirname(f"{SHIM}/kits/{w}"), exist_ok=True)
                with open(f"{SHIM}/kits/{w}", "w") as out:
                    out.write(f'#import "{have[0]}"\n')
                forwarded += 1
                continue
        for platform in PLATFORMS:
            sdk = f"/sdk/{platform}"
            places = [f"{sdk}/usr/include/{w}", f"{CLANG}/{w}", f"{sdk}/System/Library/Frameworks/{kit}.framework/Headers/{name}",
                      f"/sdk/{platform}-tests/{kit}.framework/Headers/{name}"]
            if not any(os.path.exists(p) for p in places):
                os.makedirs(os.path.dirname(f"{SHIM}/{platform}/{w}"), exist_ok=True)
                open(f"{SHIM}/{platform}/{w}", "w").close()
                kits += platform == "ios"
    print(f"{forwarded} headers found in a repository of that name, {kits} headers for iOS are empty", file=sys.stderr)


def main():
    for platform in PLATFORMS:
        os.makedirs(f"{SHIM}/{platform}", exist_ok=True)
    os.makedirs(f"{SHIM}/kits", exist_ok=True)
    repos, dirs = include_dirs()
    rewritten = modules(repos)
    stand_ins(repos, dirs, rewritten)
    std = ["-x", "objective-c", "-fobjc-arc", "-fblocks", "-ferror-limit=0", "-Wno-everything", "-iwithsysroot", "/usr/include/libxml2"]
    jobs = []
    for r in repos:
        args = std + [f"-I{d}" for d in dirs[r]] + ["-I", f"{SHIM}/kits"]
        for f in sorted(files_of(r)):
            if f.endswith(".m"):
                jobs.append((r, f, args, rewritten))
    defs, uses, bases, holds, errors, broken = [], [], [], [], [], set()
    with Pool(int(os.environ.get("JOBS", "6"))) as pool:
        for d, u, b, h, e in pool.imap_unordered(parse, jobs, chunksize=2):
            defs += d
            bases += b
            holds += h
            errors += e
            # A file that clang cannot read, as one for UIKit, gives no answers.
            if len(e) >= 20:
                broken.add(e[0].split(": ", 1)[0])
                continue
            uses += u
    # Every definition once
    seen, rows = set(), []
    by_usr = defaultdict(set)
    # The methods that each class writes, and the class of each class
    writes = {}
    for *_, usr in defs:
        m = re.match(r"(c:objc\(cs\)[^(]+)\((im|cm)\)(.+)$", usr or "")
        if m:
            writes[m.groups()] = usr
    parent = {c: p for c, p, is_class in bases if is_class}

    def runs(cls, kind, sel):
        seen = set()
        while cls and cls not in seen:
            seen.add(cls)
            if (cls, kind, sel) in writes:
                return writes[cls, kind, sel]
            cls = parent.get(cls)
        return None
    for f, q, kind, at, start, end, usr in defs:
        if (f, q, at) in seen:
            continue
        seen.add((f, q, at))
        rows.append((f, q, kind, at, start, end))
        by_usr[usr].add((f, q, at))
    repo = lambda f: f.split("/")[0]

    held = dict(holds)

    def meaning(f, said):
        if said and said[0] == "ivar":
            usr = said[1][0]
            # The property that the instance variable holds: by @synthesize, or as `_name`
            prop = held.get(usr) or re.sub(r"@_([^@]+)$", r"(py)\1", usr)
            prop = prop if prop in by_usr else None
            if usr not in by_usr:
                return meaning(f, (prop, None)) if prop else ""
            it = meaning(f, said[1])
            extra = meaning(f, (prop, None)) if prop and usr in held else ""
            return "|".join(x for x in (it, "~" + extra.lstrip("~") if extra else "") if x)
        if said and said[0] == "property":
            _, cls, name, said = said
            it, getter = meaning(f, said), runs(cls, "im", name)
            extra = meaning(f, (getter, repo(next(iter(by_usr[getter]))[0]))) if getter else ""
            return "|".join(x for x in (it, "~" + extra.lstrip("~") if extra else "") if x)
        if said and said[0] == "message":
            _, cls, kind, sel, said = said
            usr = runs(cls, kind, sel)
            if usr:
                said = (usr, repo(sorted(by_usr[usr])[0][0]))
        if said and said[0] == "outside":
            return "outside"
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
        for c, p, _ in sorted(set(bases)):
            if c in names and p in names:
                out.write(f"{names[c][0]}::{names[c][1]}\t{names[p][0]}::{names[p][1]}\n")
    if os.environ.get("DIAG"):
        from collections import Counter
        for m, n in Counter(re.sub(r"'[^']*'", "'_'", e.split(": ", 1)[1].split(" ", 1)[-1]) for e in errors).most_common(30):
            print(n, m, file=sys.stderr)
        for m, n in Counter(e.split(" ", 2)[2] for e in errors).most_common(int(os.environ["DIAG"])):
            print(n, m, file=sys.stderr)
        for m, n in Counter(e.split(": ", 1)[0].split("/")[0] for e in errors).most_common(10):
            print(n, m, file=sys.stderr)
    print(f"{len(jobs)} files, {len(broken)} unread, {len(errors)} errors, {len(rows)} definitions, {len(done)} uses, {sum(1 for u in uses if meaning(u[0], u[5]))} with a meaning", file=sys.stderr)


if __name__ == "__main__":
    main()
