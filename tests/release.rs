//! Check the universal build and formula with stand-ins for cargo, rustup and lipo.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/release.sh");
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// A copy of release.sh in `<dir>/repo/packaging` beside a copy of Cargo.toml, the fakes in
/// `<dir>/bin`.
struct Release {
    dir: PathBuf,
}

const FAKE_CARGO: &str = r#"#!/bin/sh
echo "$*" >>cargo.calls
for a; do case "$prev" in --target) target=$a ;; esac; prev=$a; done
mkdir -p "target/$target/release"
printf '#!/bin/sh\necho "rolesmith %s"\n' "${ROLESMITH_RELEASE-0.1.1+3.gabc1234}" >"target/$target/release/rolesmith"
chmod +x "target/$target/release/rolesmith"
"#;

const FAKE_LIPO: &str = r#"#!/bin/sh
case "$1" in
-archs) echo "x86_64 arm64" ;;
-create) cp "$4" "$3" ;;
esac
"#;

impl Release {
    fn new(name: &str) -> Release {
        let dir =
            std::env::temp_dir().join(format!("rolesmith-release-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("repo/packaging")).unwrap();
        std::fs::copy(SCRIPT, dir.join("repo/packaging/release.sh")).unwrap();
        std::fs::copy(MANIFEST, dir.join("repo/Cargo.toml")).unwrap();
        for (tool, text) in [
            ("cargo", FAKE_CARGO),
            ("lipo", FAKE_LIPO),
            ("rustup", "#!/bin/sh\n"),
        ] {
            fake(&dir, tool, text);
        }
        Release { dir }
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with(args, &[])
    }

    /// `run`, with `env` set over its defaults.
    fn run_with(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        Command::new("sh")
            .arg(self.repo().join("packaging/release.sh"))
            .args(args)
            .env("PATH", path)
            .env_remove("ROLESMITH_RELEASE")
            .env_remove("DIST")
            .envs(env.iter().copied())
            .output()
            .expect("run release.sh")
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fake(dir: &Path, tool: &str, script: &str) {
    let path = dir.join("bin").join(tool);
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn build_leaves_the_universal_binary_and_a_formula_for_the_tap_to_fill_in() {
    let r = Release::new("build");
    let out = r.run(&["build", "v1.2.3", "out"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        std::fs::read_to_string(r.repo().join("cargo.calls")).unwrap(),
        "build --release --locked --quiet -p rolesmith --target aarch64-apple-darwin\n\
         build --release --locked --quiet -p rolesmith --target x86_64-apple-darwin\n"
    );

    let said = Command::new(r.repo().join("out/rolesmith"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(text(&said.stdout).trim(), "rolesmith 1.2.3");
    let formula = std::fs::read_to_string(r.repo().join("out/rolesmith.rb")).unwrap();
    assert!(formula.contains("class Rolesmith < Formula"));
    assert!(
        formula.contains(
            "  desc \"Installs roles from git libraries into any coding agent and keeps them current\"\n"
        ),
        "{formula}"
    );
    // No skills/rolesmith/SKILL.md in this repository: no audience.
    assert!(!formula.contains("audience"), "{formula}");
    assert!(formula.contains("version \"1.2.3\""));
    assert!(formula.contains("url \"@URL@\""));
    assert!(formula.contains("sha256 \"@SHA256@\""));
    assert!(formula.contains("depends_on :macos"));
    // Universal: no arch, and the prebuilt binary is installed, nothing compiled.
    assert!(!formula.contains("depends_on arch"), "{formula}");
    assert!(!formula.contains("depends_on \"rust\""));
    assert!(formula.contains(
        "assert_equal \"rolesmith #{version}\", shell_output(\"#{bin}/rolesmith --version\").strip"
    ));

    // check is the same build at the development form.
    let out = r.run(&["check"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let formula = std::fs::read_to_string(r.repo().join("dist/rolesmith.rb")).unwrap();
    assert!(
        formula.contains("version \"0.1.1+3.gabc1234\""),
        "{formula}"
    );
}

#[test]
fn a_repo_with_its_agent_skill_marks_the_formula_for_agents_once() {
    let r = Release::new("audience");
    let skill = include_str!("../skills/rolesmith/SKILL.md");
    let when = skill
        .lines()
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    std::fs::create_dir_all(r.repo().join("skills/rolesmith")).unwrap();
    std::fs::write(
        r.repo().join("skills/rolesmith/SKILL.md"),
        format!("{skill}\ndescription: not this\n"),
    )
    .unwrap();
    let out = r.run(&["build", "v1.2.3", "out"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let formula = std::fs::read_to_string(r.repo().join("out/rolesmith.rb")).unwrap();
    assert_eq!(formula.matches("# audience: agent").count(), 1, "{formula}");
    assert!(
        formula.contains(&format!(
            "class Rolesmith < Formula\n  # audience: agent\n  # agent-when: {when}\n  desc "
        )),
        "{formula}"
    );

    // dry-run prints that formula at the version, building nothing.
    std::fs::remove_file(r.repo().join("cargo.calls")).unwrap();
    let out = r.run(&["dry-run", "v1.2.4"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        formula.replace("version \"1.2.3\"", "version \"1.2.4\"")
    );
    assert!(!r.repo().join("cargo.calls").exists());
}

#[test]
fn agent_when_requires_use_when_and_at_most_150_characters_before_building() {
    let r = Release::new("when");
    std::fs::create_dir_all(r.repo().join("skills/rolesmith")).unwrap();
    let describe = |when: &str| {
        std::fs::write(
            r.repo().join("skills/rolesmith/SKILL.md"),
            format!("---\nname: rolesmith\ndescription: {when}\n---\n"),
        )
        .unwrap();
    };
    let limit = format!("Use when {}", "役".repeat(141));
    describe(&limit);
    let out = r.run_with(&["dry-run", "v1.2.3"], &[("LC_ALL", "C")]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains(&format!("# agent-when: {limit}\n")));

    for (bad, why) in [
        ("Installs roles", "does not begin 'Use when'"),
        (&format!("{limit}."), "is over 150 characters (151)"),
    ] {
        describe(bad);
        for args in [
            &["dry-run", "v1.2.3"][..],
            &["check"],
            &["build", "v1.2.3", "out"],
        ] {
            let out = r.run_with(args, &[("LC_ALL", "C")]);
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(1), "{args:?}: {err}");
            assert!(
                err.contains(&format!("the formula's agent-when, {why}: '{bad}'")),
                "{args:?}: {err}"
            );
            assert!(text(&out.stdout).is_empty(), "{args:?}");
            assert!(!r.repo().join("target").exists(), "{args:?}: it built");
        }
    }
}

#[test]
fn a_desc_off_the_standard_is_refused_before_anything_is_built() {
    let r = Release::new("desc");
    let manifest = std::fs::read_to_string(MANIFEST).unwrap();
    let long = "Keeps roles ".repeat(7);
    for (bad, why) in [
        ("", "is empty"),
        (
            "The x binary: parses a command",
            "says 'binary' or 'parses a command'",
        ),
        (
            "Parses a command line",
            "says 'binary' or 'parses a command'",
        ),
        ("rolesmith keeps roles", "starts with the tool's name"),
        ("Keeps roles current.", "ends with a period"),
        (long.trim_end(), "is over 80 characters (83)"),
    ] {
        let with = manifest.replacen(
            "description = \"Installs roles from git libraries into any coding agent and keeps them current\"",
            &format!("description = \"{bad}\""),
            1,
        );
        assert_ne!(with, manifest);
        std::fs::write(r.repo().join("Cargo.toml"), with).unwrap();
        for args in [
            &["check"][..],
            &["build", "v1.2.3", "out"],
            &["dry-run", "v1.2.3"],
        ] {
            let out = r.run(args);
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(1), "{bad:?} {args:?}: {err}");
            assert!(
                err.contains(&format!("the formula's desc, {why}: '{bad}'")),
                "{bad:?}: {err}"
            );
            assert!(!r.repo().join("target").exists(), "{bad:?}: it built");
        }
    }
}

#[test]
fn missing_build_tools_are_named_with_their_install_commands_before_building() {
    let r = Release::new("tools");
    let repo = r.repo();
    let only = r.dir.join("only");
    std::fs::create_dir(&only).unwrap();
    for tool in ["/usr/bin/dirname", "/usr/bin/sed", "/usr/bin/head"] {
        let name = Path::new(tool).file_name().unwrap();
        std::os::unix::fs::symlink(tool, only.join(name)).unwrap();
    }
    std::fs::copy(r.dir.join("bin/cargo"), only.join("cargo")).unwrap();
    let out = Command::new("/bin/sh")
        .arg(repo.join("packaging/release.sh"))
        .args(["build", "v1.2.3", "out"])
        .env("PATH", &only)
        .env("HOME", &r.dir)
        .output()
        .unwrap();
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    for line in [
        "rustup is not installed:\n    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh",
        "lipo is not installed:\n    xcode-select --install",
        "ruby is not installed:\n    brew install ruby",
    ] {
        assert!(err.contains(line), "{line:?} is not in: {err}");
    }
    assert!(!err.contains("cargo is not installed"), "{err}");
    assert!(!repo.join("cargo.calls").exists());
}
