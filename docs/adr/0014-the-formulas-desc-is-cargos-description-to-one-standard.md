# 0014. The formula's desc is Cargo.toml's description, to one standard

Status: accepted, 2026-12-14 (a factorium worker, for Felix).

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

With that line comes `# agent-when: <text>`, the skill's `description` on one line, its one home;
a skill whose `description` does not begin `Use when` is refused the same way, as `agent-cli help
release` asks of a tool whose release script is its own. `packaging/release.sh dry-run <vX.Y.Z>`
runs these checks and prints the formula, building nothing.

## Consequences

- Changing the desc is a change to Cargo.toml; the next cut publishes it.
- A description off the standard, the desc or the skill's, fails the gate's `release.sh check`,
  not the cut.
