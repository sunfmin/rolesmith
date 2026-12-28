How to put roles together for a project, a crew or a standalone agent.

For roles a whole crew has, install them in the shared project before `ringmaster start`. From its root, run `rolesmith use <role>... --into codex --into claude-code` for a crew using both agents, or `rolesmith sync` for roles already recorded. The crew works in one directory on one branch.

A role for one worker or one session needs no install there: `ringmaster start --role <role>` gives it to that worker alone, and `stablehand run --role <role>` starts a session under it in any directory.

1. Requires or use. A role that every agent of another role needs ("an iOS app coder is also a coder") is named in that role's `requires`, never listed again per project. A role some projects want and others do not (for example running tests on a real phone) is not required by anything; it is named in `rolesmith use` only for the projects that want it.
2. One project per combination. For a standalone agent working outside a repository, choose a directory for its roles and run `rolesmith use <role>... --into <target> --project <dir>`. Start the agent in that directory.
3. Name it by the kind of work, not by the project that first uses it, so another project doing the same work reuses it (e.g. `ios-ml-app`, not `chessmirror-roles`).
4. Its entry file (`CLAUDE.md` / `AGENTS.md` beside the installs) gets rolesmith's managed section, which tells the agent to sync and read each role's core skill `rolesmith-<role>`. Write anything else the agent needs outside the section; list no roles there, since `rolesmith.toml` is their record and each core skill names the roles it requires.
5. Changing a combination makes a new directory rather than editing one agents are running from. The old one is removed (`rolesmith remove`, then the directory) only after every agent started from it has finished.
6. New versions: `rolesmith source update <source> && rolesmith update --project <dir>`; agents started after that read the new version.
