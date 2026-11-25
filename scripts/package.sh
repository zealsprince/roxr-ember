#!/usr/bin/env bash
# Builds Ember in release and lays out dist/ember/, a renderer package for
# rox: plugin.json and the binary it names. Copy the folder into rox's
# plugins folder, or pack it there.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release

bin=ember
case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) bin=ember.exe ;;
esac

rm -rf dist/ember
mkdir -p dist/ember
cp plugin.json dist/ember/
cp "target/release/$bin" dist/ember/

echo "package: dist/ember"
