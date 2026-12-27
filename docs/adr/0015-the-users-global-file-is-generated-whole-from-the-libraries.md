# 0015. The user's global file is generated whole, from the libraries

Status: accepted, 2026-12-14 (a factorium worker, for Felix; the owner decided it in a grilling
session that day).

## Context

`~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md`, the files Claude Code and Codex read in every
project, were links to a hand-written file. Nothing in it listed the roles of the libraries or the
tools of the owner's tap, so an agent started without knowing them, and what it did say drifted
from the libraries by hand.

## Decision

`rolesmith sync --global` generates one file, the global file, whole, and links both entry files to
it; what it holds and in what order, `rolesmith sync --help` says. It holds no hand-written text:
what the user wants every agent to read is a library's global.md, changed by a pull request like
a role.

Invariant: **every line of the global file is derived from a library at a rev or a tap's formulas;
nothing in it has a home of its own.** So it can be written again at any time, and a hand edit is
drift, never content.

An agent tool is one whose formula carries `# audience: agent`, written by the tool's release from
its repository holding `skills/<tool>/SKILL.md`; its line is the formula's `# agent-when:`
sentence, else its `desc`. A tool's when-to-use sentence, not its description, routes a request to
it: two fresh agents given the request 「帮我对这个仓库做一次重构 review」 ran `slimfit --help` with
description lines and `mattpocock-cli help upstream` with when-to-use lines (one trial each).

## Considered

- A managed section in a hand-edited file, as a project's entry file has (ADR 0009). Rejected by
  the owner: the hand-edited part kept facts the libraries should hold, with no one keeping them in
  step.
- A list of agent tools in library.toml. Rejected: a second list to remember beside the tool's
  own skill; Homebrew formulas have no tag field, so the marker is a comment line.
  What a library may hold is the exceptions, `unlisted` (2026-12-27, the owner): a tool for one
  trade (bookkeeping, crochet) is still made for agents, so its marker stays true, but every
  session of every project would read its line. The tool is then named to the agent when wanted.
- A pointer to a command in place of the inlined tool lines. Rejected for now: an agent should know
  its tools from the first turn; revisit past about 80 lines.

## Consequences

- An existing hand-written entry file is refused until `--adopt` moves it aside; nothing of it is
  read into the global file.
- The first line names every source and tap rev, so any tap commit (any tool's release) makes the
  file drift until the next `sync --global`.
- The tap is read from brew's clone only: `sync` never runs `brew tap` or fetches it, and a tap not
  tapped is named in the file and by `doctor --global`.
- Which request reaches which tool is checked by hand, not by the gate: `tests/routing/requests.tsv`
  holds requests and the tool each should reach, and `tests/routing/check.sh` asks a fresh agent
  each and reports the misses.
