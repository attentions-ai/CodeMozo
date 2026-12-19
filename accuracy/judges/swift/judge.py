"""The Swift judge: Swift's own compiler type-checks each module of the corpus and writes an index of
what each name means. This script runs the compiler and turns its index into defs.tsv, refs.tsv and
bases.tsv.

    python3 -I judge.py <corpus folder> <out folder> <work folder>

Nothing that the corpus holds is built or run:

- The compiler only type-checks: `-typecheck` for the index, and `-emit-module` for the interface that
  the modules that import a module need. It writes no program, and it loads no macro of the corpus.
- `Package.swift` is Swift code that SwiftPM runs to learn the targets, so the judge does not use
  SwiftPM. It reads the manifest as text: the names that targets give their folders, and the
  defines and compiler features written in it. A feature written in a target is that target's; one
  written elsewhere is every target's.
- A module is a folder of SwiftPM's layout, `Sources/<name>` or `Tests/<name>`. Its `import` lines say
  which modules of the corpus come before it.
- `-dump-parse` only parses one file at a time. It gives where each definition starts and ends.
- A file that is a symbolic link to another file of the corpus is that file, as for the tools, which
  read no links: its definitions are those of the other file, and its uses are counted there.
- A use is a name. An operator, as `==`, is left out, as the judges of C# and Kotlin do. A call of an
  `init` is a use of its type, at the type's declaration, since an `init` is often in an extension.

The work folder must be writable: the compiled interfaces and the index go there. JOBS=n says how
many files are type-checked at once (4).
"""
import ctypes
import os
import re
import shlex
import subprocess
import sys
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor

CORPUS, OUT, WORK = (os.path.abspath(p) for p in sys.argv[1:4])
MODS, INDEX, CMODS = f"{WORK}/modules", f"{WORK}/index", f"{WORK}/cmodules"
SWIFTC = os.environ.get("SWIFTC", "swiftc")
# How many files are type-checked at once. Each call of the compiler may take a gigabyte.
JOBS = int(os.environ.get("JOBS", "4"))

# ---------- the manifest, read as text ----------

TARGET_CALL = re.compile(r"\.(?:target|testTarget|executableTarget|systemLibrary)\s*\(")
FEATURE = re.compile(r"\.enable(Experimental|Upcoming)Feature\(\s*\"((?:[^\"\\]|\\.)*)\"")
DEFINE = re.compile(r"\.define\(\s*\"(\w+)\"\s*\)")


def strip_comments(text):
    """The manifest without its comments, so that a `.define` that is turned off is not read"""
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"(?m)//.*$", "", text)


def call_end(text, at):
    """The end of the call whose `(` is at `at`"""
    depth = 0
    i = at
    while i < len(text):
        c = text[i]
        if c == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
        elif c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return len(text)


def tools_version(path):
    m = re.search(r"swift-tools-version\s*:\s*([\d.]+)", open(path, errors="replace").readline())
    return tuple(int(x) for x in m.group(1).split(".")) if m else (5, 0)


def manifest(repo, compiler):
    """The manifest that SwiftPM would read with this compiler: of `Package.swift` and the
    `Package@swift-X.swift` files, the one with the highest tools version that the compiler has"""
    found = []
    for name in os.listdir(repo):
        m = re.fullmatch(r"Package(?:@swift-([\d.]+))?\.swift", name)
        if m:
            path = f"{repo}/{name}"
            version = tools_version(path)
            if version[:2] <= compiler[:2]:
                found.append((version, m.group(1) is not None, path))
    return max(found)[2] if found else None


def features(text):
    """The compiler flags that the features and defines in this text ask for"""
    flags = []
    for kind, name in FEATURE.findall(text):
        name = name.replace('\\"', '"')
        if "\\(" in name:
            continue  # built from values the manifest computes: see `availability`
        flags += [f"-enable-{kind.lower()}-feature", name]
    for name in DEFINE.findall(text):
        flags += ["-D", name]
    return flags


def targets(text):
    """Each target the manifest writes out: (name, folder or None, directory or None, excludes, flags)"""
    out = []
    for m in TARGET_CALL.finditer(text):
        end = call_end(text, m.end() - 1)
        call = text[m.end():end]
        name = re.search(r"\bname\s*:\s*\"([^\"]+)\"", call)
        if not name:
            continue
        path = re.search(r"\bpath\s*:\s*\"([^\"]+)\"", call)
        directory = re.search(r"\bdirectory\s*:\s*\"([^\"]+)\"", call)
        exclude = re.search(r"\bexclude\s*:\s*\[([^\]]*)\]", call)
        excludes = re.findall(r"\"([^\"]+)\"", exclude.group(1)) if exclude else []
        out.append((name.group(1), path and path.group(1), directory and directory.group(1), excludes, features(call), m.start(), end))
    return out


# ---------- the modules ----------

class Module:
    def __init__(self, repo, folder, name):
        self.repo, self.folder, self.name = repo, folder, name
        self.files, self.imports, self.flags = [], set(), []
        self.kind = "swift"  # or "c": a module of C headers, which clang reads
        self.version = "6"


IMPORT = re.compile(r"(?m)^[ \t]*(?:@[\w]+(?:\([^)]*\))?[ \t]+)*(?:(?:public|package|internal|private|fileprivate)[ \t]+)?"
                    r"import[ \t]+(?:(?:struct|class|enum|protocol|func|var|let|typealias|actor)[ \t]+)?(\w+)")
AVAILABLE = re.compile(r"[@#]available\s*\(([^)]*)\)")
PLATFORMS = {"macOS", "iOS", "watchOS", "tvOS", "visionOS", "macCatalyst", "OSX", "iOSApplicationExtension",
             "macOSApplicationExtension", "macCatalystApplicationExtension", "watchOSApplicationExtension",
             "tvOSApplicationExtension", "visionOSApplicationExtension", "swift", "Linux", "Windows", "Android",
             "OpenBSD", "FreeBSD", "WASI", "DriverKit", "anyAppleOS", "unavailable", "deprecated", "introduced",
             "obsoleted", "message", "renamed", "noasync"}


def swift_files(folder, excludes):
    out = []
    for top, dirs, files in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if not os.path.relpath(f"{top}/{d}", folder) in excludes)
        for f in sorted(files):
            path = f"{top}/{f}"
            if f.endswith(".swift") and os.path.relpath(path, folder) not in excludes:
                out.append(path)
    return out


def find_modules(compiler):
    """Every module of the corpus, and the flags for the availability names that each repository uses"""
    modules, availability = [], defaultdict(set)
    for repo in sorted(os.listdir(CORPUS)):
        root = f"{CORPUS}/{repo}"
        if not os.path.isdir(root):
            continue
        path = manifest(root, compiler)
        text = strip_comments(open(path, errors="replace").read()) if path else ""
        version = "5" if not path or tools_version(path) < (6,) or re.search(r"\.v5\b", text) else "6"
        listed = targets(text)
        # What a target does not write is every target's.
        rest = text
        for *_, start, end in reversed(listed):
            rest = rest[:start] + rest[end:]
        common = features(rest)
        named = {}
        for name, folder, directory, excludes, flags, *_ in listed:
            if folder:
                named[os.path.normpath(f"{root}/{folder}")] = (name, excludes, flags)
            else:
                for top in ("Sources", "Tests"):
                    named.setdefault(f"{root}/{top}/{directory or name}", (name, excludes, flags))
        for top in ("Sources", "Tests"):
            if not os.path.isdir(f"{root}/{top}"):
                continue
            for folder in sorted(os.listdir(f"{root}/{top}")):
                full = f"{root}/{top}/{folder}"
                if not os.path.isdir(full):
                    continue
                name, excludes, flags = named.get(full, (folder, [], []))
                m = Module(repo, full, name)
                m.files = swift_files(full, excludes)
                m.flags = common + flags
                m.version = version
                if not m.files:
                    if not (os.path.exists(f"{full}/module.modulemap") or os.path.isdir(f"{full}/include")):
                        continue
                    m.kind = "c"
                for f in m.files:
                    source = open(f, errors="replace").read()
                    m.imports.update(IMPORT.findall(source))
                    for args in AVAILABLE.findall(source):
                        for part in args.split(","):
                            words = part.split()
                            if len(words) == 2 and words[0] not in PLATFORMS and re.fullmatch(r"[\d.]+", words[1]):
                                availability[repo].add(f"{words[0]} {words[1]}")
                modules.append(m)
    return modules, availability


def in_order(modules):
    """The modules, each after the modules of the corpus that it imports"""
    by_name = defaultdict(list)
    for m in modules:
        by_name[m.name].append(m)

    def needs(m):
        for name in sorted(m.imports - {m.name}):
            options = by_name.get(name, [])
            same = [o for o in options if o.repo == m.repo]
            yield from (same or options)[:1]

    done, out = set(), []

    def visit(m, path):
        if id(m) in done or id(m) in path:
            return
        path.add(id(m))
        for n in needs(m):
            visit(n, path)
        done.add(id(m))
        out.append(m)

    for m in modules:
        visit(m, set())
    return out


def clang_flags(modules):
    """The flags that let Swift import the modules of C headers"""
    os.makedirs(CMODS, exist_ok=True)
    flags = []
    for m in modules:
        if m.kind != "c":
            continue
        own = [p for p in (f"{m.folder}/module.modulemap", f"{m.folder}/include/module.modulemap") if os.path.exists(p)]
        if own:
            path = own[0]
        else:
            os.makedirs(f"{CMODS}/{m.name}", exist_ok=True)
            path = f"{CMODS}/{m.name}/module.modulemap"
            with open(path, "w") as out:
                out.write(f'module {m.name} {{\n  umbrella "{m.folder}/include"\n  export *\n}}\n')
        flags += ["-Xcc", f"-fmodule-map-file={path}"]
        if os.path.isdir(f"{m.folder}/include"):
            flags += ["-Xcc", f"-I{m.folder}/include"]
    return flags


# ---------- the compiler ----------

def compiler_version():
    text = subprocess.run([SWIFTC, "--version"], capture_output=True, text=True).stdout
    m = re.search(r"Swift version (\d+)\.(\d+)(?:\.(\d+))?", text)
    return tuple(int(x or 0) for x in m.groups()) if m else (6, 0, 0)


def errors_of(done):
    errors = [l for l in done.stderr.splitlines() if re.match(r"\S.*error: ", l)]
    if done.returncode and not errors:
        errors = done.stderr.splitlines()[-3:] or [f"exit {done.returncode}"]
    return errors


def run(command, log):
    errors = list(dict.fromkeys(errors_of(subprocess.run(command, capture_output=True, text=True))))
    for line in errors[:20]:
        log.write(f"    {line}\n")
    return not errors


def index(m, base, log):
    """Type-checks each file of a module and writes its part of the index. The driver says how it
    would call the compiler's frontend, with `-###`, which runs nothing; each call then gets an output
    path of its own to name its part by. Without one, all parts get the same name, and each takes
    the place of the one before."""
    plan = subprocess.run(base + ["-typecheck", "-disable-batch-mode", "-index-store-path", INDEX, "-###", *m.files],
                          capture_output=True, text=True)
    jobs = []
    for line in plan.stdout.splitlines():
        args = shlex.split(line)
        if "-frontend" in args and "-primary-file" in args:
            primary = args[args.index("-primary-file") + 1]
            jobs.append(args + ["-index-unit-output-path", f"/units/{m.repo}/{m.name}/{os.path.relpath(primary, m.folder)}.o"])
    if len(jobs) != len(m.files):
        log.write(f"    the driver planned {len(jobs)} jobs for {len(m.files)} files\n{plan.stderr[-500:]}\n")
    with ThreadPoolExecutor(JOBS) as pool:
        results = list(pool.map(lambda job: subprocess.run(job, capture_output=True, text=True), jobs))
    errors = list(dict.fromkeys(e for done in results for e in errors_of(done)))
    for line in errors[:20]:
        log.write(f"    {line}\n")
    return bool(jobs) and not errors


def compile_all(modules, availability, log):
    """Type-checks each module, after the modules it imports, and writes the index. A module that
    fails in Swift 6 mode is tried again in Swift 5 mode, which only warns about concurrency."""
    os.makedirs(MODS, exist_ok=True)
    os.makedirs(INDEX, exist_ok=True)
    cflags = clang_flags(modules)
    failed = []
    for m in in_order(modules):
        if m.kind != "swift":
            continue
        # On Linux an availability name means nothing, but it must be declared.
        names = []
        for name in sorted(availability[m.repo]):
            names += ["-Xfrontend", "-define-availability", "-Xfrontend", f"{name}:macOS 10.9, iOS 12.0, watchOS 5.0, tvOS 12.0"]
        library = [] if any(os.path.basename(f) == "main.swift" for f in m.files) else ["-parse-as-library"]
        log.write(f"{m.repo} {m.name}: {len(m.files)} files\n")
        for version in dict.fromkeys((m.version, "5")):
            log.write(f"  Swift {version} mode\n")
            # SwiftPM names the package of every module, which `package` declarations need.
            base = [SWIFTC, "-module-name", m.name, "-package-name", m.repo, "-I", MODS, "-swift-version", version, "-enable-testing",
                    *library, *cflags, *names, *m.flags]
            emitted = run(base + ["-emit-module", "-emit-module-path", f"{MODS}/{m.name}.swiftmodule", *m.files], log)
            if emitted and index(m, base, log):
                log.write("    ok\n")
                break
        else:
            failed.append(f"{m.repo}/{m.name}")
    return failed


# ---------- where each definition starts and ends ----------

DUMP = re.compile(r"^(\s*)\((\w+)\b.*?range=\[([^\]]*?):(\d+):(\d+) - line:(\d+):(\d+)\]")


def parsed(path):
    """The declarations that `-dump-parse` finds in one file, as [kind, first place, last place], where
    the last place is that of the declaration or of anything inside it"""
    done = subprocess.run([SWIFTC, "-dump-parse", path], capture_output=True, text=True)
    found, stack = [], []
    for line in (done.stdout or done.stderr).splitlines():
        m = DUMP.match(line)
        if not m:
            continue
        depth, kind = len(m.group(1)), m.group(2)
        start, end = (int(m.group(4)), int(m.group(5))), (int(m.group(6)), int(m.group(7)))
        while stack and stack[-1][0] >= depth:
            stack.pop()
        node = [kind, start, end]
        for _, parent in stack:
            parent[2] = max(parent[2], end)
        stack.append((depth, node))
        if kind.endswith("_decl"):
            found.append(node)
    return found


def extents(files, log):
    """For each file: the declarations it holds, with where each starts and ends. The dump of a parse
    leaves out what is inside `#if`, so a file with `#if` is parsed once more, as a copy whose `#if`,
    `#elseif`, `#else` and `#endif` lines are blank: every line keeps its number."""
    def one(f):
        found = parsed(f)
        text = open(f, errors="replace").read().split("\n")
        if any(re.match(r"\s*#(if|elseif|else|endif)\b", l) for l in text):
            copy = f"{WORK}/blank/{os.path.relpath(f, CORPUS)}"
            os.makedirs(os.path.dirname(copy), exist_ok=True)
            with open(copy, "w") as out:
                out.write("\n".join("" if re.match(r"\s*#(if|elseif|else|endif)\b", l) else l for l in text))
            seen = {(d[0], d[1]) for d in found}
            found += [d for d in parsed(copy) if (d[0], d[1]) not in seen]
        return f, found

    with ThreadPoolExecutor(JOBS) as pool:
        out = dict(pool.map(one, files))
    for f, found in out.items():
        if not found:
            log.write(f"  no declarations parsed in {f}\n")
    return out


# ---------- the index ----------

ROLE_DECL, ROLE_DEF, ROLE_REF, ROLE_READ, ROLE_WRITE, ROLE_CALL = 1, 2, 4, 8, 16, 32
ROLE_IMPLICIT = 1 << 8
REL_CHILDOF, REL_BASEOF, REL_EXTENDEDBY, REL_ACCESSOROF = 1 << 9, 1 << 10, 1 << 14, 1 << 15
# Kinds of symbols
MODULE, ENUM, STRUCT, CLASS, PROTOCOL, EXTENSION, TYPEALIAS = 1, 5, 6, 7, 8, 9, 11
FUNCTION, VARIABLE, FIELD, CASE, METHOD, CLASSMETHOD, STATICMETHOD = 12, 13, 14, 15, 16, 17, 18
PROPERTY, CLASSPROPERTY, STATICPROPERTY, CONSTRUCTOR, DESTRUCTOR, PARAMETER = 19, 20, 21, 22, 23, 25
TYPES = {ENUM, STRUCT, CLASS, PROTOCOL, TYPEALIAS}
FUNCTIONS = {FUNCTION, METHOD, CLASSMETHOD, STATICMETHOD, CONSTRUCTOR, DESTRUCTOR}
PROPERTIES = {VARIABLE, FIELD, PROPERTY, CLASSPROPERTY, STATICPROPERTY}
# Subkinds
GETTER, SETTER = 3, 4
ACCESSORS = {GETTER, SETTER, 1000, 1001, 1002, 1003, 1014, 1015, 1016, 1017, 1018}
SUBSCRIPT, ASSOCIATED, GENERIC = 1011, 1012, 1013


class Ref(ctypes.Structure):
    _fields_ = [("data", ctypes.c_void_p), ("length", ctypes.c_size_t)]


def library():
    for top in ("/usr/lib", "/usr/lib/swift/linux", "/usr/local/lib"):
        if os.path.exists(f"{top}/libIndexStore.so"):
            return ctypes.CDLL(f"{top}/libIndexStore.so")
    return ctypes.CDLL("libIndexStore.so")


class Store:
    """The index that the compiler wrote, read with the compiler's own libIndexStore"""

    def __init__(self, path):
        self.lib = lib = library()
        P, U = ctypes.c_void_p, ctypes.c_uint64

        def fn(name, result, *args):
            f = getattr(lib, name)
            f.restype, f.argtypes = result, list(args)
            return f

        self.CALLBACK = ctypes.CFUNCTYPE(ctypes.c_bool, P, P)
        self.store_create = fn("indexstore_store_create", P, ctypes.c_char_p, ctypes.POINTER(P))
        self.unit_create = fn("indexstore_unit_reader_create", P, P, ctypes.c_char_p, ctypes.POINTER(P))
        self.unit_dispose = fn("indexstore_unit_reader_dispose", None, P)
        self.unit_deps = fn("indexstore_unit_reader_dependencies_apply_f", ctypes.c_bool, P, P, self.CALLBACK)
        self.dep_kind = fn("indexstore_unit_dependency_get_kind", ctypes.c_int, P)
        self.dep_path = fn("indexstore_unit_dependency_get_filepath", Ref, P)
        self.dep_name = fn("indexstore_unit_dependency_get_name", Ref, P)
        self.record_create = fn("indexstore_record_reader_create", P, P, ctypes.c_char_p, ctypes.POINTER(P))
        self.record_dispose = fn("indexstore_record_reader_dispose", None, P)
        self.occurrences = fn("indexstore_record_reader_occurrences_apply_f", ctypes.c_bool, P, P, self.CALLBACK)
        self.occ_symbol = fn("indexstore_occurrence_get_symbol", P, P)
        self.occ_roles = fn("indexstore_occurrence_get_roles", U, P)
        self.occ_place = fn("indexstore_occurrence_get_line_col", None, P, ctypes.POINTER(ctypes.c_uint), ctypes.POINTER(ctypes.c_uint))
        self.occ_relations = fn("indexstore_occurrence_relations_apply_f", ctypes.c_bool, P, P, self.CALLBACK)
        self.rel_roles = fn("indexstore_symbol_relation_get_roles", U, P)
        self.rel_symbol = fn("indexstore_symbol_relation_get_symbol", P, P)
        self.sym_kind = fn("indexstore_symbol_get_kind", ctypes.c_int, P)
        self.sym_subkind = fn("indexstore_symbol_get_subkind", ctypes.c_int, P)
        self.sym_name = fn("indexstore_symbol_get_name", Ref, P)
        self.sym_usr = fn("indexstore_symbol_get_usr", Ref, P)
        error = P()
        self.store = self.store_create(path.encode(), ctypes.byref(error))
        if not self.store:
            raise SystemExit(f"no index at {path}")
        self.path = path

    @staticmethod
    def text(ref):
        return ctypes.string_at(ref.data, ref.length).decode("utf-8", "replace") if ref.data else ""

    def symbol(self, sym):
        return (self.text(self.sym_usr(sym)), self.text(self.sym_name(sym)), self.sym_kind(sym), self.sym_subkind(sym))

    def records(self):
        """(record name, source file) of every file of the corpus that the index holds"""
        found = {}
        units = f"{self.path}/v5/units"
        for unit in sorted(os.listdir(units)) if os.path.isdir(units) else []:
            error = ctypes.c_void_p()
            reader = self.unit_create(self.store, unit.encode(), ctypes.byref(error))
            if not reader:
                continue

            def each(_, dep):
                if self.dep_kind(dep) == 2:  # a record
                    path = self.text(self.dep_path(dep))
                    if path.startswith(CORPUS + "/"):
                        found.setdefault(self.text(self.dep_name(dep)), path)
                return True

            self.unit_deps(reader, None, self.CALLBACK(each))
            self.unit_dispose(reader)
        return sorted(found.items(), key=lambda x: x[1])

    def read(self, record):
        """Every occurrence of a record: (symbol, roles, line, column, [(roles, symbol)])"""
        error = ctypes.c_void_p()
        reader = self.record_create(self.store, record.encode(), ctypes.byref(error))
        out = []
        if not reader:
            return out

        def each(_, occ):
            line, column = ctypes.c_uint(), ctypes.c_uint()
            self.occ_place(occ, ctypes.byref(line), ctypes.byref(column))
            relations = []

            def relation(_, rel):
                relations.append((self.rel_roles(rel), self.symbol(self.rel_symbol(rel))))
                return True

            self.occ_relations(occ, None, self.CALLBACK(relation))
            out.append((self.symbol(self.occ_symbol(occ)), self.occ_roles(occ), line.value, column.value, relations))
            return True

        self.occurrences(reader, None, self.CALLBACK(each))
        self.record_dispose(reader)
        return out


# ---------- the answers ----------

def short(name, kind, subkind):
    """The name of a definition as the scorer reads it: `wind(_:)` is `wind`, `init` the constructor"""
    if kind == CONSTRUCTOR:
        return "constructor"
    if kind == DESTRUCTOR:
        return "deinit"
    if subkind == SUBSCRIPT:
        return "subscript"
    return name.split("(")[0].strip("`") or name


def word_at(lines, line, column):
    """The name written at a place: the identifier, or the operator, that starts there"""
    text = lines[line - 1] if 0 < line <= len(lines) else ""
    raw = text.encode()[column - 1:].decode("utf-8", "replace")
    m = re.match(r"`?([\w$]+)`?|([^\s\w(){}\[\],;:\"'`.]+)", raw)
    return (m.group(1) or m.group(2)) if m else ""


def answers(store, log):
    sources, symbols, defined, occurrences = {}, {}, {}, []
    parents, accessor_of, extended, computed, bases = {}, {}, {}, set(), set()
    for record, path in store.records():
        # A file that is a link to another file of the corpus is that file: what is declared there is
        # declared in the other file, and what is written there is counted once, in the other file.
        real = os.path.realpath(path)
        linked = os.path.islink(path) and real.startswith(f"{os.path.realpath(CORPUS)}/")
        file = os.path.relpath(real, os.path.realpath(CORPUS)) if linked else os.path.relpath(path, CORPUS)
        if file not in sources:
            sources[file] = open(path, errors="replace").read().splitlines()
        for (usr, name, kind, subkind), roles, line, column, relations in store.read(record):
            symbols[usr] = (name, kind, subkind)
            for rel_roles, (rusr, rname, rkind, rsub) in relations:
                symbols.setdefault(rusr, (rname, rkind, rsub))
                if rel_roles & REL_EXTENDEDBY:
                    extended[rusr] = usr
                if rel_roles & REL_BASEOF and not roles & (ROLE_DEF | ROLE_DECL):
                    bases.add((rusr, usr))
            # The `init` that the compiler writes for a struct is in no file, but it is of its type.
            if roles & (ROLE_DEF | ROLE_DECL) and roles & ROLE_IMPLICIT and kind == CONSTRUCTOR:
                for rel_roles, (rusr, *_) in relations:
                    if rel_roles & REL_CHILDOF:
                        parents.setdefault(usr, rusr)
            if roles & (ROLE_DEF | ROLE_DECL) and not roles & ROLE_IMPLICIT:
                for rel_roles, (rusr, *_) in relations:
                    if rel_roles & REL_CHILDOF:
                        parents.setdefault(usr, rusr)
                    if rel_roles & REL_ACCESSOROF:
                        accessor_of[usr] = rusr
                        if roles & ROLE_DEF and subkind in (GETTER, SETTER, 1014, 1015):
                            computed.add(rusr)
                if not (kind in FUNCTIONS and subkind in ACCESSORS) and subkind not in (ASSOCIATED, GENERIC):
                    defined.setdefault(usr, (file, line, column))
            elif not roles & ROLE_IMPLICIT and not linked:
                # An implicit use is not written in the code: an accessor, a literal, a conformance.
                occurrences.append((file, usr, roles, line, column))

    def is_local(usr):
        """A parameter, or a variable inside a function: a value, and no definition"""
        name, kind, subkind = symbols.get(usr, ("", 0, 0))
        if kind == PARAMETER:
            return True
        parent = parents.get(usr)
        return kind == VARIABLE and parent is not None and symbols.get(parent, ("", 0, 0))[1] in FUNCTIONS | PROPERTIES

    def is_computed(usr):
        """A property with code. One that a protocol asks for has none."""
        return usr in computed and symbols.get(parents.get(usr), ("", 0, 0))[1] != PROTOCOL

    names = {}

    def qualified(usr, seen=()):
        if usr in names:
            return names[usr]
        name, kind, subkind = symbols.get(usr, ("", 0, 0))
        if kind == EXTENSION:
            target = extended.get(usr)
            out = qualified(target, seen + (usr,)) if target and target not in seen else name
        else:
            own = short(name, kind, subkind)
            parent = parents.get(usr)
            out = f"{qualified(parent, seen + (usr,))}.{own}" if parent and parent not in seen else own
        names[usr] = out
        return out

    # defs.tsv
    spans = extents([f"{CORPUS}/{f}" for f in sources], log)
    defs, functions = [], defaultdict(list)
    for usr, (file, line, column) in defined.items():
        name, kind, subkind = symbols[usr]
        if kind in (MODULE, EXTENSION) or not name or is_local(usr):
            continue
        if kind in TYPES:
            what = "interface" if kind == PROTOCOL else "type" if kind == TYPEALIAS else "class"
        elif kind in FUNCTIONS or subkind == SUBSCRIPT or (kind in PROPERTIES and is_computed(usr)):
            what = "function"
        elif kind == CASE:
            what = "member"
        elif kind == VARIABLE:
            what = "variable"
        elif kind in PROPERTIES:
            what = "field"
        else:
            continue
        start, end = line, line
        inside = [d for d in spans.get(f"{CORPUS}/{file}", []) if d[1] <= (line, column) <= d[2]]
        if inside:
            d = min(inside, key=lambda d: (d[2][0] - d[1][0], d[2][1] - d[1][1]) if d[2] >= d[1] else (1 << 30, 0))
            start, end = min(d[1][0], line), max(d[2][0], line)
        # Attributes and doc comments above it belong to it.
        text = sources[file]
        while start > 1 and re.match(r"\s*(@|///|/\*\*|\*)", text[start - 2]):
            start -= 1
        defs.append((file, qualified(usr), what, line, start, end))
        if what == "function":
            functions[file].append((start, end, qualified(usr)))

    # The outermost function around each line, as the scorer finds it
    around = {}
    for file, spans_of in functions.items():
        lines = around[file] = {}
        for start, end, name in sorted(spans_of, key=lambda x: (x[0], -x[1])):
            for line in range(start, end + 1):
                lines.setdefault(line, name)

    # refs.tsv
    refs = []
    for file, usr, roles, line, column in occurrences:
        name, kind, subkind = symbols[usr]
        if kind == MODULE or (kind in FUNCTIONS and subkind in ACCESSORS) or subkind in (ASSOCIATED, GENERIC):
            continue
        if kind == CONSTRUCTOR:
            use = "new"
        elif kind in FUNCTIONS and roles & ROLE_CALL:
            use = "call"
        elif kind in TYPES or kind == EXTENSION:
            use = "type"
        else:
            use = "ref"
        if is_local(usr):
            meaning = "value"
        elif usr in defined:
            meaning = f"{defined[usr][0]}::{qualified(usr)}"
        elif kind == EXTENSION and extended.get(usr) in defined:
            meaning = f"{defined[extended[usr]][0]}::{qualified(extended[usr])}"
        else:
            meaning = "outside"
        word = word_at(sources[file], line, column)
        # An operator, as `==` or `<`, is no name: the judges of the other languages count names only.
        if word and not re.match(r"[\w$]", word):
            continue
        # `super.init(...)` makes an object of the type, as `Ship(...)` does: the scorer looks for
        # a constructor by the name of its type.
        if kind == CONSTRUCTOR and parents.get(usr) in symbols:
            word = qualified(parents[usr]).split(".")[-1] or word
        # A call of an `init` is a use of its type, named where the type is declared. The scorer takes
        # a constructor for its type, and Swift often writes an `init` in an extension, in another
        # file, or not at all, for a struct.
        owner = extended.get(parents.get(usr), parents.get(usr))
        if kind == CONSTRUCTOR and owner in defined:
            meaning = f"{defined[owner][0]}::{qualified(owner)}"
        refs.append((file, line, column, word, use, around.get(file, {}).get(line, ""), meaning))

    # bases.tsv: an extension's parents are its type's.
    pairs = set()
    for child, parent in bases:
        child = extended.get(child, child)
        if child in defined and parent in defined:
            pairs.add((f"{defined[child][0]}::{qualified(child)}", f"{defined[parent][0]}::{qualified(parent)}"))
    return defs, refs, sorted(pairs)


def main():
    os.makedirs(OUT, exist_ok=True)
    compiler = compiler_version()
    with open(f"{OUT}/log.txt", "w") as log:
        log.write(f"Swift {'.'.join(map(str, compiler))}\n")
        modules, availability = find_modules(compiler)
        failed = compile_all(modules, availability, log)
        log.write(f"modules with errors: {len(failed)} {failed}\n")
        defs, refs, bases = answers(Store(INDEX), log)
    with open(f"{OUT}/defs.tsv", "w") as out:
        for row in sorted(set(defs)):
            out.write("\t".join(map(str, row)) + "\n")
    with open(f"{OUT}/refs.tsv", "w") as out:
        for row in sorted(refs):
            out.write("\t".join(map(str, row)) + "\n")
    with open(f"{OUT}/bases.tsv", "w") as out:
        for row in bases:
            out.write("\t".join(row) + "\n")
    print(f"{len(defs)} definitions, {len(refs)} uses, {len(bases)} parents; modules with errors: {len(failed)}")


if __name__ == "__main__" and os.environ.get("ONLY") == "modules":
    found, macros = find_modules((6, 4))
    for m in in_order(found):
        print(m.repo, m.name, m.kind, len(m.files), m.version, " ".join(m.flags)[:150], sorted(m.imports)[:12])
    print({r: sorted(v) for r, v in macros.items()})
    sys.exit(0)


if __name__ == "__main__":
    main()
