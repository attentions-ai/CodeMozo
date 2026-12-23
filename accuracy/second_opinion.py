"""Compare CodeMozo's calls with Jedi, a separate tool that also works out Python types.

pip install jedi
codemozo links --kind call > links.json
python second_opinion.py FOLDER links.json [--only PREFIX] [--sample 4000] [--show 20]

It picks calls at random and asks Jedi where each one goes. Jedi is not always right, and it stays
silent more often than CodeMozo. So this is no score: it finds the places worth checking by hand.

agree      both name the same function or class
only jedi  CodeMozo has no link there
differ     they name different ones
only here  Jedi does not know
"""

import argparse
import ast
import json
import random
import sys
from collections import Counter, defaultdict
from multiprocessing import Pool
from pathlib import Path

import jedi

arg = argparse.ArgumentParser()
arg.add_argument("folder", type=Path)
arg.add_argument("links", type=Path)
arg.add_argument("--only", default="")
arg.add_argument("--sample", type=int, default=4000)
arg.add_argument("--show", type=int, default=20)
arg = arg.parse_args()
jedi.settings.fast_parser = True


def names(tree, prefix=""):
    """Line of each function and class, to its name inside the file"""
    for node in ast.iter_child_nodes(tree):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            yield node.lineno, prefix + node.name
            yield from names(node, f"{prefix}{node.name}.")
        else:
            yield from names(node, prefix)


trees, defined, sites = {}, {}, []
for path in sorted(arg.folder.glob(f"{arg.only}*/**/*.py")):
    inside = path.relative_to(arg.folder).as_posix()
    if "/.git/" in inside:
        continue
    try:
        trees[inside] = ast.parse(path.read_bytes())
    except (SyntaxError, ValueError):
        continue
    defined[inside] = dict(names(trees[inside]))
    for node in ast.walk(trees[inside]):
        if isinstance(node, ast.Call):
            f = node.func
            if isinstance(f, ast.Name):
                sites.append((inside, f.lineno, f.col_offset, f.id, False))
            elif isinstance(f, ast.Attribute):
                sites.append((inside, f.end_lineno, f.end_col_offset - len(f.attr), f.attr, True))

ours = defaultdict(set)
for link in json.loads(arg.links.read_text()):
    ours[link["from"], link["line"]].add((link["to"], link["name"]))
shared = sorted({str(p.parent.parent) for p in arg.folder.glob(f"{arg.only}*/*/__init__.py")
                 if (p.parent.parent / "setup.py").exists()})
known = {name.rsplit(".")[-1] for d in defined.values() for name in d.values()}
# A name that no repository defines cannot be a link.
sites = [s for s in sites if s[3] in known]


def ask(batch):
    file, spots = batch
    repo = arg.folder / file.split("/")[0]
    # Start from the nearest folder above the file that holds the top package.
    top = [p for p in (arg.folder / file).parents if p.is_relative_to(repo) and not (p / "__init__.py").exists()]
    project = jedi.Project(repo, added_sys_path=[*map(str, top), *shared], smart_sys_path=False)
    script = jedi.Script(path=arg.folder / file, project=project)
    out = []
    for spot in spots:
        _, line, column, name, _ = spot
        try:
            got = script.goto(line, column, follow_imports=True, follow_builtin_imports=False)
        except Exception:  # Jedi stops with many different errors
            got = []
        theirs = set()
        for d in got:
            if d.module_path and Path(d.module_path).is_relative_to(arg.folder) and d.type in ("function", "class"):
                to = Path(d.module_path).relative_to(arg.folder).as_posix()
                if found := defined.get(to, {}).get(d.line):
                    theirs.add((to, found))
        mine = {t for t in ours[file, line] if t[1].rsplit(".")[-1] == name}
        if not mine and not theirs:
            # `alias(...)`: the name differs, so compare whatever the line has.
            kind = "neither"
        elif mine & theirs:
            kind = "agree"
        elif not theirs:
            kind = "only here"
        else:
            kind = "differ" if mine else "only jedi"
            if not mine and ours[file, line] & theirs:
                kind = "agree"
        out.append((kind, spot, sorted(mine), sorted(theirs)))
    return out


if __name__ == "__main__":
    picked = random.Random(7).sample(sites, min(arg.sample, len(sites)))
    by_file = defaultdict(list)
    for spot in picked:
        by_file[spot[0]].append(spot)
    with Pool() as pool:
        results = [r for part in pool.imap_unordered(ask, sorted(by_file.items())) for r in part]
    for title, method in (("plain calls", False), ("method calls", True)):
        print(title, dict(Counter(k for k, s, *_ in results if s[4] == method)))
    for kind in ("differ", "only jedi", "only here"):
        group = sorted(r for r in results if r[0] == kind)
        for _, (file, line, _, name, _), mine, theirs in random.Random(3).sample(group, min(arg.show, len(group))):
            print(f"{kind}  {file}:{line} {name}  here={mine}  jedi={theirs}", file=sys.stdout)
