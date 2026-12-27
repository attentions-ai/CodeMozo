"""gn_export.py <out.tsv>   Writes GitNexus's links of the repository named `all` as lines of
type, from file, from name, from line, to file, to name, to line. Runs inside the container."""
import json, subprocess, sys

Q = ('MATCH (a)-[r]->(b) WHERE r.type = "%s" RETURN a.filePath AS af, a.name AS an, a.startLine AS al, '
     'b.filePath AS bf, b.name AS bn, b.startLine AS bl')
with open(sys.argv[1], "w") as out:
    for kind in ("CALLS", "IMPORTS", "ACCESSES", "EXTENDS", "IMPLEMENTS", "METHOD_OVERRIDES", "METHOD_IMPLEMENTS"):
        # To a file: the tool ends before a long answer has gone through a pipe.
        with open("/tmp/gn-answer.json", "w") as f:
            p = subprocess.run(["gitnexus", "cypher", "-r", "all", "-l", "100000000", Q % kind], stdout=f, stderr=subprocess.PIPE, text=True)
        p.stdout = open("/tmp/gn-answer.json").read()
        text = p.stdout[p.stdout.find('{\n  "markdown"'):]
        try:
            rows = json.loads(text)["markdown"].split("\n")[2:]
        except Exception as e:
            print(f"gitnexus: {kind} gave no table ({e}): {p.stdout[-300:]} {p.stderr[-300:]}", file=sys.stderr)
            continue
        n = 0
        for row in rows:
            cells = [c.strip() for c in row.strip().strip("|").split(" | ")]
            if len(cells) == 6:
                out.write("\t".join([kind, *cells]) + "\n"); n += 1
        print(f"gitnexus {kind}: {n} of {len(rows)} rows", file=sys.stderr)
