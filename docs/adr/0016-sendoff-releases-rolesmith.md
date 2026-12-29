# 0016. sendoff releases rolesmith

Status: accepted, 2026-12-28. Supersedes ADR 0002 and amends ADR 0014.

## Context

GitHub can start the tap's workflow even if the caller loses the reply. Removing the tag then
can break a build in progress. The tools that share the tap use sendoff to track the run and
decide when to retry or remove an unpublished tag.

## Decision

Only when the owner asks for a release, run `sendoff plan rolesmith`. Review the commits, version
and any refusals, then run `sendoff run <plan id>`.

sendoff checks the planned commit, pushes the tag, dispatches the tap's workflow and waits for it.
It verifies the published formula, signed archive and local installation. A published version
keeps its tag. Resume an interrupted release with the same plan id.

The tap has `packaging/release.sh build vX.Y.Z OUT` run at the tag. The script stamps the version
through `ROLESMITH_RELEASE`, leaves `Cargo.toml` alone and writes the universal macOS binary and
formula. The tap has the binary signed and notarized, fills in the formula and publishes both.

Invariant: **rolesmith's repository never holds a signing secret.** Who signs, and where the keys
are, is in [the tap's README](https://github.com/sunfmin/homebrew-tap/blob/main/.github/workflows/README.md).

## Consequences

The gate runs `packaging/release.sh check` for the development version and `sendoff check` for
the release build and formula offline. Use `packaging/release.sh dry-run vX.Y.Z` to preview the
formula without building (ADR 0014).
