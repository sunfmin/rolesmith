//! `rolesmith status [--project <dir> | --global]`: per role of a project (or of the global
//! installs), its pinned rev, its source's `main`, and whether its generated files are what the
//! record generates.

use serde_json::{Value, json};

use super::{Command, Failure, Output, sync};
use crate::global;
use crate::project::{self, Place, Record, RoleEntry};
use crate::sources;

/// Show, per recorded role: the rev it is pinned at, the source here that serves it, its source's local `main`, how many commits the rev is behind and ahead of it, the roles it requires, and the generated files that differ from what the record generates (drift).
///
/// With `--global` it also compares the global file with what `rolesmith sync --global` would generate now, and each link to it (`~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`): the file differing (a hand edit, or a source or tap that moved since) or missing, and a link missing, pointing elsewhere or replaced by a file, are each drift under `global.drift`. It reads what `sync --global` reads, offline.
///
/// Run it to see whether a project's roles are current and intact. Drift is repaired by `rolesmith sync`; a rev behind `main` is moved by `rolesmith update`. It writes no generated file, but adds a source the record names that this machine lacks, as `sync` does. A role whose source name this machine lacks, but whose `url` is a source here, is read from that source (`served_by`), as every command reading a record does; the record is not rewritten.
#[derive(clap::Args)]
#[command(verbatim_doc_comment)]
pub struct Args {
    #[command(flatten)]
    pub place: sync::Where,
}

impl Command for Args {
    const NAME: &'static str = "status";

    fn output_shape() -> Value {
        let count = json!({ "type": ["integer", "null"], "minimum": 0 });
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["project", "roles"],
            "properties": {
                "global": { "type": "object", "required": ["file", "drift", "untapped"],
                            "description": "status --global: the global file and its links",
                            "properties": {
                    "file": { "type": "string", "description": "the global file's path" },
                    "drift": { "type": "array", "description": "the file differing from what sync --global generates, or missing; a link missing, pointing elsewhere, or a file",
                               "items": { "type": "object", "required": ["path", "why"],
                                          "properties": { "path": { "type": "string", "description": "the file's path, or a link's as ~/<path>" },
                                                          "why": { "type": "string" } } } },
                    "untapped": { "type": "array", "items": { "type": "string" },
                                  "description": "taps a library names that brew here has not tapped" }
                } },
                "project": { "type": ["string", "null"], "description": "the project's root; null for --global" },
                "roles": { "type": "array", "items": {
                    "type": "object",
                    "required": ["name", "source", "served_by", "rev", "main", "behind", "ahead", "requires", "drift"],
                    "properties": {
                        "name": { "type": "string" },
                        "source": { "type": "string", "description": "the source the record names" },
                        "served_by": { "type": "string", "description": "the source on this machine it is read from: the one the record names, or the one with its url" },
                        "rev": { "type": "string", "description": "the pinned full SHA" },
                        "main": { "type": ["string", "null"], "description": "full SHA of the source clone's local main" },
                        "behind": count.clone(),
                        "ahead": count,
                        "requires": { "type": "array", "items": { "type": "string" },
                                      "description": "the roles it requires, transitively, installed with it at its rev" },
                        "drift": { "type": "array", "items": { "type": "string" },
                                   "description": "generated files of it and the roles it requires that differ from what the record generates, or are missing" }
                    }
                } }
            }
        })
    }

    fn run(self) -> Result<Output, Failure> {
        let place = self.place.place()?;
        let record = Record::load(&place)?;
        let (roles, lines): (Vec<Value>, Vec<String>) = record
            .role
            .iter()
            .map(|entry| role_status(&place, entry))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .unzip();
        let mut human = if lines.is_empty() {
            format!("no roles in {}\n", place.record_name())
        } else {
            lines.concat()
        };
        let mut json = json!({ "project": place.project_name(), "roles": roles });
        if place.global {
            let plan = global::plan()?;
            let drift = global::drift(&plan)?;
            if drift.is_empty() {
                human.push_str(&format!("global file {}: matches\n", plan.file.display()));
            }
            for (path, why) in &drift {
                human.push_str(&format!(
                    "drift (run `rolesmith sync --global`): {path} {why}\n"
                ));
            }
            json["global"] = json!({
                "file": plan.file.display().to_string(),
                "drift": drift.iter().map(|(path, why)| json!({ "path": path, "why": why })).collect::<Vec<_>>(),
                "untapped": plan.untapped,
            });
        }
        Ok(Output { json, human })
    }
}

/// A role's status as JSON, and its line of human text.
fn role_status(place: &Place, entry: &RoleEntry) -> Result<(Value, String), Failure> {
    // Reading what the record generates adds a missing source and fetches a missing rev, as sync.
    let project::Drift {
        files: drift,
        requires,
        served_by,
    } = project::drift(place, entry)?;
    let clone = sources::clone_dir(&served_by)?;
    let main = sources::main_commit(&clone);
    let (mut ahead, mut behind) = (None, None);
    let at = match &main {
        None => "its source has no main".to_owned(),
        Some(main) => {
            let range = format!("{}...{main}", entry.rev);
            let counts = sources::git(
                Some(&clone),
                &["rev-list", "--left-right", "--count", &range],
            )?;
            let mut n = counts.split_whitespace().map(|c| c.parse::<u64>().ok());
            (ahead, behind) = (n.next().flatten(), n.next().flatten());
            match (behind, ahead) {
                (Some(0), Some(0)) => "at main".to_owned(),
                _ => format!(
                    "main {main}: {} behind, {} ahead",
                    behind.unwrap_or(0),
                    ahead.unwrap_or(0)
                ),
            }
        }
    };
    let files = if drift.is_empty() {
        "files match".to_owned()
    } else {
        format!("drift (run `rolesmith sync`): {}", drift.join(", "))
    };
    let requiring = if requires.is_empty() {
        String::new()
    } else {
        format!("; requires {}", requires.join(", "))
    };
    let served = if served_by == entry.source {
        String::new()
    } else {
        format!(" (served by source {served_by}, of the same url)")
    };
    let line = format!(
        "{}/{}{served} at {}{requiring}; {at}; {files}\n",
        entry.source, entry.name, entry.rev
    );
    let json = json!({
        "name": entry.name,
        "source": entry.source,
        "served_by": served_by,
        "rev": entry.rev,
        "main": main,
        "behind": behind,
        "ahead": ahead,
        "requires": requires,
        "drift": drift,
    });
    Ok((json, line))
}
