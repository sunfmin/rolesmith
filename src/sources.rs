//! The libraries a machine knows, as sources: their record in
//! `$XDG_CONFIG_HOME/rolesmith/sources.toml`, their clones under
//! `$XDG_DATA_HOME/rolesmith/sources/<name>/`, and the roles they hold at a commit.
//!
//! Roles are read from a commit of the clone (its local `main` unless a rev is asked for), never
//! from its working tree, so what `list` and `show` print is what an install at that rev writes.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::commands::Failure;
use crate::library::{self, Library};
use crate::problem::Problem;

/// The branch of a library that is its current state.
pub const MAIN: &str = "main";

/// `sources.toml`: each source by its name.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sources {
    #[serde(default)]
    pub source: BTreeMap<String, Entry>,
}

/// One source's record.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub url: String,
}

/// `$XDG_CONFIG_HOME/rolesmith/sources.toml` (default `~/.config/rolesmith/`).
pub fn sources_file() -> Result<PathBuf, Failure> {
    Ok(xdg("XDG_CONFIG_HOME", ".config")?
        .join("rolesmith")
        .join("sources.toml"))
}

/// `$XDG_DATA_HOME/rolesmith/` (default `~/.local/share/rolesmith/`): what rolesmith keeps itself.
pub fn data_dir() -> Result<PathBuf, Failure> {
    Ok(xdg("XDG_DATA_HOME", ".local/share")?.join("rolesmith"))
}

/// `$XDG_DATA_HOME/rolesmith/sources/`.
pub fn clones_dir() -> Result<PathBuf, Failure> {
    Ok(data_dir()?.join("sources"))
}

/// The clone of the source `name`.
pub fn clone_dir(name: &str) -> Result<PathBuf, Failure> {
    Ok(clones_dir()?.join(name))
}

fn xdg(var: &str, default_under_home: &str) -> Result<PathBuf, Failure> {
    match std::env::var_os(var) {
        Some(dir) if Path::new(&dir).is_absolute() => Ok(PathBuf::from(dir)),
        _ => match std::env::var_os("HOME") {
            Some(home) if !home.is_empty() => Ok(PathBuf::from(home).join(default_under_home)),
            _ => Err(Failure::new(format!("neither {var} nor HOME is set"))),
        },
    }
}

impl Sources {
    /// The record; empty when there is no file yet.
    pub fn load() -> Result<Sources, Failure> {
        let file = sources_file()?;
        match std::fs::read_to_string(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Sources::default()),
            Err(e) => Err(Failure::new(format!("cannot read {}: {e}", file.display()))),
            Ok(text) => toml::from_str(&text).map_err(|e| {
                Failure::new(format!(
                    "{} does not parse: {}",
                    file.display(),
                    e.message().trim()
                ))
            }),
        }
    }

    /// Write the record, replacing the file whole so a reader never sees half of it.
    pub fn save(&self) -> Result<(), Failure> {
        let file = sources_file()?;
        let fail =
            |e: std::io::Error| Failure::new(format!("cannot write {}: {e}", file.display()));
        std::fs::create_dir_all(file.parent().expect("the file has a directory")).map_err(fail)?;
        let text = toml::to_string(self).expect("the record serializes");
        let partial = file.with_extension("toml.partial");
        std::fs::write(&partial, text).map_err(fail)?;
        std::fs::rename(&partial, &file).map_err(fail)
    }

    /// The source `name`, or a refusal naming the known ones.
    pub fn get(&self, name: &str) -> Result<&Entry, Failure> {
        self.source.get(name).ok_or_else(|| {
            Failure::new(format!(
                "no source named {name} (known: {})",
                self.names_or_none()
            ))
        })
    }

    /// The source `--source` names, or the one source there is when it names none; a refusal
    /// asking for `--source` when there are several.
    pub fn pick(&self, named: Option<String>) -> Result<String, Failure> {
        if let Some(name) = named {
            self.get(&name)?;
            return Ok(name);
        }
        let mut names = self.source.keys();
        match (names.next(), names.next()) {
            (Some(name), None) => Ok(name.clone()),
            (None, _) => Err(Failure::new(
                "no sources; add one with `rolesmith source add <name> <git-url>`",
            )),
            _ => Err(Failure::new(format!(
                "more than one source; name one with --source ({})",
                self.source.keys().cloned().collect::<Vec<_>>().join(", ")
            ))),
        }
    }

    /// The first source, by name, whose URL is `url` ([`same_url`]).
    pub fn with_url(&self, url: &str) -> Option<&str> {
        self.source
            .iter()
            .find(|(_, e)| same_url(&e.url, url))
            .map(|(name, _)| name.as_str())
    }

    /// The other sources recorded with the URL of the source `name`, by name.
    pub fn sharing_url(&self, name: &str) -> Vec<&str> {
        let Some(url) = self.source.get(name).map(|e| &e.url) else {
            return Vec::new();
        };
        self.source
            .iter()
            .filter(|(other, e)| *other != name && same_url(&e.url, url))
            .map(|(other, _)| other.as_str())
            .collect()
    }

    fn names_or_none(&self) -> String {
        if self.source.is_empty() {
            "none; add one with `rolesmith source add <name> <git-url>`".to_owned()
        } else {
            self.source.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    }
}

/// Whether two git URLs name one repository: equal once a trailing `/` and a trailing `.git` are
/// dropped from each, which git does not do itself.
pub fn same_url(a: &str, b: &str) -> bool {
    fn bare(url: &str) -> &str {
        let url = url.trim_end_matches('/');
        url.strip_suffix(".git")
            .unwrap_or(url)
            .trim_end_matches('/')
    }
    bare(a) == bare(b)
}

/// Clone the library at `url` as the source `name` and record it in `record` (saved); refuse a
/// name in use, a URL another source already has ([`same_url`]: one library is one source on a
/// machine) or a repository whose `main` has no `library.toml`.
pub fn add(record: &mut Sources, name: &str, url: &str) -> Result<(), Failure> {
    if !library::valid_name(name) {
        return Err(Failure::new(format!(
            "{name} is not a valid source name: lowercase letters, digits and single hyphens, 2-{} characters",
            library::MAX_NAME
        )));
    }
    if let Some(existing) = record.source.get(name) {
        return Err(Failure::new(format!(
            "a source named {name} is already recorded ({}); remove it first or pick another name",
            existing.url
        )));
    }
    if let Some(other) = record.with_url(url) {
        return Err(Failure::new(format!(
            "{url} is already the source {other}; use that name"
        )));
    }
    let clone = clone_dir(name)?;
    if clone.exists() {
        return Err(Failure::new(format!(
            "{} already exists but no source {name} is recorded; move it away first",
            clone.display()
        )));
    }
    let parent = clones_dir()?;
    std::fs::create_dir_all(&parent)
        .map_err(|e| Failure::new(format!("cannot create {}: {e}", parent.display())))?;

    // Clone beside its final place and move it there only once it is a library; dropping the
    // staging directory cleans up whatever failed on the way.
    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}.adding"))
        .tempdir_in(&parent)
        .map_err(|e| Failure::new(format!("cannot stage in {}: {e}", parent.display())))?;
    let into = staging.path().join(name);
    git(
        None,
        &[
            "clone".as_ref(),
            "--quiet".as_ref(),
            "--branch".as_ref(),
            MAIN.as_ref(),
            "--".as_ref(),
            url.as_ref(),
            into.as_os_str(),
        ],
    )?;
    if !into.join("library.toml").is_file() {
        return Err(Failure::new(format!(
            "{url} is not a library: its {MAIN} has no library.toml"
        )));
    }
    std::fs::rename(&into, &clone)
        .map_err(|e| Failure::new(format!("cannot move the clone to {}: {e}", clone.display())))?;

    record.source.insert(
        name.to_owned(),
        Entry {
            url: url.to_owned(),
        },
    );
    if let Err(e) = record.save() {
        let _ = std::fs::remove_dir_all(&clone);
        return Err(e);
    }
    Ok(())
}

/// Delete the source `name`'s clone and forget it in `record` (saved): the clone's path. Whether
/// an install still records the source is the caller's to refuse.
pub fn remove(record: &mut Sources, name: &str) -> Result<PathBuf, Failure> {
    record.get(name)?;
    let clone = clone_dir(name)?;
    if clone.exists() {
        std::fs::remove_dir_all(&clone)
            .map_err(|e| Failure::new(format!("cannot delete {}: {e}", clone.display())))?;
    }
    record.source.remove(name);
    record.save()?;
    Ok(clone)
}

/// Fetch the source `name`'s origin and fast-forward its clone's local `main` to it; a `main` that
/// has moved apart from origin's is refused, never forced. Its `main` before (if it had one) and
/// after.
pub fn fast_forward(name: &str) -> Result<(Option<String>, String), Failure> {
    let clone = clone_dir(name)?;
    if !clone.join(".git").exists() {
        return Err(Failure::new(format!(
            "its clone {} is missing; remove the source and add it again",
            clone.display()
        )));
    }
    let from = main_commit(&clone);
    let dir = Some(clone.as_path());
    let on_main = git(dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .is_ok_and(|branch| branch == MAIN);
    if on_main {
        git(dir, &["fetch", "--quiet", "origin"])?;
        git(
            dir,
            &[
                "merge",
                "--ff-only",
                "--quiet",
                &format!("refs/remotes/origin/{MAIN}"),
            ],
        )?;
    } else {
        // Off main (a branch being distilled), git refuses a non-fast-forward without `+`.
        git(
            dir,
            &[
                "fetch",
                "--quiet",
                "origin",
                &format!("refs/heads/{MAIN}:refs/heads/{MAIN}"),
            ],
        )?;
    }
    let to = main_commit(&clone)
        .ok_or_else(|| Failure::new(format!("its clone has no {MAIN} after fetching")))?;
    Ok((from, to))
}

/// Run git with `args` (in `dir` when given); its stdout, trimmed, or a failure carrying its stderr.
pub fn git<S: AsRef<OsStr>>(dir: Option<&Path>, args: &[S]) -> Result<String, Failure> {
    let mut cmd = Command::new("git");
    if let Some(dir) = dir {
        cmd.arg("-C").arg(dir);
    }
    cmd.args(args).stdin(Stdio::null());
    let shown = || {
        args.iter()
            .map(|a| a.as_ref().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let out = cmd
        .output()
        .map_err(|e| Failure::new(format!("cannot run git: {e}")))?;
    if !out.status.success() {
        return Err(Failure::new(format!(
            "git {} failed: {}",
            shown(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The full SHA of the clone's local `main`, if it has one.
pub fn main_commit(clone: &Path) -> Option<String> {
    commit(clone, MAIN)
}

/// The full SHA of the commit `rev` names in `clone`, if it names one.
pub fn commit(clone: &Path, rev: &str) -> Option<String> {
    git(
        Some(clone),
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{rev}^{{commit}}"),
        ],
    )
    .ok()
}

/// The names of the roles of `clone` at the commit `sha`, sorted.
pub fn roles_at(clone: &Path, sha: &str) -> Vec<String> {
    let Ok(listing) = git(
        Some(clone),
        &["ls-tree", "-d", "--name-only", &format!("{sha}:roles")],
    ) else {
        return Vec::new();
    };
    let mut names: Vec<String> = listing
        .lines()
        .filter(|n| !n.starts_with('.'))
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// The text of the `role.toml` or `tool.toml` of the `kind` named `name` at the commit `sha` of
/// `clone`, if it is a file there.
pub fn toml_at(clone: &Path, sha: &str, kind: Kind, name: &str) -> Option<String> {
    git(
        Some(clone),
        &["show", &format!("{sha}:{}", kind.toml(name))],
    )
    .ok()
}

/// What a library holds that an address names: a role (`roles/<name>`) or a tool (`tools/<name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Role,
    Tool,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Kind::Role => "role",
            Kind::Tool => "tool",
        }
    }

    /// Where the `kind` named `name` lives in a library: `roles/<name>` or `tools/<name>`.
    fn dir(self, name: &str) -> String {
        format!("{}s/{name}", self.noun())
    }

    /// Its `role.toml` or `tool.toml`, as a path in the library.
    pub fn toml(self, name: &str) -> String {
        format!("{}/{}.toml", self.dir(name), self.noun())
    }
}

/// A role or tool found in a source at a commit.
#[derive(Debug)]
pub struct Found {
    pub source: String,
    /// The role's or tool's name.
    pub name: String,
    /// The full SHA it was read at.
    pub rev: String,
}

impl Found {
    pub fn qualified(&self) -> String {
        format!("{}/{}", self.source, self.name)
    }
}

/// Resolve a role address: `<source>/<role>`, or `<role>` when exactly one source has it at
/// `rev` (default: each source's local `main`). An ambiguous bare name is refused, listing the
/// addresses that would work.
pub fn resolve(sources: &Sources, address: &str, rev: Option<&str>) -> Result<Found, Failure> {
    resolve_kind(sources, Kind::Role, address, rev)
}

/// Resolve an address of `kind` as [`resolve`] does a role's: `tools/<tool>` is addressed as
/// `<tool>` or `<source>/<tool>`, by the same rule.
pub fn resolve_kind(
    sources: &Sources,
    kind: Kind,
    address: &str,
    rev: Option<&str>,
) -> Result<Found, Failure> {
    let noun = kind.noun();
    // A rev is any name git resolves to a commit in the clone; what is answered is its full SHA.
    let wanted = rev.unwrap_or(MAIN);
    let has = |source: &str, sha: String, name: &str| -> Result<Option<Found>, Failure> {
        let clone = clone_dir(source)?;
        let has = library::valid_name(name)
            && git(
                Some(&clone),
                &["cat-file", "-t", &format!("{sha}:{}", kind.dir(name))],
            )
            .is_ok_and(|t| t == "tree");
        Ok(has.then(|| Found {
            source: source.to_owned(),
            name: name.to_owned(),
            rev: sha,
        }))
    };
    let unresolved = |sources: &str| {
        Failure::new(format!(
            "rev {wanted} names no commit in {sources}; name a SHA, branch or tag its clone has \
             (`rolesmith source update` fetches its main)"
        ))
    };
    let at_what = match rev {
        None => format!("on {MAIN}"),
        Some(r) => format!("at {r}"),
    };

    if let Some((source, role)) = address.split_once('/') {
        sources.get(source)?;
        let Some(sha) = commit(&clone_dir(source)?, wanted) else {
            return Err(unresolved(&format!("source {source}")));
        };
        return has(source, sha, role)?.ok_or_else(|| {
            Failure::new(format!("source {source} has no {noun} {role} {at_what}"))
        });
    }

    let mut found = Vec::new();
    let mut resolved_anywhere = false;
    for source in sources.source.keys() {
        let Some(sha) = commit(&clone_dir(source)?, wanted) else {
            continue;
        };
        resolved_anywhere = true;
        if let Some(f) = has(source, sha, address)? {
            found.push(f);
        }
    }
    if rev.is_some() && !resolved_anywhere && !sources.source.is_empty() {
        return Err(unresolved(&format!(
            "any source's clone ({})",
            sources.names_or_none()
        )));
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 if sources.source.is_empty() => Err(Failure::new(format!(
            "no {noun} {address}: no sources ({})",
            sources.names_or_none()
        ))),
        0 => Err(Failure::new(format!(
            "no source has a {noun} {address} {at_what}"
        ))),
        _ => Err(Failure::new(format!(
            "{noun} {address} is in more than one source; name one of: {}",
            found
                .iter()
                .map(Found::qualified)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Write the tree of the commit `rev` of the repository `repo` into the existing directory `into`.
pub fn extract(repo: &Path, rev: &str, into: &Path) -> Result<(), Failure> {
    let archive = into.join(".tree.tar");
    git(
        Some(repo),
        &[
            OsStr::new("archive"),
            OsStr::new("--format=tar"),
            OsStr::new("-o"),
            archive.as_os_str(),
            OsStr::new(rev),
        ],
    )?;
    let out = Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(into)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Failure::new(format!("cannot run tar: {e}")))?;
    let _ = std::fs::remove_file(&archive);
    if !out.status.success() {
        return Err(Failure::new(format!(
            "cannot extract {} at {rev}: {}",
            repo.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// The library of `found`'s source as it was at `found.rev`, read and checked with only that role.
/// The tree is extracted into a temporary directory that lives as long as the answer.
pub fn read_role(found: &Found) -> Result<(Library, tempfile::TempDir), Failure> {
    let clone = clone_dir(&found.source)?;
    let tree = tempfile::tempdir()
        .map_err(|e| Failure::new(format!("cannot make a temporary directory: {e}")))?;
    extract(&clone, &found.rev, tree.path())?;
    match library::load(tree.path(), Some(&found.name)) {
        Ok(lib) => Ok((lib, tree)),
        Err(problems) => {
            let header = format!(
                "{} at {} has {} problem(s); `rolesmith check` in the library says the same:",
                found.qualified(),
                found.rev,
                problems.len()
            );
            Err(Failure::listing(
                header,
                "problems",
                &problems,
                Problem::to_json,
            ))
        }
    }
}
