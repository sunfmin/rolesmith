# rolesmith

A Rust CLI that keeps roles for coding agents in git libraries, installs them into any agent, and
records lessons that people have distilled into them. `rolesmith help all` is the manual: what
each command does, refuses and answers, written on the code each fact lives in. Read it before
changing behaviour, and change the help in the same commit when behaviour changes. A decision, and
a promise no help states, goes in an ADR (`docs/adr/`); a promise a run could break is registered
in `truefit.toml` too.

## Working here

- One director uses `ringmaster start` for another agent. The crew shares one directory and one
  branch. Workers test their changes, use `ringmaster ask` for a decision and report with
  `ringmaster done`. The director reviews the diff and `ringmaster log`, runs `./gate.sh` once
  and pushes `main` directly after the gate passes.
- The gate checks formatting, Flux on the pure crates under `crates/` (`./verify.sh`, every
  function checked, none trusted), clippy with warnings as errors, the tests and the release build.
- Tests run the built binary against temporary git repositories, with stand-ins for `gh` and
  `optokens` on `PATH`; no test reaches the network or 1Password.
- rolesmith never calls a model (ADR 0001) and never writes a secret (ADR 0007). A change that
  would is out of scope; say so on the issue.
- File work left for later as a GitHub issue on sunfmin/rolesmith. A role's lessons go to its
  library's GitHub issues (`rolesmith lesson --help`).
- Release only when the owner asks. Run `packaging/release.sh cut vX.Y.Z` at the commit to
  release. The script dispatches sunfmin/homebrew-tap's workflow and verifies what it published.
