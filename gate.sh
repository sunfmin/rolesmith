#!/bin/sh
# The gate: what must pass before anything lands (factorium.toml's [gate]).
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
# Each stand-in answers every case of its contract (truefit.toml).
truefit contract
# Each document in its one home, within its budget, measured against .docfit/baseline.json.
docfit check
# The release build, universal, at the development form (ADR 0002): what a cut builds.
DIST=target/dist packaging/release.sh check
