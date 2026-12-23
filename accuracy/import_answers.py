"""Make right answers for Python imports, without using CodeMozo.

python import_answers.py FOLDER [PREFIX] > answers.json
codemozo score FOLDER [--only PREFIX] --answers answers.json

FOLDER holds one folder for each repository. PREFIX leaves out repositories that do not start with it. This reads the code with Python's own parser and
follows every import to the file that defines the name: classes, functions, variables and whole
modules. It never runs the code. The list is complete for imports, so `codemozo score` counts every
other import link as wrong.

A name that can come from two places (an import in `try` and another in `except`) is right for both.
"""

import ast
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(sys.argv[1])
ONLY = sys.argv[2] if len(sys.argv) > 2 else ""
SKIP = {".git", "node_modules", "venv", ".venv", "site-packages", "__pycache__", ".tox", ".mypy_cache", ".nox"}

trees = {}
for path in sorted(ROOT.glob(f"{ONLY}*/**/*.py")):
    inside = path.relative_to(ROOT)
    if SKIP.intersection(inside.parts) or not path.is_file():
        continue
    try:
        trees[inside.as_posix()] = ast.parse(path.read_bytes())
    except (SyntaxError, ValueError):
        pass

folders = {str(Path(p).parents[i].as_posix()) for p in trees for i in range(len(Path(p).parents))}
shared = defaultdict(set)  # package name -> folders that offer it
for setup in [*ROOT.glob(f"{ONLY}*/**/setup.py"), *ROOT.glob(f"{ONLY}*/**/pyproject.toml"), *ROOT.glob(f"{ONLY}*/**/setup.cfg")]:
    base = setup.parent.relative_to(ROOT)
    if SKIP.intersection(base.parts):
        continue
    if setup.name == "pyproject.toml" and "[project]" not in (text := setup.read_text()) and "poetry" not in text:
        continue
    for start in (base, base / "src"):
        for p in trees:
            if Path(p).name == "__init__.py" and Path(p).parent.parent == start:
                shared[Path(p).parent.name].add(start.as_posix())


asked = defaultdict(set)  # repository -> names in its lists of packages
for listing in ("requirements*.txt", "pyproject.toml", "setup.py", "setup.cfg"):
    for path in ROOT.glob(f"{ONLY}*/**/{listing}"):
        inside = path.relative_to(ROOT)
        if not SKIP.intersection(inside.parts):
            names = re.findall(r"""(?:^\s*|["'])([A-Za-z][\w.-]*)""", path.read_text(errors="replace"), re.M)
            asked[inside.parts[0]].update(n.lower().replace("_", "-") for n in names)


def at(base, dotted):
    """The file, or the folder without __init__.py, for a dotted name under a folder."""
    path = "/".join([base, *dotted.split(".")]) if dotted else base
    for option in (f"{path}/__init__.py", f"{path}.py"):
        if option in trees:
            return option
    return path if path in folders else None


def module(source, dotted):
    """The nearest folder above the file wins. A folder that is a package is the last choice, and
    never for a package that the repository asks for. A file does not import itself."""
    top, repo = dotted.split(".")[0], source.split("/")[0]
    if top in sys.stdlib_module_names:
        return None
    above = [p.as_posix() for p in Path(source).parents][:-1]
    for is_package in (False, True):
        for base in above:
            if is_package and top.lower().replace("_", "-") in asked[repo]:
                continue
            if (f"{base}/__init__.py" in trees) == is_package and (got := at(base, dotted)) in trees and got != source:
                return got
    for base in above:
        if f"{base}/__init__.py" not in trees and (got := at(base, dotted)) and got != source:
            return got
    owners = {b for b in shared[dotted.split(".")[0]] if b.split("/")[0] != repo}
    if len(owners) == 1:
        return at(owners.pop(), dotted)
    inside = {got for f in folders if f.split("/")[0] == repo and f"{f}/__init__.py" not in trees and (got := at(f, dotted)) in trees}
    return inside.pop() if len(inside) == 1 else None


def top_level(body):
    """Statements at the top of a file, also inside if, try, for and with."""
    for node in body:
        yield node
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            for name in ("body", "orelse", "finalbody", "handlers", "cases"):
                for child in getattr(node, name, []):
                    yield from top_level([child]) if isinstance(child, ast.stmt) else top_level(child.body)


def set_names(target):
    if isinstance(target, ast.Name):
        yield target.id
    elif isinstance(target, (ast.Tuple, ast.List)):
        for part in target.elts:
            yield from set_names(part)
    elif isinstance(target, ast.Starred):
        yield from set_names(target.value)


def holds(value, name):
    """Whether a value can be what `name` means, as in `wrap(name)`. `name()` and `name.x` are not."""
    if isinstance(value, ast.Name):
        return value.id == name
    start = value.func if isinstance(value, ast.Call) else getattr(value, "value", None)
    return any(holds(c, name) for c in ast.iter_child_nodes(value) if c is not start or not isinstance(c, ast.Name))


defined, passed_on, stars = defaultdict(set), defaultdict(list), defaultdict(list)


def origin(source, node):
    if not node.level:
        return module(source, node.module)
    base = Path(source).parents[node.level - 1].as_posix()
    return at(base, node.module or "")


for path, tree in trees.items():
    for node in top_level(tree.body):
        if isinstance(node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            defined[path].add(node.name)
            if node in tree.body:
                passed_on.pop((path, node.name), None)
        elif isinstance(node, ast.Assign):
            for name in {n for t in node.targets for n in set_names(t)}:
                defined[path].add(name)
                # After `lamp = lamp()` the name no longer means what was imported.
                if node in tree.body and not holds(node.value, name):
                    passed_on.pop((path, name), None)
        elif isinstance(node, ast.AnnAssign):
            defined[path].update(set_names(node.target))
        elif isinstance(node, ast.ImportFrom):
            for a in node.names:
                if a.name == "*":
                    stars[path].append(node)
                else:
                    passed_on[path, a.asname or a.name].append((node, a.name))
        elif isinstance(node, ast.Import):
            for a in node.names:
                name = a.asname or a.name.split(".")[0]
                passed_on[path, name].append((None, a.name if a.asname else name))


def where(place, name, depth=0):
    """Every place where `name`, taken from the module `place`, is really defined."""
    if place is None or depth > 8:
        return set()
    out = set()
    if place in trees:
        if name in defined[place]:
            out.add((place, name))
        for node, original in passed_on.get((place, name), []):
            if node is None:
                got = module(place, original)
                out |= {(got, "")} if got in trees else set()
            else:
                out |= where(origin(place, node), original, depth + 1)
        if not out and (place, name) not in passed_on and not name.startswith("_"):
            for node in stars[place]:
                out |= where(origin(place, node), name, depth + 1)
        if not out and place.endswith("/__init__.py"):
            got = at(place.removesuffix("/__init__.py"), name)
            out |= {(got, "")} if got in trees else set()
    else:
        got = at(place, name)
        out |= {(got, "")} if got in trees else set()
    return out


links = set()
for path, tree in trees.items():
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for a in node.names:
                got = module(path, a.name)
                if got in trees:
                    links.add((path, a.lineno, got, ""))
        elif isinstance(node, ast.ImportFrom) and node.module != "__future__":
            for a in node.names:
                if a.name == "*":
                    got = origin(path, node)
                    if got in trees:
                        links.add((path, node.lineno, got, ""))
                else:
                    links |= {(path, a.lineno, *got) for got in where(origin(path, node), a.name)}

json.dump(
    {
        "kinds": ["import"],
        "files": sorted(trees),
        "links": [
            {"from": f, "line": line, "kind": "import", "to": to, "name": name}
            for f, line, to, name in sorted(links)
            if f != to
        ],
    },
    sys.stdout,
)
