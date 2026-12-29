#!/bin/bash
# Rebuild and run the actual classifier, offline. An optional final argument enables guard comparison.
set -euo pipefail
cd "$(dirname "$0")"
MODELS="$(cd ../../models && pwd)"
mkdir -p ../../bench
OUT="$(cd ../../bench && pwd)"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
python3 assets.py --check
python3 abi.py
if test -n "${1:-}"; then python3 assets.py --comparison "$1" --check; fi
xcrun swiftc -target arm64-apple-macosx15.0 -O -whole-module-optimization -parse-as-library \
  Civility.swift Benchmark.swift -o "$WORK/bench"
python3 probe.py "$WORK/bench" > "$WORK/ane-dispatch.json"
# Keep the browser and native measurements sequential. The first complete pass warms each backend.
for target in chrome ane webkit cpu node; do
  echo "Measuring $target"
  case "$target" in
    cpu|ane) "$WORK/bench" "$MODELS" fixtures.txt "$target" 4 > "$WORK/$target.json";;
    *) node wasm.mjs "$target" 4 > "$WORK/$target.json";;
  esac
done
if test -n "${1:-}"; then
  echo "Measuring optional safety guard"
  node safety.mjs "$1" 4 > "$WORK/safety.json"
fi
python3 report.py "$WORK" "$OUT"
