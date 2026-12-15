# rolesmith

Roles for any coding agent. A **role** does one kind of work (ship an app to the App Store, write a
Rust CLI, test an iOS UI) and carries what an agent needs for it: core memory, skills, the programs
it runs and the credentials it reads. Roles live in git **libraries** anyone can share; rolesmith
installs them into Claude Code, Codex or anything that reads skills, and keeps the loop that makes
them better: lessons recorded as they happen, distilled into the role when a person says so.

rolesmith calls no model. The agent you are working with does the writing; rolesmith hands it a
brief and checks the result.

```sh
rolesmith source add felix https://github.com/sunfmin/lore
rolesmith suggest                                  # roles that fit this project
rolesmith use app-store-releaser --into claude-code
eval "$(rolesmith env app-store-releaser)"         # its credentials, from optokens or this host's own command
rolesmith lesson add app-store-releaser --evidence <url> < lesson.md
rolesmith distill app-store-releaser               # when you decide to fold lessons in
```

`use` writes a short managed section into the project's `CLAUDE.md` (or `AGENTS.md`); commit it
with `rolesmith.toml`. An agent on a fresh clone reads it and, without being reminded, installs or
upgrades rolesmith, runs `rolesmith sync` and reads its roles' core skills: a new machine needs no
setup of its own.

`rolesmith sync --global` generates the user's global file, which `~/.claude/CLAUDE.md` and
`~/.codex/AGENTS.md` link to: each library's global.md, every role, and the agent tools of the
taps the libraries name. It is never edited by hand ([ADR 0015](docs/adr/0015-the-users-global-file-is-generated-whole-from-the-libraries.md)).

`rolesmith --help` is the manual: what each command is for, grouped by who runs it, and its topics.
Run `rolesmith <command> --help` before a command's first run; `rolesmith help composing` says how to
put several roles together for one agent, `rolesmith help all` prints everything. The help is written
with [agent-help](https://github.com/sunfmin/agent-cli/tree/main/crates/agent-help), as Markdown on
the code each fact lives in.

Install: `brew install sunfmin/tap/rolesmith`. The binary is universal (Apple silicon and Intel),
Developer ID signed and notarized ([ADR 0002](docs/adr/0002-releases-are-universal-signed-and-notarized-by-the-taps-workflow.md)).

## CI downloads

[Prebuild RoleSmith](https://github.com/sunfmin/rolesmith/actions/workflows/prebuild.yml)
builds Linux (glibc), macOS and Windows for x86-64 and ARM64. Download the artifact
for your target from a successful run. Unzip it, verify the archive with
`sha256sum -c *.sha256` (macOS: `shasum -a 256 -c *.sha256`), then extract the
tarball and put `rolesmith` or `rolesmith.exe` on your PATH. CI archives are
unsigned. The Homebrew release above remains signed and notarized.

On Windows, install Git for Windows and make Git's `sh` available on PATH for
shell commands. Global sync requires permission to create file symlinks
(e.g. Developer Mode). Individual roles may require platform-specific tools.

Status: being built. The manual is `rolesmith help all`; the words are in
[GLOSSARY.md](GLOSSARY.md); the decisions in [docs/adr/](docs/adr/).

License: MIT.
