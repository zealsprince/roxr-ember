#!/usr/bin/env bash
# Builds Ember in release and lays out dist/ember/, a renderer package for
# rox: plugin.json and the binary it names. Copy the folder into rox's
# plugins folder, or pack it there.
#
# rox gives a renderer no library path, and NixOS has no Vulkan loader on
# the default one. Inside the flake's dev shell EMBER_RUNPATH names the
# loader's folder, and the binary gets it as its runpath, so it finds the
# loader wherever rox starts it. That folder is a nix store path, kept only
# as long as the dev shell is.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --bin ember

bin=ember
case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) bin=ember.exe ;;
esac

rm -rf dist/ember
mkdir -p dist/ember
cp plugin.json dist/ember/
cp "target/release/$bin" dist/ember/

if [ -n "${EMBER_RUNPATH:-}" ]; then
    patchelf --add-rpath "$EMBER_RUNPATH" "dist/ember/$bin"
    echo "runpath: $(patchelf --print-rpath "dist/ember/$bin")"
fi

echo "package: dist/ember"
