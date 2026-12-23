"""An independent judge of column links in .sql files: sqlglot reads each file, CREATE TABLE gives
the columns of each table, and sqlglot's scopes say which table each column of a query is in.

    python3 -I columns_judge.py <corpus folder> <results folder>/cz.db [--names N]

The corpus folder holds one folder per repository. cz.db is CodeMozo's map of it, as maps.sh writes
it; the judge reads the .sql files that the map lists. It prints totals, and with --names up to N of
the uses CodeMozo misses and of its links that the judge calls wrong.

It needs sqlglot 26.17.1 (`pip install sqlglot==26.17.1`). To use a copy of sqlglot that is not
installed, give its folder in SQLGLOT_PATH.
"""
import os, re, sqlite3, sys
from collections import defaultdict
if os.environ.get("SQLGLOT_PATH"):
    sys.path.insert(0, os.environ["SQLGLOT_PATH"])
import sqlglot
from sqlglot import exp
from sqlglot.optimizer.scope import traverse_scope
from sqlglot.errors import ErrorLevel

ROOT, MAP = sys.argv[1], sys.argv[2]
SHOW = int(sys.argv[sys.argv.index("--names") + 1]) if "--names" in sys.argv else 0
db = sqlite3.connect(f"file:{MAP}?mode=ro", uri=True)
files = {path: (repo, fid) for fid, repo, path in db.execute(
    "SELECT f.id, r.name, f.path FROM file f JOIN repository r ON r.id = f.repository")}


def dialect(path):
    p = path.lower()
    for key, d in (("oracle", "oracle"), ("sql-server", "tsql"), ("sqlserver", "tsql"), ("mysql", "mysql"),
                   ("sqlite", "sqlite"), ("db2", "postgres"), ("cockroach", "postgres"), ("postgres", "postgres"),
                   ("pagila", "postgres")):
        if key in p:
            return d
    return "postgres"


parsed = {}
for rel, (repo, fid) in files.items():
    if not rel.endswith(".sql"):
        continue
    text = open(os.path.join(ROOT, repo, rel), errors="replace").read()
    try:
        parsed[(repo, rel)] = [s for s in sqlglot.parse(text, read=dialect(rel), error_level=ErrorLevel.IGNORE) if s]
    except Exception:
        parsed[(repo, rel)] = []

schema = defaultdict(lambda: defaultdict(set))  # repo -> table -> columns
for (repo, rel), stmts in parsed.items():
    for s in stmts:
        if isinstance(s, exp.Create) and s.kind == "TABLE" and isinstance(s.this, exp.Schema):
            table = s.this.this.name.lower()
            for col in s.this.expressions:
                if isinstance(col, exp.ColumnDef):
                    schema[repo][table].add(col.name.lower())

uses = set()       # (repo, rel, line, col, table)
unsure = set()     # (repo, rel, line, col): the judge can't tell
for (repo, rel), stmts in parsed.items():
    tables = schema[repo]
    for s in stmts:
        if isinstance(s, exp.Create):
            if s.kind == "TABLE" or not isinstance(s.expression, exp.Query):
                continue
            s = s.expression
        try:
            scopes = traverse_scope(s)
        except Exception:
            continue
        for scope in scopes:
            for col in scope.columns:
                line = col.this.meta.get("line") if isinstance(col.this, exp.Identifier) else None
                if line is None or isinstance(col.this, exp.Star):
                    continue
                name = col.name.lower()
                place = (repo, rel, line, name)
                chain, sc = [], scope
                while sc:
                    chain.append(sc)
                    sc = sc.parent
                if col.table:
                    src = None
                    for sc in chain:
                        if col.table in sc.sources:
                            src = sc.sources[col.table]
                            break
                    if isinstance(src, exp.Table):
                        uses.add(place + (src.name.lower(),))
                    else:
                        unsure.add(place)
                    continue
                found = None
                for sc in chain:
                    srcs = [v for v in sc.sources.values()]
                    named = [v.name.lower() for v in srcs if isinstance(v, exp.Table)]
                    has = [t for t in named if name in tables.get(t, ())]
                    other = [v for v in srcs if not isinstance(v, exp.Table)]
                    if len(has) == 1 and not other:
                        found = has[0]
                        break
                    if has or other or (named and any(t not in tables for t in named)):
                        break
                if found:
                    uses.add(place + (found,))
                else:
                    unsure.add(place)

links = set()
for path, repo, line, col, table in db.execute("""
    SELECT f.path, r.name, l.line, c.name, p.name FROM link l
    JOIN symbol c ON c.id = l.to_symbol JOIN symbol s ON s.id = l.from_symbol JOIN file f ON f.id = s.file
    JOIN repository r ON r.id = f.repository JOIN symbol p ON p.id = c.parent
    WHERE l.kind IN ('column') AND f.path LIKE '%.sql'"""):
    links.add((repo, path, line, col.lower().rsplit(".", 1)[-1], table.lower().rsplit(".", 1)[-1]))

judged = {u for u in uses if u[4] in schema[u[0]]}
found = {u for u in judged if u in links}
wrong = {l for l in links if l[:4] + (l[4],) not in uses and any(u[:4] == l[:4] for u in uses)}
unknown = {l for l in links if not any(u[:4] == l[:4] for u in uses)}
print(f"sql files {len(parsed)}, tables with columns {sum(len(t) for t in schema.values())}")
print(f"judge: {len(judged)} column uses in a known table, {len(unsure)} it cannot tell")
print(f"found {len(found)} of {len(judged)} ({100 * len(found) / max(1, len(judged)):.1f}%)")
print(f"links {len(links)}: wrong {len(wrong)} ({100 * len(wrong) / max(1, len(links)):.1f}%), judge does not know {len(unknown)}")
if SHOW:
    for u in sorted(judged - found)[:SHOW]:
        print("missed", *u)
    for l in sorted(wrong)[:SHOW]:
        print("wrong", *l, "judge:", [u[4] for u in uses if u[:4] == l[:4]])
