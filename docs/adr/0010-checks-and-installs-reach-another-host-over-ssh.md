# 0010. Checks and installs reach another host over ssh

Status: accepted, 2026-12-06 (a factorium worker, for Felix, on `agent-cli doctor`'s `remote_shell` finding at `src/host.rs:52`).

## Context

`rolesmith doctor --host <host>` and `rolesmith tool install --host <host>` check and install a
role's programs on another machine (a build host a device is plugged into), as `ssh -o
BatchMode=yes -- <host> sh -c '<command>'` (`src/host.rs`). agent-cli's rule `remote_shell` says a
tool reaches no other machine itself: its caller pipes to it, `<tool> … | ssh <host> <tool> …`.

That pipe needs the tool on the other host. `--host` exists for a host that has none of
rolesmith yet: the checks and installs are plain `sh` lines, and the role's programs are what the
host lacks, so a remote rolesmith would be one more thing to install before the first check.

## Decision

rolesmith keeps `--host`: `src/host.rs` is the one place that builds the `ssh` command line, and
the other host needs `sh` and ssh access by key, nothing of rolesmith. `agent-cli.toml` declares
the departure from `remote_shell`, naming this record.

## Considered

- A) Drop `--host` and leave another machine to the caller, as `remote_shell` says. Rejected: the
  caller would first install rolesmith on the host, and `doctor`'s fix lines would no longer name a
  command the caller can run from here.
- B) Keep `--host` and declare the departure. Chosen.

## Consequences

`agent-cli doctor` answers no `remote_shell` finding for `src/host.rs`. A second place that runs
`ssh` would still be found, since the departure is the tool's whole: keep the one home in
`src/host.rs`.
