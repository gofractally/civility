#!/bin/bash
# Local build on Apple Silicon. Keep the large Torch intermediates outside the app tree.
set -euo pipefail
cd "$(dirname "$0")"
ROOT="$(cd ../../models && pwd)"
PYTHON="${PYTHON:-python3}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
"$PYTHON" assets.py --check
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
for NAME in Toxic Koala; do
  LOWER=$(printf %s "$NAME" | tr '[:upper:]' '[:lower:]')
  "$PYTHON" convert.py "$ROOT" "$WORK" "$LOWER"
  xcrun coremlcompiler compile "$WORK/$NAME.mlpackage" "$WORK"
done
xcrun swiftc -target arm64-apple-macosx15.0 -O -whole-module-optimization -parse-as-library \
  -emit-library -Xlinker -install_name -Xlinker @rpath/libcivility.dylib Civility.swift -o "$WORK/libcivility.dylib"
for NAME in Toxic Koala; do
  if test -e "$ROOT/$NAME.mlmodelc"; then
    echo "Existing compilation at $ROOT/$NAME.mlmodelc. Choose a clean output tree for a rebuild." >&2
    exit 1
  fi
done
mv "$WORK/Toxic.mlmodelc" "$WORK/Koala.mlmodelc" "$WORK/libcivility.dylib" "$ROOT/"
