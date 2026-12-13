//! Installing a tool by its pinned method into the user's own prefix (ADR 0005):
//! `brew`, at a pinned version or following its formula's stable one, or a `script` run with
//! `sh -c`, on the host asked for. Everything runs as the user: never `sudo` (`rolesmith check`
//! refuses a script that names it), never a system directory. A tool whose check passes is left
//! alone; one that is installed must pass it after. Tools are installed in order, and the first
//! refusal names what was installed before it.

use serde_json::{Value, json};

use crate::brew;
use crate::commands::Failure;
use crate::host::Host;
use crate::library::{Method, STABLE, ToolToml};
use crate::machine;
use crate::needs::Needs;

/// What installing one tool did.
pub struct Done {
    name: String,
    /// How it was installed, or `None` when its check already passed.
    installed: Option<Installed>,
}

/// What an install did, by its method.
enum Installed {
    /// The formula brew installed.
    Brew(String),
    /// The tool's script ran.
    Script,
}

impl Done {
    /// The tool as `--json` lists it: its name, how it was installed and the formula brew
    /// installed.
    pub fn json(&self) -> Value {
        let (method, formula) = match &self.installed {
            None => (None, None),
            Some(Installed::Brew(formula)) => (Some("brew"), Some(formula)),
            Some(Installed::Script) => (Some("script"), None),
        };
        json!({ "name": self.name, "method": method, "formula": formula })
    }

    /// The tool's line in the human answer: what was installed, or that it was left alone.
    pub fn line(&self) -> String {
        match self.what() {
            Some(what) => format!("- {}: installed {what}\n", self.name),
            None => format!("- {}: its check passes, left alone\n", self.name),
        }
    }

    /// What was installed, as a refusal or the human answer names it: the formula brew
    /// installed, or the tool by its script; `None` when it was left alone.
    fn what(&self) -> Option<String> {
        match self.installed.as_ref()? {
            Installed::Brew(formula) => Some(formula.clone()),
            Installed::Script => Some(format!("{} by its script", self.name)),
        }
    }
}

/// Install each tool in order, as [`install`] does one; the first refusal stops it and says what
/// was installed before it.
pub fn each<'a>(
    host: &Host,
    tools: impl Iterator<Item = (&'a str, &'a ToolToml)>,
) -> Result<Vec<Done>, Failure> {
    let mut done: Vec<Done> = Vec::new();
    for (name, toml) in tools {
        match install(host, name, toml) {
            Ok(d) => done.push(d),
            Err(mut f) => {
                let installed: Vec<String> = done.iter().filter_map(Done::what).collect();
                if !installed.is_empty() {
                    f.message
                        .push_str(&format!("; installed before it: {}", installed.join(", ")));
                }
                return Err(f);
            }
        }
    }
    Ok(done)
}

/// How many lines of a failed script's stderr a refusal carries.
const STDERR_TAIL: usize = 10;

/// The formula that installs `formula` at `version`: `<formula>@<version>` where brew offers it,
/// else `<formula>` when the version brew offers is the pinned one. Anything else is refused
/// before anything is installed.
fn pinned_formula(host: &Host, formula: &str, version: &str) -> Result<String, Failure> {
    let versioned = format!("{formula}@{version}");
    if brew::run(host, &["info", "--json=v2", &versioned])?
        .status
        .success()
    {
        return Ok(versioned);
    }
    match brew::info(host, formula)?.stable {
        Some(offered) if offered == version => Ok(formula.to_owned()),
        offered => Err(Failure::new(format!(
            "brew{} offers {formula} {}, not the pinned {version}, and no {versioned}; nothing installed",
            host.on(),
            offered.as_deref().unwrap_or("at no stable version")
        ))),
    }
}

/// Install the tool `name` unless its check passes, and answer what was done.
fn install(host: &Host, name: &str, tool: &ToolToml) -> Result<Done, Failure> {
    let done = |installed| Done {
        name: name.to_owned(),
        installed,
    };
    if machine::check_tool(host, tool)?.passes {
        return Ok(done(None));
    }
    let (method, version) = tool.install.pinned().map_err(|(_, reason)| {
        Failure::new(format!("tool {name} cannot be installed: {reason}"))
    })?;
    match method {
        Method::Brew(formula) => {
            let (verb, target) = if version == STABLE {
                // Installed but older than stable: upgraded; not installed: installed.
                let installed = !brew::info(host, formula)?.installed.is_empty();
                let verb = if installed { "upgrade" } else { "install" };
                (verb, formula.to_owned())
            } else {
                ("install", pinned_formula(host, formula, version)?)
            };
            if let Err(mut f) = brew::change(host, verb, &target) {
                // Whether the tool is still runnable after brew failed and was relinked.
                let after = machine::check_tool(host, tool)?;
                f.message.push_str(&format!(
                    "; tool {name}'s check `{}` {}",
                    tool.check, after.reason
                ));
                return Err(f);
            }
            let after = machine::check_tool(host, tool)?;
            if !after.passes {
                return Err(Failure::new(format!(
                    "installed {target}{}, but tool {name}'s check `{}` {}",
                    host.on(),
                    tool.check,
                    after.reason
                )));
            }
            Ok(done(Some(Installed::Brew(target))))
        }
        Method::Script(script) => {
            let out = host.sh(script)?;
            let after = machine::check_tool(host, tool)?;
            if out.status.success() && after.passes {
                return Ok(done(Some(Installed::Script)));
            }
            let exits = match out.status.code() {
                Some(code) => format!("exits {code}"),
                None => "is killed by a signal".to_owned(),
            };
            Err(Failure::new(format!(
                "ran tool {name}'s script{}, which {exits}, and its check `{}` {}; {}",
                host.on(),
                tool.check,
                after.reason,
                stderr_tail(&out.stderr)
            )))
        }
    }
}

/// The last lines of a script's stderr, as a refusal says them.
fn stderr_tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.is_empty() {
        return "the script's stderr is empty".to_owned();
    }
    let tail = &lines[lines.len().saturating_sub(STDERR_TAIL)..];
    format!("the script's stderr ends:\n{}", tail.join("\n"))
}

/// Install each program of `needs` as [`each`] does, and answer each as `--json` lists it, with
/// `from`, the roles that name it, and the human lines.
pub fn programs(host: &Host, needs: &Needs) -> Result<(Vec<Value>, String), Failure> {
    let done = each(
        host,
        needs.programs.iter().map(|p| (p.name.as_str(), &p.toml)),
    )?;
    let tools = done
        .iter()
        .zip(&needs.programs)
        .map(|(d, p)| {
            let mut doc = d.json();
            doc["from"] = json!(p.from);
            doc
        })
        .collect();
    Ok((tools, done.iter().map(Done::line).collect()))
}
