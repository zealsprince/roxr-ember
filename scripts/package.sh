#!/usr/bin/env bash
# Builds Ember in release and lays out dist/roxr-ember/, a renderer package
# for rox: plugin.json, the binary it names and the screenshots it lists.
# Copy the folder into rox's plugins folder, or pack it there.
#
# rox gives a renderer no library path, and NixOS has no Vulkan loader on
# the default one. Inside the flake's dev shell EMBER_RUNPATH names the
# loader's folder, and the binary gets it as its runpath, so it finds the
# loader wherever rox starts it. That folder is a nix store path, kept only
# as long as the dev shell is.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --bin roxr-ember

bin=roxr-ember
case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) bin=roxr-ember.exe ;;
esac

rm -rf dist/roxr-ember
mkdir -p dist/roxr-ember
cp plugin.json dist/roxr-ember/
cp -r previews dist/roxr-ember/
cp "target/release/$bin" dist/roxr-ember/

if [ -n "${EMBER_RUNPATH:-}" ]; then
    patchelf --add-rpath "$EMBER_RUNPATH" "dist/roxr-ember/$bin"
    echo "runpath: $(patchelf --print-rpath "dist/roxr-ember/$bin")"
fi

echo "package: dist/roxr-ember"
