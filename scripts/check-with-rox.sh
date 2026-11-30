#!/usr/bin/env bash
# Checks a .roxr against Ember's own rules, then has rox read it the way
# installing it does, with `rox --check` in a scratch folder of its own. It
# needs no running rox and changes nothing in rox's data.
#
#   scripts/check-with-rox.sh <rox binary> [package]
#
# The package is dist/roxr-ember.roxr when none is given.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
    echo "usage: $0 <rox binary> [package]" >&2
    exit 2
fi

cargo run --quiet --manifest-path "$root/xtask/Cargo.toml" -- \
    verify "${2:-$root/dist/roxr-ember.roxr}" --rox "$1"
