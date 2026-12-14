# Glossary

**Role**: the definition of one kind of work for an agent: a directory `roles/<role>/` of a library, with its `role.toml`, core memory, prohibitions and skills. _Avoid_: bot, persona, agent (an agent is what uses a role)

**Requires**: the roles of the same library a role builds on, named in its `role.toml`'s `requires`; installing the role installs them, transitively, at the same rev, without the project's record naming them. _Avoid_: depends, extends, inherits

**Library**: a git repository of roles and tools, with a `library.toml` at its root. Public or private. _Avoid_: registry, store

**Source**: a library as one machine knows it: a local name, its URL, and its clone under `$XDG_DATA_HOME/rolesmith/sources/`. _Avoid_: remote

**Core memory**: a role's `core.md`: rules in force for every task of the role, installed as the role's core skill.

**Skill**: `skills/<skill>/SKILL.md` of a role, loaded by an agent when its description fits the task.

**External skill**: a skill of another git repository that a role uses without a copy in its library: a `[[skill]]` of its `role.toml` naming the repository's URL, the skill's path in it and a pinned commit. rolesmith fetches it into its own cache and installs it like the role's own skills. _Avoid_: vendored skill, remote skill

**Tool**: a program a role runs, described by `tools/<tool>/tool.toml`: how to install it (pinned), how to check it, and the credential it needs.

**Host**: the machine a role's tools are checked and installed on: this one, or another reached by `ssh` (`--host`), which needs no rolesmith. Credentials are only ever read on this one. _Avoid_: remote, target (a target is an agent)

**Service**: a credential a role's work reads, named by its optokens Secret in `role.toml`'s `services`. rolesmith holds only the name.

**Service mapping**: a host's own choice to read a service from a command that prints its variables (1Password's `op inject`, a script) instead of optokens: a `[service.<name>]` of the host's `services.toml`, beside `sources.toml`. Never in a library. _Avoid_: provider, backend

**Probe**: one read of a mapped service's command by `doctor --probe`, with nothing that could answer a prompt and under a bound, to learn whether it reads `unattended` or `needs a person`; its outcome is kept on the host for the command it probed. _Avoid_: test, dry run

**Target**: an agent a role is installed into (`claude-code`, `codex`, `agents`), and the skill directory that agent reads.

**Install**: the files rolesmith generates in a target's skill directory for a role, listed in a manifest and rewritten identically by `sync`. A **project install** is recorded in the project's `rolesmith.toml`; a **global install** in `global.toml`.

**Lesson**: what doing a role's work taught that the role should know next time, with its evidence: an open issue on the library's GitHub repository labelled `lesson` and `role:<role>`. _Avoid_: memory, note

**Distilling**: folding a role's open lessons into its core memory, skills or prohibitions, by an agent a person asked, landed as one pull request that closes them.

**Brief**: the Markdown rolesmith prints for the agent that is to draft a role (`new`) or distill one (`distill`): the task, the files, the limits, the last step.

**Entry file**: the file an agent reads first in a project, committed with it: `CLAUDE.md` for `claude-code`, `AGENTS.md` for `codex` and `agents`.

**Global file**: the one file every agent of the user reads first, `$XDG_DATA_HOME/rolesmith/global/AGENTS.md`, generated whole by `sync --global` from each source's global.md, roles and named taps, and linked from `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md`. Never edited by hand. _Avoid_: global CLAUDE.md, user memory

**Agent tool**: a formula of a tap a library names whose file carries the line `# audience: agent`; the global file lists it by its `# agent-when:` sentence.

**Managed section**: the lines rolesmith writes into a project's entry file between its fixed first and last lines, the same in every project, telling an agent on a fresh clone to install rolesmith, sync and read the roles' core skills. It names no role. _Avoid_: block, snippet
