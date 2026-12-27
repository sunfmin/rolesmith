#!/bin/sh
# The director runs this once and pushes main directly only if it passes.
set -eu
cd "$(dirname "$0")"
cargo fmt --all --check
# Flux runs first, alone, before anything else is built: verify.sh stops a solver query of one
# function past twenty seconds as an error naming it, times each function, and with --gate fails
# unless every function of every Flux crate (crates/*) is checked, none trusted or ignored.
./verify.sh --gate
cargo clippy --workspace --all-targets --quiet -- -D warnings
# The tests, measured against .slimfit/baseline.json (in place of `cargo test`).
slimfit check
require_version() {
    said=$("$1" --version 2>&1) || said="no $1: $said"
    has=$(printf '%s\n' "$said" | sed -nE "s/^$1 ([0-9]+\.[0-9]+\.[0-9]+).*/\1/p")
    if [ "$(printf '%s\n' "$2" "$has" | sort -t. -k1,1n -k2,2n -k3,3n | sed -n 1p)" != "$2" ]; then
        echo "gate: \`$1 check\` needs $1 $2 or newer, got '$said'. Run brew upgrade sunfmin/tap/$1 (or brew install sunfmin/tap/$1)." >&2
        exit 1
    fi
}
# Each stand-in answers its cases and each promise has its test.
require_version truefit 0.1.44
truefit check
# Each document in its one home, within its budget, measured against .docfit/baseline.json.
docfit check
# Check the universal development build, then the release build and formula.
DIST=target/dist packaging/release.sh check
require_version sendoff 0.1.0
sendoff check
