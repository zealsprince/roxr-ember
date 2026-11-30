#!/usr/bin/env bash
# rox gives a renderer no library path and NixOS has no Vulkan loader on the default one,
# so the packed binary gets EMBER_RUNPATH, the dev shell's loader folder, as its runpath.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

cargo build --release --bin roxr-ember

key="$(cargo xtask platform)"
bin=roxr-ember
case "$key" in
    windows-*) bin=roxr-ember.exe ;;
esac

staged="$root/target/package/$key"
rm -rf "$staged"
mkdir -p "$staged"
cp "target/release/$bin" "$staged/$bin"

if [ -n "${EMBER_RUNPATH:-}" ]; then
    patchelf --add-rpath "$EMBER_RUNPATH" "$staged/$bin"
    echo "runpath: $(patchelf --print-rpath "$staged/$bin")"
fi

cargo xtask pack "$key=$staged/$bin"
