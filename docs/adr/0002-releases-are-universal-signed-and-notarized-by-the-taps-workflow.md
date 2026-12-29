# 0002. Releases are universal, signed and notarized through the tap

Status: accepted, 2026-11-22. Superseded by ADR 0016.

## Context

Until this decision a cut built on the cutting host for aarch64 only and
published from there. The binary was only ad hoc signed: Intel Macs could not run it, and Gatekeeper
rejected a copy downloaded in a browser.

The owner, 2026-11-22: 「把所有的工具都变成 universal。」
「这个密钥的环境变量可以统一配置到账号上面吗？」 A personal account has no account-wide secrets, so
slimfit's [ADR 0013](https://github.com/sunfmin/slimfit/blob/main/docs/adr/0013-releases-are-signed-and-notarized-by-the-taps-workflow.md)
keeps them out of every tool's repository, behind sunfmin/homebrew-tap's `release` workflow
(contract: the tap's `.github/workflows/README.md`).

## Decision

rolesmith follows slimfit's ADR 0013. sunfmin/rolesmith has no signing secret and no release
workflow; ADR 0016 says where signing is described.

- **rolesmith builds.** `packaging/release.sh build <vX.Y.Z> <outdir>` builds `aarch64-apple-darwin`
  and `x86_64-apple-darwin` with `ROLESMITH_RELEASE` set, checks the binary says the version,
  `lipo -create`s them, and leaves the universal `rolesmith` and `rolesmith.rb` (no
  `depends_on arch`, `url "@URL@"`, `sha256 "@SHA256@"`) in `<outdir>`. The gate's `check` and the
  cut run the same `build`.
- **The tap publishes**: it has rolesmith built at the tag with `build`, signed with hardened
  runtime, notarized and verified, then publishes `rolesmith-v<X.Y.Z>` and
  `Formula/rolesmith.rb`.
- **The cut is two modes.** `prepare`, `[cut]`'s step, builds here. `publish`, its `wait`, holds no
  queue: it pushes the tag, runs the tap's `release` workflow on it and waits for that run, at most
  `RELEASE_WAIT_LIMIT` (2400 s). When it ends it cancels a run still going, then takes its tag away,
  since the caller tags HEAD itself.
- **On TERM `publish` has 2 s**, so it leaves the tag with a run that goes on or is
  green, and otherwise takes the tag away.
- **The cut repeats a run that lacked a runner.** A failed run with a job given no runner, and none
  that ran and failed, is dispatched again while time is left; any other red run fails the cut.
- **`publish` exits 75 only when its limit is up for want of a runner.** The caller then
  retries automatically.
- **The cut checks what the tap published.** It fails unless the tap's formula says the version, the
  archive it names downloads at its sha256, and the binary in it is universal with a valid Developer
  ID Application signature (`release.sh signed <file>`).

## Consequences

- The gate builds two release targets; `[cut] limit` is 2700 s: the wait, then 300 s to check
  what was published.
- A cut needs only `gh` logged in as a user who may push rolesmith's tags and dispatch the tap's
  workflow; no tap token or deploy key on the host.
