"""The Lua judge: the Lua language server (LuaLS) says what each name means. This script finds each
definition and each use with tree-sitter, asks LuaLS where each use is defined, and writes defs.tsv,
refs.tsv and bases.tsv.

    python3 -I judge.py <corpus folder> <out folder> <work folder>

Nothing that the corpus holds runs:

- LuaLS only reads code. Its one way to run a file of the workspace is its plugin, `runtime.plugin`.
  The settings below turn it off, and LuaLS reads a copy of only the `.lua` files of the corpus, in the
  work folder, so that no settings file of a repository (`.luarc.json`) is read.
- `require("a.b")` finds the file `a/b.lua` or `a/b/init.lua` from a root, as Lua and Neovim do: the top
  of a repository, or a folder `lua` (Neovim's), `src` or `lib`. LuaLS gets these roots as absolute
  paths, with `runtime.pathStrict` on, so that `require("notify")` never finds
  `noice.nvim/lua/noice/source/notify.lua`. Neovim's own API, `vim`, is not in the corpus: its uses
  have no meaning.

LuaLS says where a name is defined. This script names those places as CodeMozo names them, so that
score.py can find them by their line and their last name:

- `function Boat.new()` and `function Boat:weigh()` are `Boat.new` and `Boat.weigh`. A function in a
  local or a global is its name; one inside another function is `outer.inner`. A function that is the
  value of a key of a table of the file is `Table.key`, and one in the table that the file returns is
  `key`.
- A table that the file makes at its top is a definition: a `class` when the file gives it functions or
  fields, a parent or a `---@class`, else a `variable`. Another value of the top of the file, as what a
  class library makes with `local Buoy = Object("Buoy")`, is a `class` when the file gives it
  functions, and a `variable` when the file returns it.
- A table of a class that gets functions, as `M.position = {}` with `M.position.save = function`, is
  a class inside it, `M.position`, as CodeMozo reads it. Its functions are `M.position.save`.
- A field is `Class.name`, at the first place that sets it: `Class.name = ...` at the top of the file,
  a key of the table, `self.name = ...` in a function of the class, a key of a table that `setmetatable`
  makes an object of the class, or a `---@field`. LuaLS gives every place that sets a field: they are all
  that one field.
- A local, a parameter or a loop variable is `value`. A place of LuaLS's own description of Lua's
  library is `outside`, but not one in its description of the built-in types, as the class `table`,
  which says only what type a receiver has.
- A call of a local that holds a function of the corpus, as `local eq = h.eq`, is a call of that
  function: LuaLS stops at the local, so the judge asks again about `h.eq`. A call of a local that
  holds what a file returns, as `local Popup = require("nui.popup")`, is a call of that: a function,
  or a class, whose call a class library makes a constructor.
- A use of a name inside its own definition, as the place that first sets a field, is no use.
- A meaning in another repository that the code does not say is right, but a tool need not find it
  (`~`): a global that a file of another repository sets, as plenary's test runner sets `it`, or any
  place in a repository that the use's repository never requires, as noice sets `vim.notify`.

A `require` is a use of what the file returns, named by that name. The parents of a class come from
`setmetatable(Class, { __index = Parent })`, `local Class = setmetatable({}, Parent)` and
`---@class Class : Parent`.

WINDOW=n says how many questions are sent to LuaLS before the answers are read (64). RAW=1 writes what
LuaLS answered for each place to raw.jsonl, to check the judge.
"""
import json
import os
import shutil
import subprocess
import sys
import threading
import time
from collections import defaultdict, namedtuple
from urllib.parse import quote, unquote

import tree_sitter_lua
from tree_sitter import Language, Parser

CORPUS, OUT, WORK = (os.path.abspath(p) for p in sys.argv[1:4])
CODE = f"{WORK}/code"
LUALS = os.environ.get("LUALS", "/opt/luals/bin/lua-language-server")
WINDOW = int(os.environ.get("WINDOW", "64"))
PARSER = Parser(Language(tree_sitter_lua.language()))
# CodeMozo leaves out larger files, as made by a tool.
LARGE = 1 << 20

SETTINGS = {
    "runtime": {
        "version": "LuaJIT",
        # The roots of the corpus, as absolute paths: see roots()
        "path": [],
        "pathStrict": True,
        # LuaLS would run this file. Off.
        "plugin": "",
        "pluginArgs": [],
    },
    "workspace": {
        "library": [],
        "checkThirdParty": False,
        "maxPreload": 100000,
        "preloadFileSize": 2000,
        "ignoreDir": [],
        "useGitIgnore": False,
        "ignoreSubmodules": False,
    },
    "addonManager": {"enable": False},
    "diagnostics": {"enable": False},
    "completion": {"enable": False},
    "hint": {"enable": False},
    "semantic": {"enable": False},
    "codeLens": {"enable": False},
    "format": {"enable": False},
    "telemetry": {"enable": False},
}


def text(node):
    return node.text.decode("utf-8", "replace")


def kids(node):
    return [c for c in node.named_children if c.type != "comment"]


def line(node):
    return node.start_point[0] + 1


def uri(path):
    return "file://" + quote(path)


def bracketed(field):
    return any(c.type == "[" for c in field.children)


# The function around a place: its name, the table it is written on, whether it is at the top of the
# file, and the locals that hold objects of that table
Ctx = namedtuple("Ctx", "func owner top objects")
TOP = Ctx(None, None, True, frozenset())


class File:
    def __init__(self, rel):
        self.rel = rel
        self.src = open(f"{CODE}/{rel}", "rb").read()
        self.rows = self.src.split(b"\n")
        self.tree = PARSER.parse(self.src)
        self.defs = []  # [name, kind, at, start, end]
        self.kind = {}  # name -> kind
        self.at = {}  # name -> line
        self.sites = defaultdict(list)  # line -> [(last name, definition)]
        self.values = set()  # (line, name) of locals, parameters and loop variables
        self.aliases = {}  # (line, name) of a local -> (row, column, name) of the name it is set to
        self.tables = {}  # name -> statement that sets it at the top of the file
        self.made = set()  # the tables of `tables` written in place
        self.same_as = {}  # a name of the top of the file set to another, as `local NuiPopup = Popup`
        self.members = defaultdict(int)
        self.functions = defaultdict(int)  # how many functions the file gives each table
        self.keyed = set()  # tables made with a function as the value of a key
        self.field_sites = defaultdict(list)  # Class.name -> lines
        self.requires = {}  # local name -> place of the module's name
        self.required_at = {}  # (line, name) of a local -> place of the name of the module it requires
        self.uses = []  # (row, column, name, kind, whether it is a name alone, as a global)
        self.imports = []  # (row, column, module)
        self.parents = []  # (class, node of the parent's name, or (row, column, name) in a comment)
        self.notes = {}  # class -> line of its ---@class
        self.returned = None

    # ---------- places ----------

    def col16(self, row, col):
        """A column in UTF-16 units, as LSP counts"""
        return len(self.rows[row][:col].decode("utf-8", "replace").encode("utf-16-le")) // 2

    def start_of(self, node):
        """The first line of a statement, with the comments right above it"""
        row = node.start_point[0]
        p = node.prev_sibling
        while p is not None and p.type == "comment" and p.end_point[0] >= row - 1 \
                and not self.rows[p.start_point[0]][:p.start_point[1]].strip():
            row = p.start_point[0]
            p = p.prev_sibling
        return row + 1

    def comments_above(self, node):
        out = []
        p = node.prev_sibling
        row = node.start_point[0]
        while p is not None and p.type == "comment" and p.end_point[0] >= row - 1:
            out.append(p)
            row = p.start_point[0]
            p = p.prev_sibling
        return out[::-1]

    def add_def(self, name, kind, at, start, end):
        if name in self.kind:
            return
        self.defs.append([name, kind, at, min(start, at), max(end, at)])
        self.kind[name], self.at[name] = kind, at
        self.sites[at].append((name.split(".")[-1], name))

    def use(self, node, kind, alone=False):
        self.uses.append((node.start_point[0], node.start_point[1], text(node), kind, alone))

    # ---------- reading ----------

    def read(self):
        root = self.tree.root_node
        statements = self.top_statements(root)
        for s in statements:
            self.find_table(s)
        for s in statements:
            self.visit(s, TOP)
        self.finish()

    def top_statements(self, block):
        out = []
        for s in kids(block):
            if s.type == "do_statement" and s.child_by_field_name("body"):
                out.extend(self.top_statements(s.child_by_field_name("body")))
            else:
                out.append(s)
        return out

    def sides(self, node):
        """The names and values of an assignment, or of a declaration"""
        inner = node
        if node.type == "variable_declaration":
            inner = kids(node)[0] if kids(node) else node
        if inner.type == "variable_list":
            return inner.children_by_field_name("name"), []
        targets, values = [], []
        for part in kids(inner):
            if part.type == "variable_list":
                targets = part.children_by_field_name("name")
            elif part.type == "expression_list":
                values = kids(part)
        return targets, values

    def is_call_of(self, node, name):
        return node is not None and node.type == "function_call" and \
            (f := node.child_by_field_name("name")) is not None and f.type == "identifier" and text(f) == name

    def args(self, call):
        a = call.child_by_field_name("arguments")
        return kids(a) if a is not None else []

    def made_table(self, value):
        """The table written in place that a value makes, alone or with a metatable"""
        if value is None:
            return None
        if value.type == "table_constructor":
            return value
        if self.is_call_of(value, "setmetatable") and len(self.args(value)) == 2 and self.args(value)[0].type == "table_constructor":
            return self.args(value)[0]
        return None

    def find_table(self, s):
        if s.type not in ("variable_declaration", "assignment_statement"):
            return
        targets, values = self.sides(s)
        if len(targets) != 1 or len(values) != 1 or targets[0].type != "identifier" or text(targets[0]) in self.tables:
            return
        value = values[0]
        if value.type == "function_definition" or self.is_call_of(value, "require"):
            return
        self.tables[text(targets[0])] = s
        if value.type == "identifier":
            self.same_as[text(targets[0])] = text(value)
        if self.made_table(value):
            self.made.add(text(targets[0]))

    def visit(self, node, ctx):
        k = node.type
        if k in ("variable_declaration", "assignment_statement"):
            return self.assignment(node, ctx)
        if k == "function_declaration":
            return self.function_declaration(node, ctx)
        if k == "function_definition":
            return self.function(node, None, ctx)
        if k == "function_call":
            return self.call(node, ctx)
        if k == "dot_index_expression":
            self.use(node.child_by_field_name("field"), "ref")
            return self.visit(node.child_by_field_name("table"), ctx._replace(top=False))
        if k == "return_statement" and ctx.top:
            values = [v for part in kids(node) if part.type == "expression_list" for v in kids(part)]
            if len(values) == 1:
                v = values[0]
                if v.type == "identifier":
                    self.returned = text(v)
                elif self.is_call_of(v, "setmetatable") and self.args(v) and self.args(v)[0].type == "identifier":
                    self.returned = text(self.args(v)[0])
                elif v.type == "table_constructor":
                    return self.table(v, None, None, ctx)
        if k == "for_generic_clause":
            for part in kids(node):
                if part.type == "variable_list":
                    for n in part.children_by_field_name("name"):
                        self.values.add((line(n), text(n)))
                else:
                    self.visit(part, ctx._replace(top=False))
            return
        if k == "for_numeric_clause":
            n = node.child_by_field_name("name")
            if n is not None:
                self.values.add((line(n), text(n)))
            for f in ("start", "end", "step"):
                if (v := node.child_by_field_name(f)) is not None:
                    self.visit(v, ctx._replace(top=False))
            return
        if k in ("identifier", "string", "number", "comment"):
            return
        inner = ctx._replace(top=False)
        for c in kids(node):
            self.visit(c, inner)

    def assignment(self, node, ctx):
        local = node.type == "variable_declaration"
        targets, values = self.sides(node)
        for i, target in enumerate(targets):
            self.bind(node, target, values[i] if i < len(values) else None, local, ctx)
        for value in values[len(targets):]:
            self.visit(value, ctx._replace(top=False))

    def bind(self, stmt, target, value, local, ctx):
        inner = ctx._replace(top=False)
        vt = value.type if value is not None else None
        if target.type == "identifier":
            name = text(target)
            if vt == "function_definition":
                full = f"{ctx.func}.{name}" if ctx.func else name
                return self.function(value, full, ctx, stmt, line(target), ctx.owner)
            self.values.add((line(target), name))
            if value is None:
                return
            if value.type in ("identifier", "dot_index_expression"):
                last = value if value.type == "identifier" else value.child_by_field_name("field")
                if last is not None:
                    self.aliases[(line(target), name)] = (last.start_point[0], last.start_point[1], text(last))
            if self.is_call_of(value, "require"):
                at = self.call(value, inner)
                if at:
                    self.requires[name] = at
                    self.required_at[(line(target), name)] = at[:2]
                return
            if self.is_call_of(value, "setmetatable") and isinstance(ctx.objects, set):
                ctx.objects.add(name)
            table = self.made_table(value)
            if ctx.top and table is None and self.tables.get(name) is stmt:
                self.read_notes(name, stmt)
            if ctx.top and table is not None and self.tables.get(name) is stmt:
                self.table(table, name, name, ctx)
                if value.type != "table_constructor":
                    meta = self.args(value)[1]
                    self.parent_of(name, meta)
                    self.visit(meta, inner)
                self.read_notes(name, stmt)
                return
            return self.visit(value, inner)
        if target.type == "dot_index_expression":
            obj, fld = target.child_by_field_name("table"), target.child_by_field_name("field")
            if obj is None or fld is None:
                return
            fname = text(fld)
            root = text(obj) if obj.type == "identifier" else None
            if vt == "function_definition":
                parts = self.dotted(target)
                owner = root if root in self.tables and len(parts or ()) == 2 else None
                if ctx.top and owner:
                    self.members[owner] += 1
                    self.functions[owner] += 1
                self.visit(obj, inner)
                return self.function(value, ".".join(parts) if parts else None, ctx, stmt, line(fld), owner)
            if ctx.top and root in self.tables:
                if fname != "__index":
                    self.field_sites[f"{root}.{fname}"].append(line(fld))
                self.members[root] += 1
                if value is not None and value.type == "table_constructor":
                    self.use(fld, "ref")
                    self.visit(obj, inner)
                    return self.table(value, f"{root}.{fname}", None, inner)
            elif ctx.owner and root is not None and (root == "self" or root in ctx.objects):
                self.field_sites[f"{ctx.owner}.{fname}"].append(line(fld))
            self.use(fld, "ref")
            self.visit(obj, inner)
            if value is not None:
                self.visit(value, inner)
            return
        self.visit(target, inner)
        if value is not None:
            self.visit(value, inner)

    def dotted(self, node):
        """`a.b.c` as its names, or None when it holds more than names"""
        if node.type == "identifier":
            return [text(node)]
        if node.type in ("dot_index_expression", "method_index_expression"):
            part = "field" if node.type == "dot_index_expression" else "method"
            head, last = node.child_by_field_name("table"), node.child_by_field_name(part)
            names = self.dotted(head) if head is not None else None
            return names + [text(last)] if names and last is not None else None
        return None

    def function_declaration(self, node, ctx):
        nm = node.child_by_field_name("name")
        if nm is None:
            return self.function(node, None, ctx)
        if nm.type == "identifier":
            full = f"{ctx.func}.{text(nm)}" if ctx.func else text(nm)
            return self.function(node, full, ctx, node, line(nm), ctx.owner)
        parts = self.dotted(nm)
        owner = parts[0] if parts and len(parts) == 2 and parts[0] in self.tables else None
        if ctx.top and owner:
            self.members[owner] += 1
            self.functions[owner] += 1
        last = nm.child_by_field_name("method" if nm.type == "method_index_expression" else "field")
        head = nm.child_by_field_name("table")
        if head is not None and head.type != "identifier":
            self.visit(head, ctx._replace(top=False))
        return self.function(node, ".".join(parts) if parts else None, ctx, node, line(last) if last else line(node), owner)

    def function(self, fn, name, ctx, stmt=None, at=None, owner=None):
        if name:
            start = self.start_of(stmt if stmt is not None else fn)
            self.add_def(name, "function", at or line(fn), start, fn.end_point[0] + 1)
            same = owner == ctx.owner
            inner = Ctx(name, owner, False, set(ctx.objects) if same else set())
        else:
            inner = Ctx(ctx.func, ctx.owner, False, ctx.objects)
        params = fn.child_by_field_name("parameters")
        if params is not None:
            for p in kids(params):
                if p.type == "identifier":
                    self.values.add((line(p), text(p)))
        body = fn.child_by_field_name("body")
        if body is not None:
            for s in kids(body):
                self.visit(s, inner)

    def call(self, node, ctx):
        fn = node.child_by_field_name("name")
        args = self.args(node)
        inner = ctx._replace(top=False)
        if fn is None:
            return None
        if fn.type == "identifier" and text(fn) == "require" and len(args) == 1 and args[0].type == "string":
            content = args[0].child_by_field_name("content")
            if content is None:
                return None
            at = (content.start_point[0], content.start_point[1], text(content))
            self.imports.append(at)
            return at
        if fn.type == "identifier" and text(fn) == "setmetatable" and len(args) == 2:
            obj, meta = args
            if ctx.top and obj.type == "identifier" and text(obj) in self.tables:
                self.parent_of(text(obj), meta)
            cls = self.object_class(meta, ctx)
            if cls and obj.type == "table_constructor":
                for f in kids(obj):
                    key = f.child_by_field_name("name")
                    if f.type == "field" and key is not None and key.type == "identifier" and not bracketed(f):
                        self.field_sites[f"{cls}.{text(key)}"].append(line(key))
        if fn.type == "identifier":
            self.use(fn, "call", True)
        elif fn.type in ("dot_index_expression", "method_index_expression"):
            last = fn.child_by_field_name("field" if fn.type == "dot_index_expression" else "method")
            if last is not None:
                self.use(last, "call")
            head = fn.child_by_field_name("table")
            if head is not None:
                self.visit(head, inner)
        else:
            self.visit(fn, inner)
        for a in args:
            self.visit(a, inner)
        return None

    def index_of(self, meta):
        """The value of `__index` in a metatable written in place"""
        for f in kids(meta):
            key = f.child_by_field_name("name")
            if f.type == "field" and key is not None and text(key) == "__index" and not bracketed(f):
                return f.child_by_field_name("value")
        return None

    def object_class(self, meta, ctx):
        """The class of this file whose objects have this metatable"""
        if meta.type == "table_constructor":
            meta = self.index_of(meta)
        if meta is None or meta.type != "identifier":
            return None
        name = text(meta)
        if name == "self":
            return ctx.owner
        return name if name in self.tables else None

    def parent_of(self, cls, meta):
        parent = self.index_of(meta) if meta.type == "table_constructor" else meta
        if parent is not None and parent.type in ("identifier", "dot_index_expression") and text(parent) != cls:
            self.parents.append((cls, parent))

    def table(self, cons, prefix, owner, ctx):
        for f in kids(cons):
            key, value = f.child_by_field_name("name"), f.child_by_field_name("value")
            if value is None:
                continue
            if f.type == "field" and key is not None and key.type == "identifier" and not bracketed(f):
                name = f"{prefix}.{text(key)}" if prefix else text(key)
                if value.type == "function_definition":
                    if prefix:
                        self.keyed.add(prefix)
                    self.function(value, name, ctx, f, line(key), owner)
                    continue
                if prefix and text(key) != "__index":
                    self.field_sites[name].append(line(key))
            elif key is not None:
                self.visit(key, ctx._replace(top=False))
            self.visit(value, ctx._replace(top=False))

    def read_notes(self, table, stmt):
        """`---@class` and `---@field` above the statement that makes a table"""
        for c in self.comments_above(stmt):
            body = text(c)
            if not body.startswith("---"):
                continue
            rest = body[3:].lstrip()
            if rest.startswith("@class"):
                self.notes[table] = line(c)
                after = rest[len("@class"):]
                if ":" in after:
                    head = body.index(":", body.index("@class"))
                    for part in body[head + 1:].split(","):
                        name = part.strip().split()[0] if part.strip() else ""
                        if name and all(ch.isalnum() or ch in "_." for ch in name):
                            col = body.index(name, head)
                            self.parents.append((table, (c.start_point[0], c.start_point[1] + len(body[:col].encode()), name)))
            elif rest.startswith("@field"):
                words = rest[len("@field"):].split()
                if words and words[0] in ("public", "private", "protected", "package"):
                    words = words[1:]
                if words:
                    self.field_sites[f"{table}.{words[0].rstrip('?')}"].append(line(c))

    def finish(self):
        for name, stmt in self.tables.items():
            targets, _ = self.sides(stmt)
            at = line(targets[0])
            if name in self.made:
                classy = self.members[name] or name in self.keyed or name in self.notes or any(c == name for c, _ in self.parents)
            elif self.functions[name]:
                classy = True
            elif name == self.returned:
                classy = False
            else:
                continue
            self.add_def(name, "class" if classy else "variable", at, self.start_of(stmt), stmt.end_point[0] + 1)
            if name in self.notes:
                self.sites[self.notes[name]].append((name, name))
        for name, lines in self.field_sites.items():
            owner = name.split(".")[0]
            if self.kind.get(owner) not in ("class", "variable"):
                continue
            first = min(lines)
            if name not in self.kind:
                classy = any(d[0].startswith(name + ".") and d[1] == "function" for d in self.defs)
                self.add_def(name, "class" if classy else "field", first, first, first)
            for ln in set(lines):
                if (name.split(".")[-1], name) not in self.sites[ln]:
                    self.sites[ln].append((name.split(".")[-1], name))

    def around(self):
        """The outermost function around each line, as score.py finds it"""
        out = {}
        for name, kind, at, start, end in sorted(self.defs, key=lambda d: (d[3], -d[4])):
            if kind == "function":
                for ln in range(start, end + 1):
                    out.setdefault(ln, name)
        return out


# ---------- LuaLS ----------

class Server:
    def __init__(self):
        cfg = f"{WORK}/luarc.json"
        with open(cfg, "w") as out:
            json.dump(SETTINGS, out)
        self.p = subprocess.Popen(
            [LUALS, f"--logpath={WORK}/log", f"--metapath={WORK}/meta", f"--configpath={cfg}"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.lock = threading.Lock()
        self.cv = threading.Condition()
        self.replies = {}
        self.next = 0
        self.progress = {}
        self.quiet = time.time()
        threading.Thread(target=self.reader, daemon=True).start()

    def send(self, msg):
        data = json.dumps(msg).encode()
        with self.lock:
            self.p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
            self.p.stdin.flush()

    def reader(self):
        f = self.p.stdout
        while True:
            length = None
            while True:
                head = f.readline()
                if not head:
                    return
                head = head.strip()
                if not head:
                    break
                k, _, v = head.decode().partition(":")
                if k.lower() == "content-length":
                    length = int(v)
            msg = json.loads(f.read(length))
            if "method" in msg and "id" in msg:
                self.answer(msg)
            elif "id" in msg:
                with self.cv:
                    self.replies[msg["id"]] = msg
                    self.cv.notify_all()
            elif msg.get("method") == "$/progress":
                kind = msg["params"].get("value", {}).get("kind")
                with self.cv:
                    if kind == "begin":
                        self.progress[msg["params"]["token"]] = True
                    elif kind == "end":
                        self.progress.pop(msg["params"]["token"], None)
                    self.quiet = time.time()
                    self.cv.notify_all()

    def answer(self, msg):
        result = None
        if msg["method"] == "workspace/configuration":
            result = [SETTINGS if item.get("section") == "Lua" else None for item in msg["params"]["items"]]
        self.send({"jsonrpc": "2.0", "id": msg["id"], "result": result})

    def request(self, method, params):
        with self.cv:
            self.next += 1
            n = self.next
        self.send({"jsonrpc": "2.0", "id": n, "method": method, "params": params})
        return n

    def wait(self, n, timeout=120):
        end = time.time() + timeout
        with self.cv:
            while n not in self.replies:
                if not self.cv.wait(max(0.01, end - time.time())) and time.time() >= end:
                    return None
            return self.replies.pop(n).get("result")

    def start(self):
        n = self.request("initialize", {
            "processId": os.getpid(),
            "rootUri": uri(CODE),
            "workspaceFolders": [{"uri": uri(CODE), "name": "corpus"}],
            "capabilities": {
                "workspace": {"configuration": True, "workspaceFolders": True},
                "textDocument": {"definition": {"linkSupport": False}},
                "window": {"workDoneProgress": True},
                "general": {"positionEncodings": ["utf-16"]},
            },
        })
        self.wait(n, 300)
        self.send({"jsonrpc": "2.0", "method": "initialized", "params": {}})
        # Wait until LuaLS has read the workspace: no progress open, and none for some seconds.
        end = time.time() + 1800
        with self.cv:
            while time.time() < end and (self.progress or time.time() - self.quiet < 5):
                self.cv.wait(1)

    def definitions(self, places):
        """Where each place (file, row, UTF-16 column) is defined, as LSP locations"""
        out = [None] * len(places)
        for i in range(0, len(places), WINDOW):
            ids = [self.request("textDocument/definition", {
                "textDocument": {"uri": uri(f"{CODE}/{f}")},
                "position": {"line": row, "character": col},
            }) for f, row, col in places[i:i + WINDOW]]
            for j, n in enumerate(ids):
                r = self.wait(n)
                out[i + j] = r if isinstance(r, list) else [r] if isinstance(r, dict) else []
            if (i // WINDOW) % 200 == 0:
                print(f"  {i + len(ids)} of {len(places)}", file=sys.stderr, flush=True)
        return out

    def stop(self):
        try:
            self.wait(self.request("shutdown", None), 10)
            self.send({"jsonrpc": "2.0", "method": "exit"})
        except OSError:
            pass
        try:
            self.p.wait(10)
        except subprocess.TimeoutExpired:
            self.p.kill()


# ---------- the whole corpus ----------

def copy_code():
    files = []
    for root, dirs, names in os.walk(CORPUS):
        dirs[:] = sorted(d for d in dirs if d != ".git")
        for n in sorted(names):
            src = os.path.join(root, n)
            if not n.endswith(".lua") or os.path.islink(src) or not os.path.isfile(src) or os.path.getsize(src) > LARGE:
                continue
            rel = os.path.relpath(src, CORPUS)
            os.makedirs(os.path.dirname(f"{CODE}/{rel}"), exist_ok=True)
            shutil.copyfile(src, f"{CODE}/{rel}")
            files.append(rel)
    return files


def roots(files):
    """Where Lua looks for a module: the top of each repository, and each folder `lua`, `src` or `lib`"""
    found = set()
    for rel in files:
        parts = rel.split("/")
        found.add(parts[0])
        for i, part in enumerate(parts[1:-1], 1):
            if part in ("lua", "src", "lib"):
                found.add("/".join(parts[: i + 1]))
    return [f"{CODE}/{r}/{end}" for r in sorted(found) for end in ("?.lua", "?/init.lua")]


def place_of(loc):
    """The file of the corpus and the line of a location, or None for a place outside it"""
    path = unquote(loc.get("uri", "")).removeprefix("file://")
    if not path.startswith(CODE + "/"):
        return None
    return path[len(CODE) + 1:], loc["range"]["start"]["line"] + 1


def main():
    shutil.rmtree(CODE, ignore_errors=True)
    names = copy_code()
    SETTINGS["runtime"]["path"] = roots(names)
    print(f"{len(names)} Lua files", file=sys.stderr)
    files = {}
    for rel in names:
        f = File(rel)
        f.read()
        files[rel] = f

    def meanings(locs, short, here=None):
        out = []
        # LuaLS gives the type of a field too, as `table` for `---@field opts table`: a place outside
        # counts only when none is in the corpus. A place in its description of the built-in types,
        # as the class `table`, says only what type the receiver has: no meaning.
        locs = [loc for loc in locs if not unquote(loc.get("uri", "")).endswith("/builtin.lua")]
        places = [place_of(loc) for loc in locs]
        inside = any(p is not None for p in places)
        for p in places:
            if p is None:
                if not inside:
                    out.append("outside")
                continue
            path, ln = p
            f = files.get(path)
            if f is None:
                continue
            found = [n for s, n in f.sites.get(ln, ()) if s == short]
            for n in found:
                # The place that defines it is no use of it.
                if here == (path, ln) and f.at.get(n) == ln:
                    continue
                out.append(f"{path}::{n}")
            if not found and (ln, short) in f.values:
                out.append("value")
        return sorted(set(out))

    def returned(locs):
        """What the file that a `require` finds returns"""
        out = []
        for loc in locs:
            p = place_of(loc)
            if p is None:
                continue
            f = files.get(p[0])
            if f is not None and f.returned in f.kind:
                out.append((f"{p[0]}::{f.returned}", f.returned))
        return out

    server = Server()
    try:
        server.start()
        places, what = [], []
        for rel, f in files.items():
            for row, col, name, kind, alone in f.uses:
                places.append((rel, row, f.col16(row, col)))
                what.append(("use", rel, row, col, name, kind, alone))
            for row, col, module in f.imports:
                places.append((rel, row, f.col16(row, col)))
                what.append(("import", rel, row, col, module, "import"))
            for cls, parent in f.parents:
                if isinstance(parent, tuple):
                    row, col, name = parent
                elif text(parent) in f.requires:
                    row, col, name = f.requires[text(parent)]
                    name = None
                elif parent.type == "dot_index_expression":
                    last = parent.child_by_field_name("field")
                    row, col, name = last.start_point[0], last.start_point[1], text(last)
                elif text(parent) in f.tables:
                    what.append(("base", rel, cls, f"{rel}::{text(parent)}", None, None))
                    places.append(None)
                    continue
                else:
                    row, col, name = parent.start_point[0], parent.start_point[1], text(parent)
                places.append((rel, row, f.col16(row, col)))
                what.append(("base", rel, cls, None, name, None))
        asked = [i for i, p in enumerate(places) if p is not None]
        print(f"asking LuaLS about {len(asked)} places", file=sys.stderr, flush=True)
        answers = server.definitions([places[i] for i in asked])
        got = dict(zip(asked, answers))
        # A call of a local that holds a function: ask again about what the local is set to.
        again = {}
        for i, w in enumerate(what):
            if w[0] != "use" or w[5] != "call":
                continue
            for loc in got.get(i) or []:
                p = place_of(loc)
                if p and (alias := files[p[0]].aliases.get((p[1], w[4]))):
                    again[i] = (p[0], alias)
                    break
        keys = list(again)
        print(f"asking again about {len(keys)} locals", file=sys.stderr, flush=True)
        second = server.definitions([(f, row, files[f].col16(row, col)) for f, (row, col, _) in (again[k] for k in keys)])
        followed = {k: (again[k][1][2], a) for k, a in zip(keys, second)}
    finally:
        server.stop()

    os.makedirs(OUT, exist_ok=True)
    around = {rel: f.around() for rel, f in files.items()}
    if os.environ.get("RAW"):
        with open(f"{OUT}/raw.jsonl", "w") as out:
            for i, w in enumerate(what):
                out.write(json.dumps([w[:5] if w[0] != "base" else w[:3], got.get(i)]) + "\n")
    known = sum(1 for a in got.values() if a)
    print(f"LuaLS answered {known} of {len(got)} places", file=sys.stderr)
    with open(f"{OUT}/defs.tsv", "w") as out:
        for rel, f in files.items():
            for name, kind, at, start, end in f.defs:
                out.write(f"{rel}\t{name}\t{kind}\t{at}\t{start}\t{end}\n")
    # The repositories whose files each repository requires, and what each `require` gives
    reach = defaultdict(set)
    gives = {}
    for i, w in enumerate(what):
        if w[0] == "import":
            found = returned(got.get(i) or [])
            gives[(w[1], w[2], w[3])] = [m for m, _ in found]
            for m, _ in found:
                reach[w[1].split("/")[0]].add(m.split("/")[0])

    def through_require(locs, name):
        """What a file returns, when the place is a local that requires it"""
        for loc in locs:
            p = place_of(loc)
            if p and (at := files[p[0]].required_at.get((p[1], name))):
                out = []
                for m in gives.get((p[0], *at), []):
                    path, _, n = m.partition("::")
                    f = files[path]
                    for _ in range(4):  # `local NuiPopup = Popup`: the class it names
                        if f.kind.get(n) == "variable" and f.same_as.get(n) in f.kind:
                            n = f.same_as[n]
                    if f.kind.get(n) in ("class", "function"):
                        out.append(f"{path}::{n}")
                return out
        return []

    def optional(m, rel, alone):
        """A meaning that the code of the use does not say: a global that a file of another repository
        sets, as plenary's test runner sets `it`, or a place in a repository that this one never
        requires, as noice sets `vim.notify` when it runs"""
        if "::" not in m:
            return m
        mine, theirs = rel.split("/")[0], m.split("/")[0]
        if mine != theirs and (alone or theirs not in reach[mine]):
            return "~" + m
        return m

    bases = set()
    with open(f"{OUT}/refs.tsv", "w") as out:
        for i, w in enumerate(what):
            locs = got.get(i) or []
            if w[0] == "use":
                _, rel, row, col, name, kind, alone = w
                said = meanings(locs, name, (rel, row + 1))
                if said == ["value"] and i in followed:
                    short, locs2 = followed[i]
                    functions = [m for m in meanings(locs2, short) if "::" in m and files[m.split("::")[0]].kind.get(m.split("::")[1]) == "function"]
                    said = functions or said
                if said == ["value"] and kind == "call":
                    said = through_require(locs, name) or said
                said = [optional(m, rel, alone) for m in said]
                outer = around[rel].get(row + 1, "")
                out.write(f"{rel}\t{row + 1}\t{col + 1}\t{name}\t{kind}\t{outer}\t{'|'.join(said)}\n")
            elif w[0] == "import":
                _, rel, row, col, module, _ = w
                found = returned(locs)
                name = found[0][1] if found else module.split(".")[-1]
                said = sorted({m for m, n in found if n == name})
                out.write(f"{rel}\t{row + 1}\t{col + 1}\t{name}\timport\t\t{'|'.join(said)}\n")
            else:
                _, rel, cls, parent, name, _ = w
                if parent:
                    if files[rel].kind.get(parent.partition("::")[2]) == "class":
                        bases.add((f"{rel}::{cls}", parent))
                    continue
                said = [m for m, _ in returned(locs)] if name is None else meanings(locs, name.split(".")[-1])
                for m in said:
                    path, _, name = m.partition("::")
                    # A metatable that is no class, as `{ __mode = "k" }`, is no parent.
                    if name and m != f"{rel}::{cls}" and files[path].kind.get(name) == "class":
                        bases.add((f"{rel}::{cls}", m))
    with open(f"{OUT}/bases.tsv", "w") as out:
        for child, parent in sorted(bases):
            out.write(f"{child}\t{parent}\n")
    print(f"{sum(len(f.defs) for f in files.values())} definitions, {len(what)} uses, {len(bases)} parents", file=sys.stderr)


if __name__ == "__main__":
    main()
