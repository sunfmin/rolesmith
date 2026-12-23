//! `rolesmith sync [--project <dir> | --global]`: make the generated files equal what the record
//! (`rolesmith.toml` or `global.toml`) says, adding a missing source from its `url`.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{Command, Failure, Output};
use crate::global;
use crate::host::Host;
use crate::install;
use crate::needs;
use crate::project::{self, Place, Record, Synced};

/// Make the generated files equal what the record (`rolesmith.toml`, or `global.toml` with `--global`) says.
///
/// Run it after cloning a project, after editing `rolesmith.toml` by hand, or when `rolesmith status` shows drift. It writes only the files that differ and deletes only files the manifest lists that the record no longer generates. A source the record names that this machine lacks is added from the record's `url`. It writes the managed section of each target's entry file again when it differs, and takes it out of an entry file no target names. A record with no roles is an answer that writes nothing.
///
/// ## The global file
///
/// With `--global` it also generates, whole, the user's global file `$XDG_DATA_HOME/rolesmith/global/AGENTS.md` (default `~/.local/share/rolesmith/`), and links `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md` to it, the files Claude Code and Codex read in every project. It holds, in order:
///
/// 1. a first line saying it is generated, from which source revs and tap revs, and that it is changed by editing the library, then running `rolesmith sync --global`;
/// 2. each source's `global.md`, in source order;
/// 3. `## Roles`: one line per role of every source, `<source>/<role>: <description>`;
/// 4. `## Tools`: one line per agent tool of each tap a library's `library.toml` names (`rolesmith help library` says which formulas), sorted by name, under a line telling the agent to run the tool's `--help` before a task it covers;
/// 5. what the managed section of a project's entry file tells an agent to do (`rolesmith use --help`), for a project with `rolesmith.toml`.
///
/// Each source is read at its clone's local `main` and each tap from brew's clone, `$(brew --repository)/Library/Taps/<user>/homebrew-<tap>`: nothing is fetched. A tap brew has not tapped is named in the file and under `global.untapped`, never fetched; `rolesmith doctor --global` names its fix. A second run writes nothing. Edit the file by hand and the next `sync --global` writes it back; `rolesmith status --global` shows the edit as drift. Unlike a project's entry file, neither gets a managed section.
///
/// A link's path that holds a regular file, or a link to anything else, is refused before anything is written, naming each and what it points to. `--adopt` moves each first to `<path>.rolesmith-adopted-<time>` (UTC), said under `global.adopted`, then links it.
///
/// Then it installs each program of the recorded roles, and of every role they require, whose check fails on this machine, as `rolesmith tool install --project` does (its help says how), and lists every program under `tools`. `--no-install` checks and installs none.
///
/// ## Refusals
///
/// - a program that cannot be installed, with `tool install`'s refusal: it exits 1, the files already written and kept, so running it again installs the rest;
///
/// - a `--project` that is not a directory, or a record that does not parse or names an unknown target;
/// - a file in an install directory that the manifest does not list;
/// - an entry file whose managed section has its first line but no last line after it;
/// - with `--global`, without `--adopt`: a regular file, or a link elsewhere, at `~/.claude/CLAUDE.md` or `~/.codex/AGENTS.md`, listed with `--json` as `error.links`.
#[derive(clap::Args)]
#[command(verbatim_doc_comment)]
pub struct Args {
    #[command(flatten)]
    pub place: Where,

    #[command(flatten)]
    pub programs: Programs,

    /// With --global: move a file, or a link elsewhere, at a path the global file is linked from to <path>.rolesmith-adopted-<time>, then link it.
    #[arg(long, requires = "global")]
    pub adopt: bool,
}

/// `--no-install`, of `use` and `sync`.
#[derive(clap::Args)]
pub struct Programs {
    /// Leave the roles' programs as they are: check and install none.
    #[arg(long)]
    pub no_install: bool,
}

impl Programs {
    /// After the roles of `record` at `place` are recorded and written, install each program of
    /// them, and of every role they require, whose check fails, as `tool install --project` does,
    /// and add them to `output` under `tools`. A refusal says the roles are kept, so running the
    /// command again finishes.
    pub fn install(
        self,
        place: &Place,
        record: &Record,
        mut output: Output,
    ) -> Result<Output, Failure> {
        if self.no_install {
            output.json["tools"] = json!([]);
            return Ok(output);
        }
        let (_, needs) = needs::of_record(place, record)?;
        let (tools, lines) = install::programs(&Host::Here, &needs).map_err(|f| {
            Failure::new(format!(
                "{}; the roles are recorded in {} and their skills written: run it again to install the rest",
                f.message,
                place.record_name()
            ))
        })?;
        output.json["tools"] = json!(tools);
        output.human.push_str(&lines);
        Ok(output)
    }
}

/// Where `use`, `sync`, `status`, `update` and `remove` work: a project, or the user's global
/// installs.
#[derive(clap::Args)]
pub struct Where {
    /// The project's root (default: the current directory).
    #[arg(long, value_name = "DIR", conflicts_with = "global")]
    pub project: Option<PathBuf>,

    /// The user's own installs, recorded in global.toml; nothing is written into a project.
    #[arg(long)]
    pub global: bool,
}

impl Where {
    /// The place these flags name.
    pub fn place(self) -> Result<Place, Failure> {
        if self.global {
            Place::global()
        } else {
            project_dir(self.project).map(Place::project)
        }
    }
}

impl Command for Args {
    const NAME: &'static str = "sync";

    fn output_shape() -> Value {
        shape()
    }

    fn run(self) -> Result<Output, Failure> {
        let place = self.place.place()?;
        if place.global {
            global::refuse_unless_adopt(self.adopt)?;
        }
        let record = Record::load(&place)?;
        let synced = project::sync(&place, &record)?;
        let mut written = output(&place, &record, &synced);
        if place.global {
            let plan = global::plan()?;
            let done = global::write(&plan, self.adopt)?;
            global_output(&plan, &done, &mut written);
        }
        self.programs.install(&place, &record, written)
    }
}

/// Add what `sync --global` did to the global file and its links to `output`: under `global`,
/// and as lines of human text in place of `up to date` when anything changed.
fn global_output(plan: &global::Plan, done: &global::Written, output: &mut Output) {
    if (done.file || !done.linked.is_empty())
        && let Some(kept) = output.human.strip_suffix("up to date\n")
    {
        output.human = kept.to_owned();
    }
    let human = &mut output.human;
    if done.file {
        human.push_str(&format!("wrote {}\n", plan.file.display()));
    }
    for (path, to) in &done.adopted {
        human.push_str(&format!("moved {path} to {to}\n"));
    }
    for path in &done.linked {
        human.push_str(&format!("linked {path} to {}\n", plan.file.display()));
    }
    for tap in &plan.untapped {
        human.push_str(&format!(
            "the tap {tap} is not tapped, so its tools are not listed: `brew tap {tap}`, then `rolesmith sync --global`\n"
        ));
    }
    output.json["global"] = json!({
        "file": plan.file.display().to_string(),
        "written": done.file,
        "linked": done.linked,
        "adopted": done.adopted.iter().map(|(path, to)| json!({ "path": path, "to": to })).collect::<Vec<_>>(),
        "untapped": plan.untapped,
    });
}

/// What `use` and `sync` print: the project, its roles, and what changed.
pub fn shape() -> Value {
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": ["project", "roles", "required", "written", "removed"],
        "properties": {
            "project": { "type": ["string", "null"], "description": "the project's root; null for --global" },
            "roles": { "type": "array", "items": {
                "type": "object", "required": ["name", "source", "url", "rev", "into"],
                "properties": {
                    "name": { "type": "string" },
                    "source": { "type": "string" },
                    "url": { "type": "string" },
                    "rev": { "type": "string", "description": "full SHA" },
                    "into": strings.clone()
                }
            } },
            "required": { "type": "array",
                          "description": "roles installed only because recorded roles require them, at their rev",
                          "items": {
                "type": "object", "required": ["name", "source", "rev", "by"],
                "properties": {
                    "name": { "type": "string" },
                    "source": { "type": "string" },
                    "rev": { "type": "string", "description": "full SHA" },
                    "by": { "type": "array", "items": { "type": "string" },
                            "description": "the recorded roles that require it" }
                }
            } },
            "written": { "type": "array", "items": { "type": "string" },
                         "description": "files written because they differed, relative to the project (to HOME for --global)" },
            "removed": { "type": "array", "items": { "type": "string" },
                         "description": "generated files deleted, relative to the project (to HOME for --global)" },
            "global": { "type": "object", "required": ["file", "written", "linked", "adopted", "untapped"],
                        "description": "sync --global: the global file and its links",
                        "properties": {
                "file": { "type": "string", "description": "the global file's path" },
                "written": { "type": "boolean", "description": "whether it was written because it differed" },
                "linked": { "type": "array", "items": { "type": "string" }, "description": "links made to it, as ~/<path>" },
                "adopted": { "type": "array", "description": "with --adopt: what was moved aside first",
                             "items": { "type": "object", "required": ["path", "to"],
                                        "properties": { "path": { "type": "string" }, "to": { "type": "string" } } } },
                "untapped": { "type": "array", "items": { "type": "string" },
                              "description": "taps a library names that brew here has not tapped; their tools are not listed" }
            } },
            "tools": { "type": "array",
                       "description": "use and sync: each program of the roles and of the roles they require, checked and installed when its check failed; empty with --no-install",
                       "items": {
                "type": "object", "required": ["name", "method", "formula", "from"],
                "properties": {
                    "name": { "type": "string" },
                    "method": { "enum": ["brew", "script", null],
                                "description": "how it was installed; null when its check already passed" },
                    "formula": { "type": ["string", "null"], "description": "the formula brew installed; null otherwise" },
                    "linked": { "const": true, "description": "only when brew left the formula unlinked and rolesmith linked it" },
                    "from": { "type": "array", "items": { "type": "string" },
                              "description": "the roles that name it, as <source>/<role>" }
                }
            } }
        }
    })
}

/// The project root `--project` names, or the current directory.
pub fn project_dir(project: Option<PathBuf>) -> Result<PathBuf, Failure> {
    let dir = match project {
        Some(dir) => dir,
        None => std::env::current_dir()
            .map_err(|e| Failure::new(format!("cannot read the current directory: {e}")))?,
    };
    if !dir.is_dir() {
        return Err(Failure::new(format!(
            "the project {} is not a directory",
            dir.display()
        )));
    }
    Ok(dir)
}

/// Save `record` at `place`, sync it, and say what changed (`use`, `update`, `remove`).
pub fn install(place: &Place, record: &Record) -> Result<Output, Failure> {
    let synced = project::install(place, record)?;
    Ok(output(place, record, &synced))
}

/// The output of `use` and `sync`.
pub fn output(place: &Place, record: &Record, synced: &Synced) -> Output {
    let mut human = String::new();
    for r in &record.role {
        human.push_str(&format!(
            "{}/{} at {} into {}\n",
            r.source,
            r.name,
            r.rev,
            r.into.join(", ")
        ));
    }
    for r in &synced.required {
        human.push_str(&format!(
            "{}/{} at {}, required by {}\n",
            r.source,
            r.name,
            r.rev,
            r.by.join(", ")
        ));
    }
    if record.role.is_empty() {
        human.push_str(&format!("no roles in {}\n", place.record_name()));
    }
    for rel in &synced.written {
        human.push_str(&format!("wrote {rel}\n"));
    }
    for rel in &synced.removed {
        human.push_str(&format!("removed {rel}\n"));
    }
    if synced.written.is_empty() && synced.removed.is_empty() {
        human.push_str("up to date\n");
    }
    Output {
        json: json!({
            "project": place.project_name(),
            "roles": record.role,
            "required": synced.required,
            "written": synced.written,
            "removed": synced.removed,
        }),
        human,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_project_the_project_is_the_current_directory() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(project_dir(None).ok(), Some(here));
    }
}
