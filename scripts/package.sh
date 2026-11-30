#!/usr/bin/env bash
# Builds Ember in release for this machine and packs dist/roxr-ember.roxr, a
# renderer package for rox holding this platform's build, with
# dist/SHA256SUMS beside it.
#
# rox gives a renderer no library path, and NixOS has no Vulkan loader on
# the default one. Inside the flake's dev shell EMBER_RUNPATH names the
# loader's folder, and the packed binary gets it as its runpath, so it finds
# the loader wherever rox starts it. That folder is a nix store path, kept
# only as long as the dev shell is.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

cargo build --release --bin roxr-ember

key="$(cargo xtask platform)"
bin=roxr-ember
case "$key" in
    windows-*) bin=roxr-ember.exe ;;
esac

# The runpath goes on a copy, so cargo's own build stays as cargo left it.
staged="$root/target/package/$key"
rm -rf "$staged"
mkdir -p "$staged"
cp "target/release/$bin" "$staged/$bin"

if [ -n "${EMBER_RUNPATH:-}" ]; then
    patchelf --add-rpath "$EMBER_RUNPATH" "$staged/$bin"
    echo "runpath: $(patchelf --print-rpath "$staged/$bin")"
fi

cargo xtask pack "$key=$staged/$bin"
