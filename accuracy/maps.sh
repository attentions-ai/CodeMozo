#!/bin/sh
# maps.sh <corpus folder> <results folder> [all|codemozo|graphify|cbm]
#
# Builds the maps of CodeMozo, Graphify and codebase-memory-mcp (CBM) for one corpus folder, which
# holds one folder per repository, as fetch.sh makes it. The last argument picks one tool; the
# default is all three. The maps go to the results folder:
#
#   cz.json          CodeMozo's links (`codemozo links`)
#   cz.db            CodeMozo's map, for columns_judge.py and rules_score.py
#   g1.json          Graphify, all repositories read as one folder
#   g2.json          Graphify, each repository read alone, then the maps merged
#   cbm-all.db       CBM, all repositories read as one folder
#   cbm-apart/*.db   CBM, each repository read alone, then its cross-repository step
#   times.txt        how long each step took
#
# All three run in one container of the tools image (tools/Dockerfile), with no network, the code
# mounted read-only, and their work in memory. Graphify runs with GRAPHIFY_BACKEND=none, so it never
# asks a language model. Environment:
#
#   TOOLS_IMAGE   the image with the three tools (default: codemozo-accuracy-tools)
#   CODEMOZO       a CodeMozo program built for Linux, used in place of the one in the image (optional)
#   TMP_SIZE      the size of the container's /tmp, in memory (default: 8g)
#
# Inside the container this script runs again, as `maps.sh --inside <tool>`.

if [ "$1" != --inside ]; then
  [ $# -ge 2 ] || { echo "usage: maps.sh <corpus folder> <results folder> [all|codemozo|graphify|cbm]" >&2; exit 2; }
  code=$(cd "$1" && pwd) || exit 1
  mkdir -p "$2" && out=$(cd "$2" && pwd) || exit 1
  kit=$(cd "$(dirname "$0")" && pwd) || exit 1
  which=${3:-all}
  set -- docker run --rm --network none --tmpfs "/tmp:size=${TMP_SIZE:-8g},exec" \
    -v "$code:/code:ro" -v "$out:/out" -v "$kit:/kit:ro" \
    -e HOME=/tmp/home -e GRAPHIFY_BACKEND=none -w /tmp --user "$(id -u):$(id -g)"
  if [ -n "$CODEMOZO" ]; then
    bin=$(cd "$(dirname "$CODEMOZO")" && pwd)/$(basename "$CODEMOZO") || exit 1
    set -- "$@" -v "$bin:/opt/codemozo/codemozo:ro" -e PATH=/opt/codemozo:/usr/local/bin:/usr/bin:/bin
  fi
  exec "$@" --entrypoint sh "${TOOLS_IMAGE:-codemozo-accuracy-tools}" /kit/maps.sh --inside "$which"
fi

# ---------- inside the container ----------
which=$2
export CBM_LOG_LEVEL=error
now() { date +%s%N; }
took() { echo "$1: $(( ($(now) - $2) / 1000000 )) ms" | tee -a /out/times.txt; }
want() { [ "$which" = all ] || [ "$which" = "$1" ]; }

# A copy of the code in memory, without git folders and installed packages
src=/tmp/work/repos; mkdir -p "$src" /tmp/home /tmp/gs
for r in /code/*/; do tar c -C /code --exclude=.git --exclude=node_modules "$(basename "$r")" | tar x -C "$src"; done

if want codemozo; then
  # `--answers /none`: no file of answers given by hand
  t=$(now); codemozo index "$src" --map /tmp/cz.db --answers /none 2>&1 | head -1; took codemozo "$t"
  codemozo links --map /tmp/cz.db > /out/cz.json
  cp /tmp/cz.db /out/cz.db
fi

if want graphify; then
  t=$(now); graphify extract "$src" --code-only --out /tmp/g1 2>&1 | grep wrote | head -1; took "graphify, one folder" "$t"
  cp /tmp/g1/graphify-out/graph.json /out/g1.json
  t=$(now)
  for r in "$src"/*/; do
    n=$(basename "$r")
    graphify extract "$src/$n" --code-only --out "/tmp/gs/$n" >/tmp/gs.log 2>&1 || echo "graphify: $n gave no map"
  done
  graphify merge-graphs /tmp/gs/*/graphify-out/graph.json --out /out/g2.json 2>&1 | grep Merged | cut -c1-200
  took "graphify, separate then merged" "$t"
fi

if want cbm; then
  codebase-memory-mcp daemon start >/dev/null 2>&1
  C=/tmp/home/.cache/codebase-memory-mcp
  t=$(now); codebase-memory-mcp cli --quiet index_repository --repo-path "$src" --name all > /tmp/all.log 2>&1
  grep -o '"nodes":[0-9]*,"edges":[0-9]*' /tmp/all.log | head -1; took "cbm, one folder" "$t"
  cp "$C/all.db" /out/cbm-all.db
  t=$(now)
  for r in "$src"/*/; do
    n=$(basename "$r")
    codebase-memory-mcp cli --quiet index_repository --repo-path "$src/$n" --name "$n" >/dev/null 2>&1 || echo "cbm: $n failed"
  done
  took "cbm, separate" "$t"
  t=$(now)
  for r in "$src"/*/; do
    n=$(basename "$r")
    codebase-memory-mcp cli --quiet index_repository --repo-path "$src/$n" --name "$n" \
      --mode cross-repo-intelligence --target-projects '["*"]' >/dev/null 2>&1
  done
  took "cbm, cross-repo step" "$t"
  mkdir -p /out/cbm-apart
  for r in "$src"/*/; do n=$(basename "$r"); cp "$C/$n.db" /out/cbm-apart/ 2>/dev/null; done
fi
