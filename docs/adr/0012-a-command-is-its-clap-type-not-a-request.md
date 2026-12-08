# 0012. A command is its clap type, not a `Request`

Status: accepted, 2026-12-09 (a factorium worker, for Felix, on `agent-cli doctor`'s `handle` finding).

## Context

agent-cli's rule `handle` wants each command parsed into a serde `Request` of a pure crate and
answered by one `handle(Request) -> Answer`, so that a local run and a call to a server are the same.
rolesmith has no server and chose no capability: every command reads the machine it runs on, and
`rolesmith env <role> -- <command>` replaces the process, so it has no answer to carry.

## Decision

A command is the clap type of its module in `src/commands/`, and `Registered::run` in
`src/commands/mod.rs` is the one function every command runs through, answering an `Output` or a
`Failure`. `agent-cli.toml` declares the departure from `handle`, naming this record.

## Considered

- A) Make the clap types themselves the `Request`, in `crates/rolesmith-core`. Tried and not
  possible: Flux, which must check every function of a pure crate, crashes on the code
  `clap::Subcommand` derives and cannot prove what a `default_value_t` of an enum derives.
- B) Keep the clap types and write a `Request` beside them, as agent-cli's skeleton does. Rejected:
  each argument would have two homes and a conversion between them, for a transport rolesmith does
  not have.
- C) Keep the clap types alone and declare the departure. Chosen.

## Consequences

`agent-cli doctor` answers no `handle` finding here at all: should rolesmith take `serve` or
`operators`, also not a `Request` that wraps untyped JSON, a command line built from a request, or
an `Operated` on another type. Taking either capability is the time to undo this.

Undo: define `Request` and `Answer` in `crates/rolesmith-core`, run every command through `handle`
in an effect crate, and delete the `[[departure]]`.
