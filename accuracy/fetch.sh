#!/bin/sh
# fetch.sh <folder> owner/repo[@commit] ...
#
# Downloads the code of each public GitHub repository into <folder>/<repo>, without its git history.
# With no commit, it takes the newest code, and finds its commit with `git ls-remote` when git is
# there. It writes what it took to <folder>/SOURCES: repository, commit, size. A repository that is
# already in <folder> is skipped.
#
# The code is only unpacked. Nothing in it is built, installed or run.
#
# To fetch one corpus of corpus.txt, as the Go one:
#   ./fetch.sh work/corpus/go $(awk '$1 == "go" { print $2 ($3 ? "@" $3 : "") }' corpus.txt)
set -e
[ $# -ge 2 ] || { echo "usage: fetch.sh <folder> owner/repo[@commit] ..." >&2; exit 2; }
dir=$1; shift
mkdir -p "$dir"
for r in "$@"; do
  repo=${r%@*}; ref=${r#*@}; [ "$ref" = "$r" ] && ref=HEAD
  n=${repo#*/}; [ -d "$dir/$n" ] && continue
  if [ "$ref" = HEAD ] && command -v git >/dev/null 2>&1; then
    ref=$(git ls-remote "https://github.com/$repo" HEAD | cut -f1); [ -n "$ref" ] || ref=HEAD
  fi
  t=$(mktemp -d)
  curl -sfL -A "codemozo-corpus" "https://codeload.github.com/$repo/tar.gz/$ref" | tar xz --no-same-owner -C "$t"
  top=$(ls "$t"); mv "$t/$top" "$dir/$n"; rmdir "$t"
  echo "$repo $ref $(du -sk "$dir/$n" | cut -f1) KB" >> "$dir/SOURCES"
done
