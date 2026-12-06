//! `rolesmith source add|list|update|remove`: the libraries this machine knows.

use serde_json::{Value, json};

use super::{Command, Failure, Output};
use crate::project;
use crate::sources::{self, Entry, Sources};

/// Add, list, update and remove the libraries this machine knows.
///
/// A source is this machine's name for a library, a git repository of roles (see [sources and revs](help:sources)). Run `source add` once per library on a machine, and `source update` to bring in what a library has merged since.
///
/// Each subcommand's `rolesmith source <subcommand> --help` says when to run it and what it answers.
#[derive(clap::Args)]
#[command(verbatim_doc_comment)]
pub struct Args {
    #[command(subcommand)]
    pub action: Action,
}

#[derive(clap::Subcommand)]
pub enum Action {
    /// Clone a library and record it as a source.
    ///
    /// Run it once per library on a machine. It clones `<url>` into rolesmith's data directory and records `<name>` in `sources.toml`; the name is the `<source>` of `<source>/<role>`.
    ///
    /// ## Refusals
    ///
    /// - a name that is not lowercase letters, digits and single hyphens, or one already recorded;
    /// - a URL another source already has, naming that source: one library is one source on a machine. URLs are compared without a trailing `/` or `.git`;
    /// - a URL `git clone` cannot clone;
    /// - a repository without `library.toml` on its `main`.
    #[command(verbatim_doc_comment)]
    Add {
        /// The local name of the source (lowercase letters, digits and single hyphens).
        name: String,
        /// The library's git URL.
        url: String,
    },
    /// List each source: its name, URL, local `main` commit and how many roles it has there.
    ///
    /// It reads the clones only; it fetches nothing, so `main` is what the last `source add` or `source update` brought in. No sources is an answer, not a refusal.
    ///
    /// Sources that share a URL (recorded before `source add` refused it) are one library under two names: each names the others in `shares_url_with`, with the fix, `rolesmith source remove <the other>`. Removing one loses nothing: a record naming the removed source is read from the kept one, which has its `url`.
    #[command(verbatim_doc_comment)]
    List,
    /// Fetch and fast-forward each source's clone (or only the one named); never force.
    ///
    /// Run it before `rolesmith update`, which moves a project's roles to the local `main` this brings in and fetches nothing itself. It updates every source it can and then refuses, naming each that failed: a missing clone (remove the source and add it again), a fetch that failed, or a local `main` that moved apart from the library's.
    #[command(verbatim_doc_comment)]
    Update {
        /// Only this source.
        name: Option<String>,
    },
    /// Forget a source and delete its clone.
    ///
    /// It refuses while an install still records the source: a project's `rolesmith.toml` (of every project rolesmith has synced into that still exists) or the user's `global.toml`; a role recorded with a `url` another source here has is not one, since that source serves it. The refusal lists each, with `--json` as `error.projects`; run `rolesmith remove` of its roles there first.
    #[command(verbatim_doc_comment)]
    Remove {
        /// The source to remove.
        name: String,
    },
}

impl Command for Args {
    const NAME: &'static str = "source";

    fn output_shape() -> Value {
        let source = json!({
            "type": "object",
            "required": ["name", "url", "main", "roles", "shares_url_with"],
            "properties": {
                "name": { "type": "string" },
                "url": { "type": "string" },
                "shares_url_with": { "type": "array", "items": { "type": "string" },
                                     "description": "the other sources with this URL, one library under two names; the fix is `rolesmith source remove <the other>`" },
                "main": { "type": ["string", "null"], "description": "full SHA of the clone's local main" },
                "roles": { "type": "integer", "minimum": 0, "description": "roles on main" }
            }
        });
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "description": "by subcommand: add prints the source added; list its sources; update each source moved; remove the source removed",
            "oneOf": [
                { "title": "add", "type": "object", "required": ["added"], "properties": { "added": source.clone() } },
                { "title": "list", "type": "object", "required": ["sources"], "properties": { "sources": { "type": "array", "items": source } } },
                { "title": "update", "type": "object", "required": ["updated"], "properties": { "updated": { "type": "array", "items": {
                    "type": "object",
                    "required": ["name", "from", "to"],
                    "properties": {
                        "name": { "type": "string" },
                        "from": { "type": ["string", "null"] },
                        "to": { "type": "string" }
                    }
                } } } },
                { "title": "remove", "type": "object", "required": ["removed"], "properties": { "removed": { "type": "string" } } }
            ]
        })
    }

    fn run(self) -> Result<Output, Failure> {
        match self.action {
            Action::Add { name, url } => add(&name, &url),
            Action::List => list(),
            Action::Update { name } => update(name.as_deref()),
            Action::Remove { name } => remove(&name),
        }
    }
}

/// A source of `record` as `list` and `add` print it.
fn describe(record: &Sources, name: &str, entry: &Entry) -> Result<Value, Failure> {
    let clone = sources::clone_dir(name)?;
    let main = sources::main_commit(&clone);
    let roles = main
        .as_deref()
        .map_or(0, |sha| sources::roles_at(&clone, sha).len());
    let shares: Vec<&str> = record.with_url(&entry.url).filter(|n| *n != name).collect();
    Ok(
        json!({ "name": name, "url": entry.url, "main": main, "roles": roles, "shares_url_with": shares }),
    )
}

fn line(s: &Value) -> String {
    let mut line = format!(
        "{}\t{}\t{}\t{} role(s)\n",
        s["name"].as_str().unwrap_or_default(),
        s["url"].as_str().unwrap_or_default(),
        s["main"].as_str().unwrap_or("(no main)"),
        s["roles"]
    );
    for other in s["shares_url_with"].as_array().into_iter().flatten() {
        let other = other.as_str().unwrap_or_default();
        line.push_str(&format!(
            "  shares its URL with {other}, one library under two names; keep one: `rolesmith source remove {other}`\n"
        ));
    }
    line
}

fn add(name: &str, url: &str) -> Result<Output, Failure> {
    let mut record = Sources::load()?;
    sources::add(&mut record, name, url)?;
    let added = describe(&record, name, &record.source[name])?;
    Ok(Output {
        human: format!("added {}", line(&added)),
        json: json!({ "added": added }),
    })
}

fn list() -> Result<Output, Failure> {
    let record = Sources::load()?;
    let listed = record
        .source
        .iter()
        .map(|(name, entry)| describe(&record, name, entry))
        .collect::<Result<Vec<_>, _>>()?;
    let human = if listed.is_empty() {
        "no sources; add one with `rolesmith source add <name> <git-url>`\n".to_owned()
    } else {
        listed.iter().map(line).collect()
    };
    Ok(Output {
        json: json!({ "sources": listed }),
        human,
    })
}

fn update(only: Option<&str>) -> Result<Output, Failure> {
    let record = Sources::load()?;
    let names: Vec<&str> = match only {
        Some(name) => {
            record.get(name)?;
            vec![name]
        }
        None => record.source.keys().map(String::as_str).collect(),
    };

    let mut updated = Vec::new();
    let mut failed = Vec::new();
    for name in names {
        match sources::fast_forward(name) {
            Ok((from, to)) => updated.push(json!({ "name": name, "from": from, "to": to })),
            Err(e) => failed.push(format!("{name}: {}", e.message)),
        }
    }
    if !failed.is_empty() {
        return Err(Failure::new(format!(
            "{} source(s) not updated:\n  {}",
            failed.len(),
            failed.join("\n  ")
        )));
    }
    let human: String = updated
        .iter()
        .map(|u: &Value| {
            let (from, to) = (u["from"].as_str().unwrap_or("(none)"), &u["to"]);
            if u["from"] == u["to"] {
                format!("{}: up to date at {from}\n", u["name"].as_str().unwrap())
            } else {
                format!(
                    "{}: {from} -> {}\n",
                    u["name"].as_str().unwrap(),
                    to.as_str().unwrap()
                )
            }
        })
        .collect();
    Ok(Output {
        json: json!({ "updated": updated }),
        human,
    })
}

fn remove(name: &str) -> Result<Output, Failure> {
    let mut record = Sources::load()?;
    record.get(name)?;
    let users = project::recorded_by(name)?;
    if !users.is_empty() {
        return Err(Failure::listing(
            format!(
                "source {name} is recorded by {} record(s); `rolesmith remove` its roles there first:",
                users.len()
            ),
            "projects",
            &users,
            |u| json!({ "project": u.project, "roles": u.roles }),
        ));
    }
    let clone = sources::remove(&mut record, name)?;
    Ok(Output {
        json: json!({ "removed": name }),
        human: format!("removed {name} and deleted {}\n", clone.display()),
    })
}
