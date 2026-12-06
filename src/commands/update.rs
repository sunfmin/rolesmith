//! `rolesmith update [<role>] [--project <dir> | --global]`: move a project's (or the global
//! installs') roles to their source's `main`, rewrite their `rev` in the record, and sync.

use serde_json::Value;

use super::{Command, Failure, Output, sync};
use crate::project::{self, Record};
use crate::sources::{self, MAIN, Sources};

/// Move recorded roles (default: every role) to their source's local `main`, rewrite their `rev` in the record, and sync.
///
/// It fetches nothing: run `rolesmith source update` first. The roles a role requires move with it. It refuses a role the record does not name, one the record installs only because others require it (update those instead), and a source with no local `main`.
#[derive(clap::Args)]
#[command(verbatim_doc_comment)]
pub struct Args {
    /// Only this role, by its name in rolesmith.toml.
    pub role: Option<String>,

    #[command(flatten)]
    pub place: sync::Where,
}

impl Command for Args {
    const NAME: &'static str = "update";

    fn output_shape() -> Value {
        sync::shape()
    }

    fn run(self) -> Result<Output, Failure> {
        let place = self.place.place()?;
        let mut record = Record::load(&place)?;
        let only = self
            .role
            .as_deref()
            .map(|r| project::named_position(&place, &record, r))
            .transpose()?;
        let known = Sources::load()?;
        for (i, entry) in record.role.iter_mut().enumerate() {
            if only.is_some_and(|o| o != i) {
                continue;
            }
            // The source that serves the record: the one it names, or the one with its url.
            let source = project::serving(&place, &known, entry)?;
            let main = source
                .map(|s| sources::clone_dir(&s))
                .transpose()?
                .and_then(|clone| sources::main_commit(&clone));
            entry.rev = main.ok_or_else(|| {
                Failure::new(format!(
                    "source {} has no {MAIN} on this machine; run `rolesmith sync` or `rolesmith source add`",
                    entry.source
                ))
            })?;
        }
        sync::install(&place, &record)
    }
}
