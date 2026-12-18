#!/bin/sh
# run.sh, in the Rust judge's image. The code is mounted read-only at /corpus, one folder per
# repository; the crates it depends on are kept in /cargo; the answers go to /out.
#
#   run.sh fetch   with network: downloads the crates that the repositories depend on into /cargo.
#                  `cargo fetch` only downloads; it builds and runs nothing.
#   run.sh         with no network: indexes each repository with rust-analyzer, then writes
#                  defs.tsv, refs.tsv and bases.tsv to /out. The indexes are kept in /out/scip.
#
# Cargo may write a Cargo.lock, so each repository is copied to /work first: give the container a
# writable /work, as `--tmpfs /work:size=4g`.
set -e
export CARGO_HOME=/cargo
mkdir -p /work
for r in /corpus/*/; do
  n=$(basename "$r")
  [ -f "$r/Cargo.toml" ] || continue
  rm -rf "/work/$n"; cp -r "$r" "/work/$n"
done
if [ "$1" = fetch ]; then
  for r in /work/*/; do (cd "$r" && cargo fetch) || echo "fetch: $(basename "$r") failed" >&2; done
  exit 0
fi
export CARGO_NET_OFFLINE=true
mkdir -p /out/scip
for r in /work/*/; do
  n=$(basename "$r")
  rust-analyzer scip "$r" --config-path /ra.json --output "/out/scip/$n.scip" || echo "rust-analyzer: $n failed" >&2
done
python3 -I /judge/judge.py /work /out/scip /out
