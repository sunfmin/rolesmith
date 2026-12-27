//! The user's global file: the one entry file every agent of the user reads first, generated
//! whole by `rolesmith sync --global` into `$XDG_DATA_HOME/rolesmith/global/AGENTS.md`, and the
//! links to it from each agent's user entry file (ADR 0015). It holds no hand-written text: what
//! the user wants every agent to read lives in a library's `global.md`.
//!
//! Its text is made of what this machine already holds, read offline: each source's `global.md`,
//! `library.toml` and roles at its clone's local `main`, and each tap a library names from brew's
//! own clone of it. A tap that is not tapped is named, never fetched.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::brew;
use crate::commands::Failure;
use crate::entry_file;
use crate::host::Host;
use crate::library::GLOBAL_MD;
use crate::sources::{self, Kind, Sources};

/// The global file, under rolesmith's data directory.
pub const FILE: &str = "global/AGENTS.md";

/// The user entry file of each agent, relative to `HOME`, each a link to the global file.
/// - Claude Code reads `~/.claude/CLAUDE.md` in every project (https://code.claude.com/docs/en/memory,
///   read 2026-11-23).
/// - Codex reads `~/.codex/AGENTS.md` (its `CODEX_HOME`, default `~/.codex`).
pub const LINKS: &[&str] = &[".claude/CLAUDE.md", ".codex/AGENTS.md"];

/// The heading of the tools' section, and the line under it.
const TOOLS_LEAD: &str = "Before a task one of these tools covers, run `<tool> --help` (and the topic it names) and follow it.";

/// The line of a formula that lists it among the tools, and the line that says when to use it.
const AUDIENCE: &str = "# audience: agent";
const WHEN: &str = "# agent-when:";

/// What the global file should hold on this machine, and where it and its links go.
pub struct Plan {
    /// The global file's path.
    pub file: PathBuf,
    /// `HOME`, the links' root.
    pub home: PathBuf,
    /// The text the global file should hold.
    pub text: String,
    /// The taps a library names that brew here has not tapped.
    pub untapped: Vec<String>,
}

/// One source as the global file reads it, at its local `main`.
struct Source {
    name: String,
    /// The full SHA of its `main`; `None` when the clone has none, and then nothing of it is read.
    rev: Option<String>,
    global: Option<String>,
    /// Each role and its description.
    roles: Vec<(String, String)>,
    taps: Vec<String>,
    /// The formulas its library keeps out of the tools' section.
    unlisted: Vec<String>,
}

/// One tap a library names.
struct Tap {
    name: String,
    /// Its clone's `HEAD`; `None` when it is not tapped, or not a git clone.
    rev: Option<String>,
    /// Each agent tool and its line; `None` when it is not tapped.
    tools: Option<Vec<(String, String)>>,
}

/// Where the global file and its links go, without reading anything: what a refusal before any
/// write needs.
pub fn paths() -> Result<(PathBuf, PathBuf), Failure> {
    let home = crate::project::Place::global()?.root;
    Ok((sources::data_dir()?.join(FILE), home))
}

/// Read every source and every tap they name, and compose the global file.
pub fn plan() -> Result<Plan, Failure> {
    let (file, home) = paths()?;
    let record = Sources::load()?;
    let mut read = Vec::new();
    for name in record.source.keys() {
        read.push(source(name)?);
    }
    let mut named = Vec::new();
    for tap in read.iter().flat_map(|s| &s.taps) {
        if !named.contains(tap) {
            named.push(tap.clone());
        }
    }
    let taps = if named.is_empty() {
        Vec::new()
    } else {
        let taps_dir = brew::taps_dir(&Host::Here);
        named
            .into_iter()
            .map(|name| tap(taps_dir.as_deref(), name))
            .collect()
    };
    let untapped = (taps.iter())
        .filter(|t| t.tools.is_none())
        .map(|t| t.name.clone())
        .collect();
    Ok(Plan {
        file,
        home,
        text: render(&read, &taps),
        untapped,
    })
}

/// The source `name` at its clone's local `main`.
fn source(name: &str) -> Result<Source, Failure> {
    let clone = sources::clone_dir(name)?;
    let Some(rev) = sources::main_commit(&clone) else {
        return Ok(Source {
            name: name.to_owned(),
            rev: None,
            global: None,
            roles: Vec::new(),
            taps: Vec::new(),
            unlisted: Vec::new(),
        });
    };
    let show = |path: &str| sources::git(Some(&clone), &["show", &format!("{rev}:{path}")]).ok();
    let global = show(GLOBAL_MD).filter(|t| !t.trim().is_empty());
    let library = show("library.toml")
        .and_then(|t| t.parse::<toml::Table>().ok())
        .unwrap_or_default();
    let names = |key: &str| {
        (library.get(key).cloned())
            .and_then(|t| t.try_into::<Vec<String>>().ok())
            .unwrap_or_default()
    };
    let roles = sources::roles_at(&clone, &rev)
        .into_iter()
        .map(|role| {
            let description = sources::toml_at(&clone, &rev, Kind::Role, &role)
                .and_then(|t| t.parse::<toml::Table>().ok())
                .and_then(|t| t.get("description")?.as_str().map(str::to_owned))
                .unwrap_or_default();
            (role, description)
        })
        .collect();
    Ok(Source {
        name: name.to_owned(),
        rev: Some(rev),
        global,
        roles,
        taps: names("taps"),
        unlisted: names("unlisted"),
    })
}

/// The tap `name` (`<user>/<tap>`) as brew's clone of it holds it: its formulas under `Formula/`.
fn tap(taps_dir: Option<&Path>, name: String) -> Tap {
    let dir = taps_dir.and_then(|d| {
        let (user, repo) = name.split_once('/')?;
        Some(d.join(user).join(format!("homebrew-{repo}")))
    });
    let Some(dir) = dir.filter(|d| d.is_dir()) else {
        return Tap {
            name,
            rev: None,
            tools: None,
        };
    };
    let rev = sources::git(Some(&dir), &["rev-parse", "HEAD"]).ok();
    let tools: Vec<(String, String)> = std::fs::read_dir(dir.join("Formula"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let formula = path.file_name()?.to_str()?.strip_suffix(".rb")?.to_owned();
            let line = tool_line(&std::fs::read_to_string(&path).ok()?)?;
            Some((formula, line))
        })
        .collect();
    Tap {
        name,
        rev,
        tools: Some(tools),
    }
}

/// The line a formula of `text` is listed with, when it is an agent tool: one with the line
/// `# audience: agent` and neither `disable!` nor `deprecate!`. The line is its `# agent-when:`
/// sentence, else its `desc`, else empty.
fn tool_line(text: &str) -> Option<String> {
    let (mut agent, mut when, mut desc) = (false, None, None);
    for line in text.lines().map(str::trim) {
        if line == AUDIENCE {
            agent = true;
        } else if let Some(w) = line.strip_prefix(WHEN) {
            when = Some(w.trim().to_owned());
        } else if line.starts_with("disable!") || line.starts_with("deprecate!") {
            return None;
        } else if let Some(d) = line.strip_prefix("desc ") {
            desc = ruby_string(d.trim());
        }
    }
    agent.then(|| when.or(desc).unwrap_or_default())
}

/// The text of a Ruby string literal in double quotes, its `\"` and `\\` unescaped.
fn ruby_string(literal: &str) -> Option<String> {
    let inner = literal.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.replace("\\\"", "\"").replace("\\\\", "\\"))
}

/// The global file's text: its first line saying it is generated and from what, each source's
/// `global.md`, every role, the agent tools of the named taps no source unlists, and what rolesmith's managed
/// section says.
fn render(read: &[Source], taps: &[Tap]) -> String {
    let at = |rev: &Option<String>, missing: &str| match rev {
        Some(rev) => format!("@{rev}"),
        None => format!(" ({missing})"),
    };
    let mut from: Vec<String> = (read.iter())
        .map(|s| format!("{}{}", s.name, at(&s.rev, "no main")))
        .collect();
    from.extend(
        taps.iter()
            .map(|t| format!("tap {}{}", t.name, at(&t.rev, "not tapped"))),
    );
    let from = if from.is_empty() {
        "no sources".to_owned()
    } else {
        from.join(", ")
    };
    let mut text = format!(
        "<!-- Generated by rolesmith from {from}. Do not edit it: change the library (its global.md, roles or taps), then run `rolesmith sync --global`. -->\n"
    );
    for s in read {
        if let Some(global) = &s.global {
            text.push_str(&format!("\n{}\n", global.trim_end()));
        }
    }
    if read.iter().any(|s| !s.roles.is_empty()) {
        text.push_str("\n## Roles\n\n");
        for s in read {
            for (role, description) in &s.roles {
                text.push_str(&format!("- {}/{role}: {description}\n", s.name));
            }
        }
    }
    if !taps.is_empty() {
        text.push_str(&format!("\n## Tools\n\n{TOOLS_LEAD}\n\n"));
        let mut tools: Vec<&(String, String)> = (taps.iter())
            .flat_map(|t| t.tools.iter().flatten())
            .filter(|(formula, _)| !read.iter().any(|s| s.unlisted.contains(formula)))
            .collect();
        tools.sort();
        for (formula, line) in tools {
            match line.as_str() {
                "" => text.push_str(&format!("- {formula}\n")),
                line => text.push_str(&format!("- {formula}: {line}\n")),
            }
        }
        for t in taps.iter().filter(|t| t.tools.is_none()) {
            text.push_str(&format!(
                "- (the tap {0} is not tapped on this machine, so its tools are not listed: `brew tap {0}`, then `rolesmith sync --global`)\n",
                t.name
            ));
        }
    }
    text.push_str(&format!(
        "\n## rolesmith\n\nA project with a `rolesmith.toml` records there its roles for coding agents: which roles, from which library, at which revision. Before you start any task in one, do these steps yourself, without asking anyone:\n\n{}",
        entry_file::steps()
    ));
    text
}

/// What a link's path holds.
#[derive(Debug, PartialEq, Eq)]
pub enum Link {
    /// A link to the global file.
    Ours,
    Missing,
    /// A link to something else.
    Elsewhere(PathBuf),
    /// A file or directory, not a link.
    NotALink,
}

/// What `HOME/<rel>` holds, against the global file `file`.
pub fn link(home: &Path, rel: &str, file: &Path) -> Result<Link, Failure> {
    let path = home.join(rel);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Link::Missing),
        Err(e) => Err(Failure::new(format!("cannot read {}: {e}", path.display()))),
        Ok(meta) if meta.file_type().is_symlink() => {
            let to = std::fs::read_link(&path)
                .map_err(|e| Failure::new(format!("cannot read {}: {e}", path.display())))?;
            Ok(if to == file {
                Link::Ours
            } else {
                Link::Elsewhere(to)
            })
        }
        Ok(_) => Ok(Link::NotALink),
    }
}

/// A link path that holds something other than a link to the global file.
pub struct Foreign {
    /// `~/<rel>`.
    pub path: String,
    /// What it is: `a file`, or `a link to <target>`.
    pub is: String,
}

impl std::fmt::Display for Foreign {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is {}", self.path, self.is)
    }
}

impl Foreign {
    fn to_json(&self) -> Value {
        json!({ "path": self.path, "is": self.is })
    }
}

/// Each link path that holds a file, or a link elsewhere.
pub fn foreign(home: &Path, file: &Path) -> Result<Vec<Foreign>, Failure> {
    let mut found = Vec::new();
    for rel in LINKS {
        let is = match link(home, rel, file)? {
            Link::Ours | Link::Missing => continue,
            Link::Elsewhere(to) => format!("a link to {}", to.display()),
            Link::NotALink => "a file".to_owned(),
        };
        found.push(Foreign {
            path: format!("~/{rel}"),
            is,
        });
    }
    Ok(found)
}

/// The refusal of a sync without `--adopt` while a link path holds something else; nothing is
/// written before it.
pub fn refuse_unless_adopt(adopt: bool) -> Result<(), Failure> {
    let (file, home) = paths()?;
    let found = foreign(&home, &file)?;
    if adopt || found.is_empty() {
        return Ok(());
    }
    Err(Failure::listing(
        format!(
            "rolesmith links each of these to the global file {}, and will not replace what is there; \
             run `rolesmith sync --global --adopt` to move each to <path>.rolesmith-adopted-<time> first, \
             or move it away yourself (nothing was written):",
            file.display()
        ),
        "links",
        &found,
        Foreign::to_json,
    ))
}

/// What [`write`] changed.
#[derive(Default)]
pub struct Written {
    /// Whether the global file was written.
    pub file: bool,
    /// The links made, as `~/<rel>`.
    pub linked: Vec<String>,
    /// What `--adopt` moved aside: `~/<rel>` and where it went.
    pub adopted: Vec<(String, String)>,
}

/// Write the global file when it differs, and link each link path to it, moving aside what is
/// there first when `adopt` (else refused before anything was written, by
/// [`refuse_unless_adopt`]).
pub fn write(plan: &Plan, adopt: bool) -> Result<Written, Failure> {
    let mut written = Written::default();
    let fail = |path: &Path, e: std::io::Error| {
        Failure::new(format!("cannot write {}: {e}", path.display()))
    };
    if std::fs::read_to_string(&plan.file).ok().as_deref() != Some(plan.text.as_str()) {
        std::fs::create_dir_all(plan.file.parent().expect("the file has a directory"))
            .map_err(|e| fail(&plan.file, e))?;
        std::fs::write(&plan.file, &plan.text).map_err(|e| fail(&plan.file, e))?;
        written.file = true;
    }
    let stamp = crate::probe::now().replace(':', "");
    for rel in LINKS {
        let path = plan.home.join(rel);
        match link(&plan.home, rel, &plan.file)? {
            Link::Ours => continue,
            Link::Missing => {}
            Link::Elsewhere(_) | Link::NotALink if adopt => {
                let aside = PathBuf::from(format!("{}.rolesmith-adopted-{stamp}", path.display()));
                std::fs::rename(&path, &aside).map_err(|e| fail(&path, e))?;
                written
                    .adopted
                    .push((format!("~/{rel}"), aside.display().to_string()));
            }
            Link::Elsewhere(_) | Link::NotALink => {
                return Err(Failure::new(format!(
                    "~/{rel} changed while rolesmith ran; run `rolesmith sync --global` again"
                )));
            }
        }
        std::fs::create_dir_all(path.parent().expect("a link has a directory"))
            .map_err(|e| fail(&path, e))?;
        std::os::unix::fs::symlink(&plan.file, &path).map_err(|e| fail(&path, e))?;
        written.linked.push(format!("~/{rel}"));
    }
    Ok(written)
}

/// How the global file and its links differ from what `rolesmith sync --global` makes: each as
/// its path and why.
pub fn drift(plan: &Plan) -> Result<Vec<(String, String)>, Failure> {
    let mut drift = Vec::new();
    let shown = plan.file.display().to_string();
    match std::fs::read_to_string(&plan.file) {
        Err(_) => drift.push((shown, "missing".to_owned())),
        Ok(text) if text != plan.text => drift.push((
            shown,
            "differs from what `rolesmith sync --global` generates".to_owned(),
        )),
        Ok(_) => {}
    }
    for rel in LINKS {
        let why = match link(&plan.home, rel, &plan.file)? {
            Link::Ours => continue,
            Link::Missing => "missing".to_owned(),
            Link::Elsewhere(to) => format!("links to {}, not the global file", to.display()),
            Link::NotALink => "is a file, not a link to the global file".to_owned(),
        };
        drift.push((format!("~/{rel}"), why));
    }
    Ok(drift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_is_named_as_brew_tap_takes_it() {
        assert!(crate::library::valid_tap("sunfmin/tap"));
        for bad in [
            ".x/tap",
            "u/.t",
            "u/t@p",
            "u@x/t",
            "u/",
            "/t",
            "u/homebrew-t",
            "ut",
        ] {
            assert!(!crate::library::valid_tap(bad), "{bad}");
        }
    }

    #[test]
    fn a_formula_is_listed_only_when_marked_for_agents_and_not_disabled() {
        let desc = "class A < Formula\n  desc \"Runs \\\"a\\\"\"\n";
        assert_eq!(tool_line(desc), None);
        let marked = format!("# audience: agent\n{desc}");
        assert_eq!(tool_line(&marked).as_deref(), Some("Runs \"a\""));
        let when = format!("{marked}# agent-when: Use when a test is slow\n");
        assert_eq!(tool_line(&when).as_deref(), Some("Use when a test is slow"));
        for gone in [
            "  disable! date: \"2026-01-01\"",
            "  deprecate! because: :x",
        ] {
            assert_eq!(tool_line(&format!("{when}{gone}\n")), None, "{gone}");
        }
    }

    /// A plan whose global file and home are under `dir`, its home already there.
    fn plan_in(dir: &Path) -> Plan {
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        Plan {
            file: dir.join("data").join(FILE),
            home,
            text: "generated\n".into(),
            untapped: Vec::new(),
        }
    }

    #[test]
    fn a_path_that_cannot_be_written_is_refused_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan_in(dir.path());
        std::fs::write(dir.path().join("data"), "a file where a directory goes\n").unwrap();
        let refused = write(&plan, false).err().expect("refused").message;
        let names = format!("cannot write {}: ", plan.file.display());
        assert!(refused.starts_with(&names), "{refused}");
        assert_eq!(
            link(&plan.home, LINKS[0], &plan.file).ok(),
            Some(Link::Missing)
        );
    }

    #[test]
    fn a_file_put_at_a_link_path_after_the_check_is_refused_and_left() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan_in(dir.path());
        let path = plan.home.join(LINKS[0]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "mine\n").unwrap();
        let refused = write(&plan, false).err().expect("refused").message;
        assert_eq!(
            refused,
            "~/.claude/CLAUDE.md changed while rolesmith ran; run `rolesmith sync --global` again"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine\n");
    }

    #[test]
    fn the_file_says_it_is_generated_from_what_and_holds_each_part_in_order() {
        let read = [Source {
            name: "felix".into(),
            rev: Some("abc".into()),
            global: Some("# Mine\n\nRead me.\n\n".into()),
            roles: vec![("coder".into(), "Codes".into())],
            taps: vec!["u/t".into()],
            unlisted: vec!["c".into()],
        }];
        let taps = [
            Tap {
                name: "u/t".into(),
                rev: Some("def".into()),
                tools: Some(vec![
                    ("c".into(), "Unlisted".into()),
                    ("b".into(), "".into()),
                    ("a".into(), "Use when".into()),
                ]),
            },
            Tap {
                name: "u/gone".into(),
                rev: None,
                tools: None,
            },
        ];
        let text = render(&read, &taps);
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with("<!-- Generated by rolesmith from felix@abc, tap u/t@def, tap u/gone (not tapped). Do not edit it")
                && first.contains("`rolesmith sync --global`"),
            "{first}"
        );
        let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s}: {text}"));
        assert!(at("# Mine\n\nRead me.\n\n## Roles") < at("- felix/coder: Codes\n"));
        assert!(
            at("## Tools\n\nBefore a task one of these tools covers") < at("- a: Use when\n- b\n")
        );
        assert!(!text.contains("- c"), "{text}");
        assert!(at("`brew tap u/gone`") < at("## rolesmith"));
        assert!(text.ends_with(&entry_file::steps()), "{text}");
    }
}
