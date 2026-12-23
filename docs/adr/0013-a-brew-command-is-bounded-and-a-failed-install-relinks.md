# 0013. A brew command is bounded, and a failed install relinks

Status: accepted, 2026-12-14 (a factorium worker, for Felix). Amended 2026-12-24: an install that
ends well links too.

## Context

A `brew upgrade` of a tool was seen to pour the new version, unlink the old one from brew's `bin`
and then hang, at 0 % CPU, for as long as it was left. The tool was off the `PATH` for those
minutes, and every gate that ran it failed. `brew link --overwrite <name>` then linked the new
version at once.

## Decision

Installing or upgrading a tool never leaves it off the `PATH` beyond a short bound, and never waits
forever on brew.

Every brew command rolesmith runs gets 120 seconds (`ROLESMITH_BREW_TIMEOUT=<seconds>` sets
another limit for a run); past it, its process group is killed with SIGKILL and the command is
refused, naming the limit. A `brew install` or `brew upgrade` that fails or is killed is followed by
`brew link --overwrite <name>`, which links the keg brew's `opt` points at, and the refusal says
what the relink did and whether the tool's check passes after it.

An install or upgrade that exits 0 and leaves the formula unlinked, or finds its version there
unlinked, is followed by the same link, before the tool's check runs. brew was seen to leave a new
version so, and running it again installs nothing and links nothing. A keg-only formula is left as
it is.

## Considered

- A `--brew-timeout` flag. Rejected: `tool install`, `use`, `sync` and `doctor` all run brew, and
  the limit has one home, where brew is run.
- Relinking the old version. Rejected: brew already lists the new one as installed and `opt` points
  at it, so linking the old one splits brew's state.

## Consequences

- On another host the limit ends the `ssh`; the remote brew may outlive it.
- Undo: run brew with `Host::sh` again in `src/brew.rs`, drop the relink, and revert this ADR.
