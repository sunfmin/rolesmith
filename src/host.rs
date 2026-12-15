//! Where a role's programs are checked and installed: this machine, or another one
//! over ssh. This is the one place a shell line is run for a tool, and the only place that builds
//! the `ssh` command line; the other host needs nothing of rolesmith, only `sh`.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::process::{Command, Output, Stdio};
#[cfg(unix)]
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use crate::commands::Failure;

/// ssh's exit code when it could not reach the host, set apart from the command's own.
const SSH_UNREACHABLE: i32 = 255;

/// The host a command checks and installs on.
pub enum Host {
    /// This machine.
    Here,
    /// Another machine, by the name `ssh` takes for it.
    Ssh(String),
}

impl Host {
    /// `--host <name>` given, or this machine.
    pub fn from_arg(name: Option<String>) -> Host {
        name.map_or(Host::Here, Host::Ssh)
    }

    /// The host's name as `--json` answers it: `None` for this machine.
    pub fn name(&self) -> Option<&str> {
        match self {
            Host::Here => None,
            Host::Ssh(name) => Some(name),
        }
    }

    /// What a command line that acts on this host adds: ` --host <name>`, or nothing here.
    pub fn flag(&self) -> String {
        self.name().map_or(String::new(), |name| {
            format!(" --host {}", quote_word(name))
        })
    }

    /// Run `script` with `sh -c` on this host, stdin closed, and answer what it did. On another
    /// host it runs as `ssh -o BatchMode=yes -- <host> sh -c '<script>'`, so ssh never asks for a
    /// password; ssh failing to reach the host is a failure naming it, never the script's answer.
    pub fn sh(&self, script: &str) -> Result<Output, Failure> {
        let out = self
            .command(script)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| self.cannot_run(script, &e))?;
        self.reached(out)
    }

    /// [`Host::sh`], ended once `limit` has passed: then its whole process group (here `sh` and all
    /// it started; on another host, `ssh`) is killed with SIGKILL, and the answer is `None`.
    #[cfg(unix)]
    pub fn sh_within(&self, script: &str, limit: Duration) -> Result<Option<Output>, Failure> {
        let child = self
            .command(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| self.cannot_run(script, &e))?;
        // The group's id is the child's pid (`process_group(0)`); a negative pid names the group.
        let group = -i32::try_from(child.id()).unwrap_or(i32::MAX);
        let (finished, timer) = mpsc::channel::<()>();
        let killer = std::thread::spawn(move || {
            let late = matches!(timer.recv_timeout(limit), Err(RecvTimeoutError::Timeout));
            if late {
                // SAFETY: kill(2) takes no pointers; it signals the group this call started.
                unsafe { libc::kill(group, libc::SIGKILL) };
            }
            late
        });
        let out = child.wait_with_output();
        let _ = finished.send(());
        if killer.join().unwrap_or(true) {
            return Ok(None);
        }
        self.reached(out.map_err(|e| self.cannot_run(script, &e))?)
            .map(Some)
    }

    // Keep both pipes draining while the job is running, even for large tool logs.
    #[cfg(windows)]
    pub fn sh_within(&self, script: &str, limit: Duration) -> Result<Option<Output>, Failure> {
        use command_group::CommandGroup;
        use std::io::Read;
        use std::time::Instant;

        fn drain(
            mut pipe: impl Read + Send + 'static,
        ) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                pipe.read_to_end(&mut bytes)?;
                Ok(bytes)
            })
        }

        let fail = |e| self.cannot_run(script, &e);
        let mut job = self
            .command(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .group()
            .kill_on_drop(true)
            .spawn()
            .map_err(fail)?;
        let stdout = drain(job.inner().stdout.take().unwrap());
        let stderr = drain(job.inner().stderr.take().unwrap());
        let start = Instant::now();
        let status = loop {
            if let Some(status) = job.inner().try_wait().map_err(fail)? {
                break status;
            }
            if start.elapsed() >= limit {
                job.kill().map_err(fail)?;
                job.inner().wait().map_err(fail)?;
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        drop(job);
        let output = Output {
            status,
            stdout: stdout.join().expect("stdout reader").map_err(fail)?,
            stderr: stderr.join().expect("stderr reader").map_err(fail)?,
        };
        self.reached(output).map(Some)
    }

    /// The command that runs `script` with `sh -c` on this host.
    fn command(&self, script: &str) -> Command {
        match self {
            Host::Here => {
                let mut cmd = Command::new("sh");
                cmd.arg("-c").arg(script);
                cmd
            }
            Host::Ssh(host) => {
                let mut cmd = Command::new("ssh");
                // ssh joins the words after the host and hands them to the remote shell.
                cmd.args(["-o", "BatchMode=yes", "--", host, "sh", "-c"])
                    .arg(quote(script));
                cmd
            }
        }
    }

    /// Why `script` could not be started on this host.
    fn cannot_run(&self, script: &str, e: &std::io::Error) -> Failure {
        match self {
            Host::Here => Failure::new(format!("cannot run `sh -c {script}`: {e}")),
            Host::Ssh(host) => Failure::new(format!("cannot run `ssh` to reach {host}: {e}")),
        }
    }

    /// `out`, unless it is ssh saying it could not reach the host.
    fn reached(&self, out: Output) -> Result<Output, Failure> {
        if let Host::Ssh(host) = self
            && out.status.code() == Some(SSH_UNREACHABLE)
        {
            return Err(Failure::new(format!(
                "cannot reach host {host}: `ssh -o BatchMode=yes {host}` exits {SSH_UNREACHABLE}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(out)
    }

    /// How a message names this host after what was run on it: ` on <host>`, or nothing here.
    pub fn on(&self) -> String {
        self.name()
            .map_or(String::new(), |name| format!(" on {name}"))
    }
}

/// `value` in single quotes for sh, each `'` written as `'\''`.
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// `word` as sh reads it back: as it is when it holds nothing sh would split or expand, quoted
/// otherwise.
pub fn quote_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.@:/".contains(c));
    if plain { word.to_owned() } else { quote(word) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_quoted_only_when_sh_would_change_it() {
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote_word("felix@laptop.local"), "felix@laptop.local");
        assert_eq!(quote_word("a b"), "'a b'");
        assert_eq!(Host::Here.flag(), "");
        assert_eq!(Host::Ssh("lap top".into()).flag(), " --host 'lap top'");
    }

    /// A script holding a NUL, which no program can be given, so nothing is spawned.
    #[test]
    fn a_script_that_cannot_be_run_says_what_was_to_run_it_and_where() {
        let refused = |host: Host| host.sh("asc\0").unwrap_err().message;
        let here = refused(Host::Here);
        assert!(here.starts_with("cannot run `sh -c asc\0`: "), "{here:?}");
        let there = refused(Host::Ssh("laptop".into()));
        assert!(
            there.starts_with("cannot run `ssh` to reach laptop: "),
            "{there:?}"
        );
    }
}
