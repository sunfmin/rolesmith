# 0011. Effects stay in the binary's package

Status: accepted, 2026-12-09 (a factorium worker, for Felix, on `agent-cli doctor`'s `crates` finding).

## Context

agent-cli's rule `crates` wants a workspace of pure crates, one effect library crate holding
`handle`, and a binary crate that only parses, carries and prints. rolesmith has the pure crate,
`crates/rolesmith-core`, checked by Flux; its effect code is the library of the root package
(`src/lib.rs`), beside a `src/main.rs` of one line.

## Decision

The effect code stays in the root package. A command is one module of `src/commands/`: its
arguments, its help, its JSON shape and what it does, registered by one line. The parser, the manual
and `agent-context` are generated from that list. What decides without I/O still goes to
`crates/rolesmith-core`. `agent-cli.toml` declares the departure from `crates`, naming this record.

## Considered

- A) Add an effect crate, rolesmith-service, and move the effect code there, as the rule says. Rejected: with
  no `Request` to carry between them (ADR 0012), the two crates would have one caller and one
  callee, and each command would be split between them: `agent-context` and the manual read the
  parser, the commands and their shapes together.
- B) Move everything but `src/main.rs` into that crate. Rejected: the finding would go, and the
  parser and the effects would sit in one crate as they do now.
- C) Keep the root package and declare the departure. Chosen.

## Consequences

`agent-cli doctor` answers no `crates` finding here at all: also not a second effect library crate,
nor a `src/main.rs` that declares more than `main`. Keep both out by hand.

Undo: undo ADR 0012, move what reads and changes the world into an effect crate, rolesmith-service, and
delete the `[[departure]]`.
