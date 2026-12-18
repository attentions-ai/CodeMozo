#!/bin/sh
# prepare.sh <corpus folder>
#
# Keeps the code of Scala 2.13 on the JVM, which is what the judge reads, so that every tool reads
# the same code. It deletes the folders of other Scala versions and platforms, as Mill and sbt name
# them: src-3, src-2.12, src-js, src-native, templates-js, scala-3. It keeps src, src-2, src-2.13,
# src-2.12+, src-jvm and src-jvm-native. Run it once, after fetch.sh. It only deletes folders.
set -e
[ $# -eq 1 ] || { echo "usage: prepare.sh <corpus folder>" >&2; exit 2; }
find "$1" -depth -type d \( -name 'src-*' -o -name 'templates-*' -o -name 'scala-*' \) | while read -r d; do
  keep=yes jvm= other=
  for tag in $(basename "$d" | cut -d- -f2- | tr '-' ' '); do
    case $tag in
      jvm) jvm=1 ;;
      js|native|wasm) other=1 ;;
      2|2.13|2.11+|2.12+|2.13+) ;;
      *) keep=no ;;
    esac
  done
  [ -n "$other" ] && [ -z "$jvm" ] && keep=no
  if [ $keep = no ]; then echo "deleted ${d#$1/}"; rm -rf "$d"; fi
done
