# 0014. The formula's desc is Cargo.toml's description, to one standard

Status: accepted, 2026-12-14 (a factorium worker, for Felix; rolesmith#214, factorium goal 14).

## Context

`packaging/release.sh` wrote the formula's `desc` as a literal, a second copy beside Cargo.toml's
`description`. The owner decided that every formula's desc is written in English to one standard,
in one place, and that a formula an agent reads first is marked so that it can be listed for agents.

## Decision

**The formula's desc has one home, Cargo.toml's `description`.** `release.sh build` (which `check`
and `cut` run) reads it there and refuses, before it builds anything, a description that is empty,
over 80 characters, starts with `rolesmith`, says `binary` or `parses a command`, or ends with a
period. The formula carries `# audience: agent` exactly when the repo holds
`skills/rolesmith/SKILL.md`, the skill an agent installs to use rolesmith.

## Consequences

- Changing the desc is a change to Cargo.toml; the next cut publishes it.
- A description off the standard fails the gate's `release.sh check`, not the cut.
