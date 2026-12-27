#!/bin/sh
# maps_more.sh <corpus folder> <results folder> [all|codegraph|gitnexus]
#
# Builds the maps of the two other tools of the second run, CodeGraph and GitNexus, for one corpus
# folder, which holds one folder per repository, as fetch.sh makes it. The last argument picks one
# tool; the default is both. The maps go to the results folder, beside the ones of maps.sh:
#
#   cg-all.db    CodeGraph, all repositories read as one folder (its own database)
#   gn-all.tsv   GitNexus, all repositories read as one folder (its links, written by gn_export.py)
#   times.txt    how long each tool took
#
# Each tool runs in its own container of the image tools/more.Dockerfile, with no network, the code
# mounted read-only, and its work in memory. score.py and python_score.py read both files when they
# are there. Environment:
#
#   MORE_IMAGE   the image with the two tools (default: codemozo-accuracy-tools-more)
#   TMP_SIZE     the size of the container's /tmp, in memory (default: 6g)

[ $# -ge 2 ] || { echo "usage: maps_more.sh <corpus folder> <results folder> [all|codegraph|gitnexus]" >&2; exit 2; }
code=$(cd "$1" && pwd) || exit 1
mkdir -p "$2" && out=$(cd "$2" && pwd) || exit 1
kit=$(cd "$(dirname "$0")" && pwd) || exit 1
which=${3:-all}
image=${MORE_IMAGE:-codemozo-accuracy-tools-more}
want() { [ "$which" = all ] || [ "$which" = "$1" ]; }
inside() {
  docker run --rm --network none --tmpfs "/tmp:size=${TMP_SIZE:-6g},exec" \
    -v "$code:/code:ro" -v "$out:/out" -v "$kit:/kit:ro" \
    -e HOME=/tmp/home -e GITNEXUS_HOME=/tmp/home/.gitnexus "$image" sh -c "$copy
$1"
}
# A copy of the code in memory, without git folders and installed packages
copy='mkdir -p /tmp/home /tmp/w && for r in /code/*/; do tar c -C /code --exclude=.git --exclude=node_modules "$(basename "$r")" | tar x -C /tmp/w; done
now() { date +%s%N; }'
status=0

if want codegraph; then
  inside 's=$(now); codegraph init -y /tmp/w </dev/null >/tmp/cg.log 2>&1 || { tail -3 /tmp/cg.log; exit 1; }
    echo "codegraph, one folder: $(( ($(now) - s) / 1000000 )) ms" | tee -a /out/times.txt
    sqlite3 /tmp/w/.codegraph/codegraph.db "pragma wal_checkpoint(truncate)" >/dev/null
    cp /tmp/w/.codegraph/codegraph.db /out/cg-all.db && chmod 644 /out/cg-all.db' || { echo "codegraph failed" >&2; status=1; }
fi

if want gitnexus; then
  inside 'cd /tmp/w; s=$(now)
    gitnexus analyze /tmp/w --skip-git --index-only --name all --workers 2 --skip-fts </dev/null >/tmp/gn.log 2>&1 || { grep -v "\[2K" /tmp/gn.log | tail -4; exit 1; }
    echo "gitnexus, one folder: $(( ($(now) - s) / 1000000 )) ms" | tee -a /out/times.txt
    python3 -I /kit/gn_export.py /out/gn-all.tsv 2>/out/gn-export.log && chmod 644 /out/gn-all.tsv' || { echo "gitnexus failed" >&2; status=1; }
fi
exit $status
