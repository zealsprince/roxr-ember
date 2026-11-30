#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
    echo "usage: $0 <rox binary> [package]" >&2
    exit 2
fi

cargo run --quiet --manifest-path "$root/xtask/Cargo.toml" -- \
    verify "${2:-$root/dist/zealsprince-ember.roxr}" --rox "$1"
