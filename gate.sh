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
# Every tie truefit judges without the real system, in one run (`truefit check --help`): each
# stand-in found declared and answering its cases, each promise kept by its test. A truefit older
# than 0.1.44, the first with `check`, is refused naming the upgrade, never run in an older step's
# place (agent-cli's ADR 0038).
truefit_said=$(truefit --version 2>&1) || truefit_said="no truefit: $truefit_said"
truefit_has=$(printf '%s\n' "$truefit_said" | sed -n 's/^truefit \([0-9]*\.[0-9]*\.[0-9]*\).*/\1/p')
if [ "$(printf '%s\n' 0.1.44 "$truefit_has" | sort -t. -k1,1n -k2,2n -k3,3n | sed -n 1p)" != 0.1.44 ]; then
    echo "gate: \`truefit check\` needs truefit 0.1.44 or newer, and this is: $truefit_said. Upgrade it: brew upgrade sunfmin/tap/truefit" >&2
    exit 1
fi
truefit check
# Each document in its one home, within its budget, measured against .docfit/baseline.json.
docfit check
# The release build, universal, at the development form (ADR 0002): what a cut builds.
DIST=target/dist packaging/release.sh check
