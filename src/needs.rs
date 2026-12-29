//! What roles need of a machine: the tool of each program they name and the
//! optokens Secret of each service and credential they read, each once, with the roles that need it.
//! `doctor` checks it, `tool install` installs it and `env` reads its credentials, for one role or
//! for every role a project records, always with the roles they require.

use std::path::{Path, PathBuf};

use crate::commands::Failure;
use crate::library::{Library, Role, ToolToml};
use crate::project::{self, Place, RECORD};
use crate::sources::{self, Found};

/// What a set of roles needs, in the order first reached.
#[derive(Default)]
pub struct Needs {
    pub programs: Vec<Program>,
    pub entries: Vec<Entry>,
}

/// A program's tool. Two roles name the same one when it is the same tool of the same source with
/// the same tool.toml; a tool pinned differently at another rev is another one.
pub struct Program {
    pub name: String,
    pub source: String,
    pub toml: ToolToml,
    /// The roles that name it, as `<source>/<role>`.
    pub from: Vec<String>,
}

/// An optokens Secret, with the fields its credentials fill variables from.
pub struct Entry {
    pub name: String,
    pub fields: Vec<String>,
    /// The variables its credentials export, which a command this host maps it to must print.
    pub variables: Vec<String>,
    /// The roles that read it, as `<source>/<role>`.
    pub from: Vec<String>,
}

impl Needs {
    /// Add what `role` of `lib`, read from `source`, needs: its services, then each program's tool
    /// and that tool's credential.
    fn add(&mut self, source: &str, lib: &Library, role: &Role) {
        let from = format!("{source}/{}", role.name);
        for service in &role.toml.services {
            self.entry(service, &[], &[], &from);
        }
        for name in &role.toml.programs {
            let tool = lib
                .tools
                .iter()
                .find(|t| &t.name == name)
                .expect("a checked role has a tool.toml for each program");
            match self
                .programs
                .iter_mut()
                .find(|p| p.source == source && &p.name == name && p.toml == tool.toml)
            {
                Some(p) => push_once(&mut p.from, &from),
                None => self.programs.push(Program {
                    name: name.clone(),
                    source: source.to_owned(),
                    toml: tool.toml.clone(),
                    from: vec![from.clone()],
                }),
            }
            if let Some(cred) = &tool.toml.credential {
                let fields: Vec<String> = cred
                    .env
                    .values()
                    .filter(|f| !f.is_empty())
                    .cloned()
                    .collect();
                let variables: Vec<String> = cred.env.keys().cloned().collect();
                self.entry(&cred.mytokens, &fields, &variables, &from);
            }
        }
    }

    fn entry(&mut self, name: &str, fields: &[String], variables: &[String], from: &str) {
        let at = match self.entries.iter().position(|e| e.name == name) {
            Some(at) => at,
            None => {
                self.entries.push(Entry {
                    name: name.to_owned(),
                    fields: Vec::new(),
                    variables: Vec::new(),
                    from: Vec::new(),
                });
                self.entries.len() - 1
            }
        };
        let entry = &mut self.entries[at];
        push_once(&mut entry.from, from);
        for field in fields {
            push_once(&mut entry.fields, field);
        }
        for variable in variables {
            push_once(&mut entry.variables, variable);
        }
    }
}

fn push_once(list: &mut Vec<String>, item: &str) {
    if !list.iter().any(|x| x == item) {
        list.push(item.to_owned());
    }
}

/// What the project at `dir` needs: every role its `rolesmith.toml` records, at its recorded rev,
/// and every role each requires, at that same rev. Answers the project's root and each role read,
/// each once, in the order first reached. A directory without `rolesmith.toml` is refused.
pub fn of_project(dir: Option<PathBuf>) -> Result<(PathBuf, Vec<Found>, Needs), Failure> {
    let dir = crate::commands::sync::project_dir(dir)?;
    if !Path::new(&dir).join(RECORD).is_file() {
        return Err(Failure::new(format!(
            "{} has no {RECORD}: it records no roles; `rolesmith use <role> --into <target> --project {}` records one",
            dir.display(),
            dir.display()
        )));
    }
    let place = Place::project(dir.clone());
    let record = project::Record::load(&place)?;
    let (read, needs) = of_record(&place, &record)?;
    Ok((dir, read, needs))
}

/// What the roles `record` at `place` records need, each at its recorded rev, with every role
/// each requires at that same rev. Answers each role read, each once, in the order first reached.
pub fn of_record(place: &Place, record: &project::Record) -> Result<(Vec<Found>, Needs), Failure> {
    let located = (record.role.iter()).map(|entry| project::locate(place, entry));
    of_roles(located)
}

/// What the one role `found` needs, with every role it requires at that same rev. Answers each
/// role read, `found` first, then each it requires, once, in the order first reached.
pub fn of_role(found: &Found) -> Result<(Vec<Found>, Needs), Failure> {
    of_roles([Ok(found.clone())])
}

fn of_roles(
    located: impl IntoIterator<Item = Result<Found, Failure>>,
) -> Result<(Vec<Found>, Needs), Failure> {
    let mut read: Vec<Found> = Vec::new();
    let mut needs = Needs::default();
    for found in located {
        let found = found?;
        let (lib, _tree) = sources::read_role(&found)?;
        // Loaded for one role, the library holds it first and then every role it requires.
        for role in &lib.roles {
            if read
                .iter()
                .any(|f| f.source == found.source && f.name == role.name && f.rev == found.rev)
            {
                continue;
            }
            needs.add(&found.source, &lib, role);
            read.push(Found {
                source: found.source.clone(),
                name: role.name.clone(),
                rev: found.rev.clone(),
            });
        }
    }
    Ok((read, needs))
}
