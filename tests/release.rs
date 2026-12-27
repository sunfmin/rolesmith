//! `packaging/release.sh` (ADR 0002), run on a copy of it in a temporary repository with `cargo`,
//! `rustup`, `lipo`, `codesign`, `curl` and `gh` faked: nothing is built, downloaded or published.
//! The real build is the gate's `release.sh check`.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/release.sh");
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// A copy of release.sh in `<dir>/repo/packaging` beside a copy of Cargo.toml, the fakes in
/// `<dir>/bin`.
struct Release {
    dir: PathBuf,
}

const FAKE_CARGO: &str = r#"#!/bin/sh
for a; do case "$prev" in --target) target=$a ;; esac; prev=$a; done
mkdir -p "target/$target/release"
printf '#!/bin/sh\necho "rolesmith %s"\n' "${ROLESMITH_RELEASE-0.1.1+3.gabc1234}" >"target/$target/release/rolesmith"
chmod +x "target/$target/release/rolesmith"
"#;

// A binary here is a script; what `lipo` and `codesign` say of it are its comments, `# archs:` (a
// universal binary's when it has none) and `# codesign:`.
const FAKE_LIPO: &str = r#"#!/bin/sh
case "$1" in
-archs) archs=$(sed -n 's/^# archs: //p' "$2"); echo "${archs:-x86_64 arm64}" ;;
-create) cp "$4" "$3" ;;
esac
"#;

const FAKE_CODESIGN: &str = r#"#!/bin/sh
for file; do :; done
said=$(sed -n 's/^# codesign: //p' "$file")
[ -n "$said" ] || { echo "$file: code object is not signed at all" >&2; exit 1; }
case "$1" in
--verify) ! grep -q '^# altered' "$file" || { echo "$file: invalid signature (code or signature have been modified)" >&2; exit 1; } ;;
-dv) echo "$said" >&2 ;;
*) exit 2 ;;
esac
"#;

// Downloads the one archive the tap published.
const FAKE_CURL: &str = r#"#!/bin/sh
for a; do case "$prev" in -o) out=$a ;; esac; prev=$a; done
[ "$a" = "https://tap.test/rolesmith.tar.gz" ] || { echo "curl: (22) 404: $a" >&2; exit 22; }
cp "$FAKE_GH.archive" "$out"
"#;

/// What `codesign -dv --verbose=4` says of a binary the tap signed.
const DEVELOPER_ID: &str = "# codesign: Authority=Developer ID Application: A Person (ABCDE12345)
# codesign: Authority=Developer ID Certification Authority
# codesign: TeamIdentifier=ABCDE12345
";

// `workflow run` makes run <n+1>, which `run view` reports as $RUN_ENDS, after failing the first
// $VIEW_FAILS times as GitHub's API does now and then. The first $LOST runs end in failure with a job
// GitHub gave no runner, no step of it run, after the jobs $BESIDE, if any. The other runs' jobs are
// $JOBS, or one whose step ran and failed.
// The first read of each run's jobs fails as gh does: the error's body on stdout, --jq not applied,
// here with a newline after it for an odd run and none for an even one; with $UNREAD, every read
// does. `run cancel` records whether the tag is still on origin when it is called. `workflow run` fails for run $FAILS though
// GitHub made it, its answer lost; with $UNANSWERED, TERM comes before it answers. With $UNLISTED,
// `run list` never shows a run.
const FAKE_GH: &str = r#"#!/bin/sh
s=$FAKE_GH
for jq; do :; done
case "$1 $2" in
"workflow run")
    echo "$*" >>"$s.calls"
    read -r n <"$s.n"
    n=$((n + 1))
    echo "$n" >"$s.n"
    [ -z "${UNANSWERED:-}" ] || kill -TERM 0
    [ "$n" != "${FAILS:-}" ] || { echo "HTTP 502: Server Error" >&2; exit 1; } ;;
"run list") read -r n <"$s.n"; [ "$n" = 0 ] || [ -n "${UNLISTED:-}" ] || echo "$n" ;;
"run view")
    case "$*" in *--log-failed*) echo "the run's failed log"; exit 0 ;; esac
    failed=0
    [ ! -f "$s.failed" ] || read -r failed <"$s.failed"
    if [ "$failed" -lt "${VIEW_FAILS:-0}" ]; then
        echo $((failed + 1)) >"$s.failed"
        echo "HTTP 500: Server Error (https://api.github.com/repos/sunfmin/homebrew-tap/actions/runs/$3)" >&2
        exit 1
    fi
    if [ "$3" -le "${LOST:-0}" ]; then echo "completed failure"; else echo "$RUN_ENDS"; fi ;;
"api repos/sunfmin/homebrew-tap/actions/runs/"*/jobs)
    run=${2%/jobs}
    run=${run##*/}
    { [ -z "${UNREAD:-}" ] && [ -f "$s.read-$run" ]; } || {
        : >"$s.read-$run"
        printf '{"message":"Server Error","status":"502"}'
        [ $((run % 2)) = 0 ] || echo
        echo "gh: Server Error (HTTP 502)" >&2
        exit 1
    }
    jobs='{"id": 907, "conclusion": "failure", "runner_id": 7, "steps": [{"name": "Build"}]}'
    lost='{"id": 900, "conclusion": "cancelled", "runner_id": 0, "steps": []}'
    if [ "$run" -le "${LOST:-0}" ]; then jobs="${BESIDE:+$BESIDE, }$lost"; else jobs=${JOBS-$jobs}; fi
    echo "{\"jobs\": [$jobs]}" | jq -r "$jq" ;;
"api repos/sunfmin/homebrew-tap/check-runs/900/annotations")
    echo '[{"annotation_level": "failure", "message": "The job was not acquired by Runner of type hosted"}]' | jq -r "$jq" ;;
"api repos/sunfmin/homebrew-tap/check-runs/907/annotations")
    echo '[{"annotation_level": "failure", "message": "Process completed with exit code 1."}]' | jq -r "$jq" ;;
"api repos/sunfmin/homebrew-tap/check-runs/"*/annotations) echo '[]' | jq -r "$jq" ;;
"run cancel")
    tag=$(git ls-remote origin "refs/tags/$TAG")
    echo "$1 $2 $3 $4 $5 tag:${tag:+on origin}" >>"$s.calls" ;;
"api repos/sunfmin/homebrew-tap/contents/Formula/rolesmith.rb") cat "$s.formula" ;;
*) exit 1 ;;
esac
"#;

// Time is a file `date` reads and `sleep` moves, so a limit is reached in no time. With $TERM_AT,
// TERM goes to the whole process group in the first sleep that ends then or later.
const FAKE_DATE: &str = "#!/bin/sh\nread -r now <\"$FAKE_GH.clock\"\necho \"$now\"\n";
const FAKE_SLEEP: &str = r#"#!/bin/sh
read -r now <"$FAKE_GH.clock"
now=$((now + $1))
echo "$now" >"$FAKE_GH.clock"
[ "$now" -lt "${TERM_AT:-$((now + 1))}" ] || kill -TERM 0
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
            ("codesign", FAKE_CODESIGN),
            ("curl", FAKE_CURL),
            ("gh", FAKE_GH),
            ("rustup", "#!/bin/sh\n"),
        ] {
            fake(&dir, tool, text);
        }
        let r = Release { dir };
        r.no_runs();
        r
    }

    /// GitHub as the fake `gh` first finds it: no run made, none read, no call noted.
    fn no_runs(&self) {
        for entry in std::fs::read_dir(&self.dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "gh.calls" || name == "gh.failed" || name.starts_with("gh.read-") {
                std::fs::remove_file(&path).unwrap();
            }
        }
        std::fs::write(self.dir.join("gh.n"), "0\n").unwrap();
    }

    /// From here on the script's time is the fake clock, at `now`. The fakes are written once: macOS
    /// checks a program anew each time it is rewritten.
    fn clock(&self, now: u32) {
        if !self.dir.join("gh.clock").exists() {
            fake(&self.dir, "date", FAKE_DATE);
            fake(&self.dir, "sleep", FAKE_SLEEP);
        }
        std::fs::write(self.dir.join("gh.clock"), format!("{now}\n")).unwrap();
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn run(&self, args: &[&str], run_ends: &str) -> Output {
        self.run_with(args, run_ends, &[])
    }

    /// `run`, with `env` set over its defaults.
    fn run_with(&self, args: &[&str], run_ends: &str, env: &[(&str, &str)]) -> Output {
        let path = format!(
            "{}:{}:{}",
            self.dir.join("bin").display(),
            git_dir().display(),
            std::env::var("PATH").unwrap()
        );
        Command::new("sh")
            .arg(self.repo().join("packaging/release.sh"))
            .args(args)
            .env("PATH", path)
            .env("FAKE_GH", self.dir.join("gh"))
            .env("RUN_ENDS", run_ends)
            .env("RELEASE_WAIT_LIMIT", "20")
            .env("RELEASE_POLL", "0")
            .env_remove("ROLESMITH_RELEASE")
            .env_remove("DIST")
            .env("TAG", args.get(1).unwrap_or(&""))
            .envs(env.iter().copied())
            // A group of its own: the TERM a fake sends reaches the script and its children alone.
            .process_group(0)
            .output()
            .expect("run release.sh")
    }

    /// What the tap's run leaves published: an archive of a `rolesmith` holding `binary`, and the
    /// formula at `version` naming it, at `sha256` or, with none, at the archive's own.
    fn publish(&self, version: &str, sha256: Option<&str>, binary: &str) {
        let tree = self.dir.join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(tree.join("rolesmith"), format!("#!/bin/sh\n{binary}")).unwrap();
        let archive = self.dir.join("gh.archive");
        let tar = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&tree)
            .arg("rolesmith")
            .status()
            .unwrap();
        assert!(tar.success());
        let sum = Command::new("shasum")
            .args(["-a", "256"])
            .arg(&archive)
            .output()
            .unwrap();
        let sum = text(&sum.stdout);
        let sha256 = sha256.unwrap_or_else(|| sum.split(' ').next().unwrap());
        let formula = format!(
            "class Rolesmith < Formula\n  url \"https://tap.test/rolesmith.tar.gz\"\n  \
             sha256 \"{sha256}\"\n  version \"{version}\"\nend\n"
        );
        std::fs::write(self.dir.join("gh.formula"), formula).unwrap();
    }

    fn gh_calls(&self) -> String {
        std::fs::read_to_string(self.dir.join("gh.calls")).unwrap_or_default()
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

/// Where git's own program is: `/usr/bin/git` on a Mac is a shim that looks for it on every call, at
/// as much CPU again as a small git command takes.
fn git_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let out = Command::new("git").arg("--exec-path").output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        PathBuf::from(text(&out.stdout).trim())
    })
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(git_dir().join("git"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout).trim().to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn check_tag_takes_only_a_version_tag() {
    let r = Release::new("check-tag");
    for good in ["v0.1.0", "v1.22.333"] {
        assert!(r.run(&["check-tag", good], "").status.success(), "{good}");
    }
    for bad in [
        "", "v1", "v1.2", "1.2.3", "v1.2.3.4", "v1..3", "v1.2.x", "v1.2.3;x",
    ] {
        assert_eq!(
            r.run(&["check-tag", bad], "").status.code(),
            Some(2),
            "{bad:?}"
        );
    }
}

#[test]
fn build_leaves_the_universal_binary_and_a_formula_for_the_tap_to_fill_in() {
    let r = Release::new("build");
    let out = r.run(&["build", "v1.2.3", "out"], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(r.gh_calls().is_empty(), "build ran gh: {}", r.gh_calls());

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
    let out = r.run(&["check"], "");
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
    let out = r.run(&["build", "v1.2.3", "out"], "");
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
    let out = r.run(&["dry-run", "v1.2.4"], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        formula.replace("version \"1.2.3\"", "version \"1.2.4\"")
    );
    assert!(r.gh_calls().is_empty(), "dry-run ran gh: {}", r.gh_calls());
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
    let out = r.run_with(&["dry-run", "v1.2.3"], "", &[("LC_ALL", "C")]);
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
            &["prepare", "v1.2.3"],
        ] {
            let out = r.run_with(args, "", &[("LC_ALL", "C")]);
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
    assert!(r.gh_calls().is_empty());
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
            let out = r.run(args, "");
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

/// A cut's repository in `r`, with a bare `origin` beside it, and v1.2.3 as the tap publishes it.
fn cut_repo(r: &Release) -> PathBuf {
    r.publish("1.2.3", None, DEVELOPER_ID);
    let repo = r.repo();
    let origin = r.dir.join("origin.git");
    git(&r.dir, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.email", "t@t"]);
    git(&repo, &["config", "user.name", "t"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    repo
}

/// What `git ls-remote origin` should show after publishing the prepared commit.
fn release_tag(repo: &Path) -> String {
    format!("{}\trefs/tags/v1.2.3", git(repo, &["rev-parse", "HEAD"]))
}

#[test]
fn cut_rides_out_a_failing_run_view_until_the_run_answers() {
    let r = Release::new("cut-500");
    let repo = cut_repo(&r);
    let out = r.run_with(
        &["cut", "v1.2.3"],
        "completed success",
        &[("VIEW_FAILS", "2")],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("HTTP 500"),
        "{}",
        text(&out.stderr)
    );
    assert!(!r.gh_calls().contains("run cancel"), "{}", r.gh_calls());
    assert_eq!(git(&repo, &["ls-remote", "origin"]), release_tag(&repo));
}

#[test]
fn cut_past_its_limit_cancels_the_run_before_it_takes_away_the_tag() {
    let r = Release::new("cut-limit");
    let repo = cut_repo(&r);
    let out = r.run_with(
        &["cut", "v1.2.3"],
        "queued ",
        &[("RELEASE_WAIT_LIMIT", "0")],
    );
    assert!(!out.status.success(), "a run still queued passes the cut");
    assert!(
        text(&out.stderr).contains("still 'queued "),
        "{}",
        text(&out.stderr)
    );
    assert!(
        r.gh_calls()
            .contains("run cancel 1 -R sunfmin/homebrew-tap tag:on origin"),
        "the run was not cancelled while its tag was on origin: {}",
        r.gh_calls()
    );
    assert_eq!(git(&repo, &["ls-remote", "origin", "refs/tags/v1.2.3"]), "");
}

#[test]
fn cut_runs_the_taps_workflow_and_keeps_the_published_tag() {
    let r = Release::new("cut");
    let repo = cut_repo(&r);
    let tagged = || git(&repo, &["ls-remote", "origin"]);

    let out = r.run(&["cut", "v1.2.3"], "completed success");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        r.gh_calls().trim(),
        "workflow run release.yml -R sunfmin/homebrew-tap -f repo=rolesmith -f tag=v1.2.3"
    );
    assert_eq!(tagged(), release_tag(&repo));
    assert_eq!(git(&repo, &["tag"]), "", "cut created a local tag");

    let out = r.run(&["cut", "v1.2.3"], "completed failure");
    assert!(!out.status.success(), "a run that fails passes the cut");
    assert!(text(&out.stderr).contains("the run's failed log"));
    assert_eq!(tagged(), release_tag(&repo), "failed rerun lost the tag");
}

#[test]
fn cut_preserves_an_annotated_tag_and_refuses_it_on_another_commit() {
    let r = Release::new("cut-annotated");
    let repo = cut_repo(&r);
    let tagged = || git(&repo, &["ls-remote", "origin", "refs/tags/v1.2.3"]);
    git(&repo, &["tag", "-a", "v1.2.3", "-m", "v1.2.3"]);
    git(&repo, &["push", "-q", "origin", "refs/tags/v1.2.3"]);
    git(&repo, &["tag", "-d", "v1.2.3"]);
    let original = tagged();
    assert!(!original.is_empty());
    let out = r.run(&["cut", "v1.2.3"], "completed success");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(tagged(), original);

    git(&repo, &["commit", "-q", "--allow-empty", "-m", "two"]);
    let out = r.run(&["cut", "v1.2.3"], "completed success");
    assert!(
        !out.status.success(),
        "a tag on another commit passes the cut"
    );
    assert_eq!(tagged(), original);
    assert!(
        text(&out.stderr).contains("not HEAD"),
        "{}",
        text(&out.stderr)
    );
}

/// A job that ran green, and one its run skipped, as `gh api` answers them.
const GREEN: &str =
    r#"{"id": 801, "conclusion": "success", "runner_id": 7, "steps": [{"name": "Test"}]}"#;
const SKIPPED: &str = r#"{"id": 802, "conclusion": "skipped", "runner_id": null, "steps": []}"#;

#[test]
fn cut_runs_again_a_run_github_never_gave_a_runner() {
    let green_and_skipped = format!("{GREEN}, {SKIPPED}");
    for (name, beside) in [("alone", ""), ("beside", &green_and_skipped)] {
        let r = Release::new(&format!("cut-lost-{name}"));
        let repo = cut_repo(&r);
        let out = r.run_with(
            &["cut", "v1.2.3"],
            "completed success",
            &[("LOST", "2"), ("BESIDE", beside)],
        );
        let err = text(&out.stderr);
        assert!(out.status.success(), "{name}: {err}");
        // Why, of each lost run, though the first read of its jobs failed.
        let why = err.matches("not acquired by Runner").count();
        assert_eq!(why, 2, "{name}: {err}");
        let dispatch =
            "workflow run release.yml -R sunfmin/homebrew-tap -f repo=rolesmith -f tag=v1.2.3\n";
        assert_eq!(r.gh_calls(), dispatch.repeat(3), "{name}");
        assert_eq!(
            git(&repo, &["ls-remote", "origin"]),
            release_tag(&repo),
            "{name}"
        );
    }
}

#[test]
fn cut_runs_no_other_red_run_again_and_says_why_it_failed() {
    let unstarted = r#"{"id": 900, "conclusion": "cancelled", "runner_id": 0, "steps": []}"#;
    let ran =
        r#"{"id": 907, "conclusion": "failure", "runner_id": 7, "steps": [{"name": "Build"}]}"#;
    let one_ran = format!("{unstarted}, {ran}");
    for (name, ends, jobs, why) in [
        ("step", "completed failure", ran, "exit code 1"),
        ("one-ran", "completed failure", &one_ran, "exit code 1"),
        ("skipped", "completed failure", SKIPPED, "failure'"),
        ("cancelled", "completed cancelled", unstarted, "cancelled'"),
        (
            "no-job",
            "completed startup_failure",
            "",
            "startup_failure'",
        ),
        ("no-job-failure", "completed failure", "", "failure'"),
    ] {
        let r = Release::new(&format!("cut-red-{name}"));
        let repo = cut_repo(&r);
        let out = r.run_with(&["cut", "v1.2.3"], ends, &[("JOBS", jobs)]);
        let err = text(&out.stderr);
        assert!(!out.status.success(), "{name} passes the cut");
        assert!(err.contains(why), "{name}: {why:?} is not in: {err}");
        assert!(err.contains("the run's failed log"), "{name}: {err}");
        assert_eq!(r.gh_calls().lines().count(), 1, "{name}: {}", r.gh_calls());
        assert_eq!(git(&repo, &["ls-remote", "origin"]), "", "{name}");
    }
}

#[test]
fn cut_whose_limit_ends_after_a_lost_run_names_it_and_undoes_the_last() {
    let r = Release::new("cut-lost-limit");
    let repo = cut_repo(&r);
    r.clock(1000);
    let out = r.run_with(
        &["cut", "v1.2.3"],
        "queued ",
        &[
            ("LOST", "1"),
            ("RELEASE_WAIT_LIMIT", "300"),
            ("RELEASE_POLL", "60"),
        ],
    );
    let err = text(&out.stderr);
    assert!(!out.status.success(), "a run still queued passes the cut");
    assert!(err.contains("run 2 of rolesmith v1.2.3 still"), "{err}");
    assert!(err.contains("GitHub gave no runner to run 1"), "{err}");
    let calls = r.gh_calls();
    assert_eq!(calls.matches("workflow run").count(), 2, "{calls}");
    assert!(
        calls.ends_with("run cancel 2 -R sunfmin/homebrew-tap tag:on origin\n"),
        "{calls}"
    );
    assert_eq!(calls.matches("run cancel").count(), 1, "{calls}");
    assert_eq!(git(&repo, &["ls-remote", "origin"]), "");
}

/// Exit 75 distinguishes a runner shortage from a failure that needs fixing.
#[test]
fn publish_exits_75_only_when_its_limit_ends_for_want_of_a_runner() {
    let waits = r#"{"id": 900, "conclusion": null, "runner_id": 0, "steps": []}"#;
    let runs = r#"{"id": 907, "conclusion": null, "runner_id": 7, "steps": [{"name": "Build"}]}"#;
    let waits_and_skipped = format!("{SKIPPED}, {waits}");
    let waits_after_green = format!("{GREEN}, {waits}");
    let waits_beside_running = format!("{runs}, {waits}");
    let red = r#"{"id": 907, "conclusion": "failure", "runner_id": 7, "steps": []}"#;
    let waits_beside_red = format!("{red}, {waits}");
    let unread = ("UNREAD", "1");
    let lost = ("LOST", "1");
    // The limit is up at the first look, or, after a run that lacked a runner, at the second look at the
    // next one: a poll goes to the lost run's jobs, whose first read fails, and one to the next run.
    let after_lost = [lost, ("RELEASE_WAIT_LIMIT", "120")];
    // Each failed publish removes the tag it pushed, so one prepared cut serves all cases.
    let r = Release::new("cut-room");
    let repo = cut_repo(&r);
    r.clock(1000);
    let out = r.run(&["prepare", "v1.2.3"], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    for (name, ends, jobs, env, code) in [
        ("queued", "queued ", waits, &[][..], 75),
        ("skipped", "in_progress ", &waits_and_skipped, &[], 75),
        ("lost", "queued ", waits, &[lost], 75),
        ("lost-queued", "queued ", waits, &after_lost, 75),
        ("one-ran", "in_progress ", &waits_after_green, &[], 75),
        // The lost run took the time this one needed.
        ("lost-runs", "in_progress ", runs, &after_lost, 75),
        (
            "lost-one-runs",
            "in_progress ",
            &waits_beside_running,
            &after_lost,
            75,
        ),
        (
            "lost-one-red",
            "in_progress ",
            &waits_beside_red,
            &after_lost,
            1,
        ),
        ("lost-approval", "waiting ", waits, &after_lost, 1),
        ("lost-no-job", "queued ", "", &after_lost, 1),
        ("lost-red", "completed failure", red, &after_lost, 1),
        ("lost-stopped", "completed cancelled", waits, &after_lost, 1),
        ("runs", "in_progress ", runs, &[], 1),
        ("one-runs", "in_progress ", &waits_beside_running, &[], 1),
        ("one-red", "in_progress ", &waits_beside_red, &[], 1),
        ("approval", "waiting ", waits, &[], 1),
        ("no-job", "queued ", "", &[], 1),
        ("unread", "queued ", waits, &[unread], 1),
    ] {
        r.no_runs();
        r.clock(1000);
        let mut set = vec![
            ("JOBS", jobs),
            ("RELEASE_WAIT_LIMIT", "0"),
            ("RELEASE_POLL", "60"),
        ];
        set.extend(env);
        let out = r.run_with(&["publish", "v1.2.3"], ends, &set);
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{name}: {err}");
        let calls = r.gh_calls();
        let going = !ends.starts_with("completed") && name != "lost";
        assert_eq!(calls.contains("run cancel"), going, "{name}: {calls}");
        assert_eq!(git(&repo, &["ls-remote", "origin"]), "", "{name}");
    }
}

#[test]
fn cut_whose_dispatch_fails_cancels_the_run_github_made_all_the_same() {
    for (lost, fails) in [("0", "1"), ("1", "2")] {
        let r = Release::new(&format!("cut-dispatch-{fails}"));
        let repo = cut_repo(&r);
        let out = r.run_with(
            &["cut", "v1.2.3"],
            "queued ",
            &[("LOST", lost), ("FAILS", fails)],
        );
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{fails}: {err}");
        assert!(err.contains("HTTP 502: Server Error"), "{fails}: {err}");
        let calls = r.gh_calls();
        let cancel = format!("run cancel {fails} -R sunfmin/homebrew-tap tag:on origin\n");
        assert!(calls.ends_with(&cancel), "{fails}: {calls}");
        assert_eq!(calls.matches("run cancel").count(), 1, "{calls}");
        assert_eq!(git(&repo, &["ls-remote", "origin"]), "", "{fails}");
    }
}

#[test]
fn prepare_only_builds_and_publish_only_waits_for_what_prepare_left() {
    let r = Release::new("cut-parts");
    let repo = cut_repo(&r);
    r.clock(1000);
    let refused = |tag: &str, expected: &str| {
        let out = r.run(&["publish", tag], "completed success");
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        let fix = format!("packaging/release.sh prepare {tag}");
        assert!(err.contains(&fix), "{fix:?} is not in: {err}");
        assert_eq!(git(&repo, &["ls-remote", "origin"]), expected);
    };
    refused("v1.2.3", "");

    let out = r.run(&["prepare", "v1.2.3"], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        repo.join("dist/rolesmith").exists(),
        "prepare built nothing"
    );
    assert_eq!(r.gh_calls(), "", "prepare dispatched a run");
    assert_eq!(git(&repo, &["ls-remote", "origin"]), "", "prepare tagged");

    // The limit counts from publish's own start, however long ago prepare's was.
    r.clock(9000);
    std::fs::remove_dir_all(repo.join("dist")).unwrap();
    let out = r.run(&["publish", "v1.2.3"], "completed success");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("rolesmith v1.2.3 is published (0s)"));
    assert!(!repo.join("dist").exists(), "publish built");
    assert_eq!(r.gh_calls().matches("workflow run").count(), 1);
    let published = release_tag(&repo);
    assert_eq!(git(&repo, &["ls-remote", "origin"]), published);

    refused("v1.2.4", &published);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "two"]);
    refused("v1.2.3", &published);
}

#[test]
fn publish_ended_by_term_leaves_the_tag_with_a_run_that_may_publish_it_and_else_takes_it_away() {
    let at = ("TERM_AT", "1000");
    for (name, ends, env, left) in [
        ("going", "queued ", &[at][..], true),
        ("unlisted", "queued ", &[at, ("UNLISTED", "1")], true),
        ("green", "completed success", &[at], true),
        ("red", "queued ", &[at, ("LOST", "1")], false),
        ("unanswered", "queued ", &[("UNANSWERED", "1")], false),
    ] {
        let r = Release::new(&format!("cut-term-{name}"));
        let repo = cut_repo(&r);
        r.clock(1000);
        // The formula is not readable yet: a green run's publish waits too.
        std::fs::remove_file(r.dir.join("gh.formula")).unwrap();
        let out = r.run(&["prepare", "v1.2.3"], "");
        assert!(out.status.success(), "{name}: {}", text(&out.stderr));
        let out = r.run_with(&["publish", "v1.2.3"], ends, env);
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(143), "{name}: {err}");
        let calls = r.gh_calls();
        assert_eq!(calls.matches("workflow run").count(), 1, "{name}");
        assert!(!calls.contains("run cancel"), "{name}: {calls}");
        let tag = git(&repo, &["ls-remote", "origin", "refs/tags/v1.2.3"]);
        assert_eq!(!tag.is_empty(), left, "{name}: origin's tag: {tag:?}");
        assert_eq!(err.contains("is left to its run"), left, "{name}: {err}");
    }
}

#[test]
fn cut_fails_unless_the_tap_published_the_version_at_its_sha256_universal_and_signed() {
    let r = Release::new("cut-published");
    let repo = cut_repo(&r);
    let zeros = "0".repeat(64);
    let thin = format!("# archs: arm64\n{DEVELOPER_ID}");
    let altered = format!("# altered\n{DEVELOPER_ID}");
    let development = DEVELOPER_ID.replace("Developer ID Application", "Apple Development");
    for (version, sha256, binary, wrong) in [
        (
            "1.2.2",
            None,
            DEVELOPER_ID,
            "says version '1.2.2', not '1.2.3'",
        ),
        ("1.2.3", Some(zeros.as_str()), DEVELOPER_ID, zeros.as_str()),
        ("1.2.3", None, &thin, "holds 'arm64', not 'x86_64 arm64'"),
        ("1.2.3", None, "", "not signed at all"),
        ("1.2.3", None, &altered, "invalid signature"),
        ("1.2.3", None, &development, "Apple Development"),
    ] {
        r.publish(version, sha256, binary);
        let out = r.run(&["cut", "v1.2.3"], "completed success");
        let err = text(&out.stderr);
        assert!(!out.status.success(), "passes the cut: {wrong}");
        assert!(err.contains(wrong), "{wrong:?} is not in: {err}");
        assert!(!text(&out.stdout).contains("is published"), "{wrong}");
        assert!(!r.gh_calls().contains("run cancel"), "{}", r.gh_calls());
        assert_eq!(git(&repo, &["ls-remote", "origin"]), "", "{wrong}");
    }
}

#[test]
fn signed_takes_only_a_universal_binary_signed_with_developer_id() {
    let r = Release::new("signed");
    let file = r.dir.join("rolesmith");
    let file = file.to_str().unwrap();
    std::fs::write(file, DEVELOPER_ID).unwrap();
    let out = r.run(&["signed", file], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    std::fs::write(file, "").unwrap();
    assert_eq!(r.run(&["signed", file], "").status.code(), Some(1));
    assert_eq!(r.run(&["signed"], "").status.code(), Some(2));
}

#[test]
fn cut_on_a_host_without_its_tools_names_what_installs_each_and_builds_nothing() {
    let r = Release::new("cut-tools");
    let repo = cut_repo(&r);
    // A PATH with what the script itself runs and the fakes, but for those missing.
    let only = r.dir.join("only");
    std::fs::create_dir(&only).unwrap();
    for tool in [
        "/usr/bin/dirname",
        "/usr/bin/sed",
        "/usr/bin/head",
        "/bin/date",
        "/usr/bin/git",
        "/usr/bin/ruby",
    ] {
        let name = Path::new(tool).file_name().unwrap();
        std::os::unix::fs::symlink(tool, only.join(name)).unwrap();
    }
    for tool in ["cargo", "codesign", "curl"] {
        std::fs::copy(r.dir.join("bin").join(tool), only.join(tool)).unwrap();
    }
    let out = Command::new("/bin/sh")
        .arg(repo.join("packaging/release.sh"))
        .args(["cut", "v1.2.3"])
        .env("PATH", &only)
        .env("HOME", &r.dir)
        .env("FAKE_GH", r.dir.join("gh"))
        .env_remove("DIST")
        .output()
        .unwrap();
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    for line in [
        "rustup is not installed:\n    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh",
        "lipo is not installed:\n    xcode-select --install",
        "gh is not installed:\n    brew install gh",
    ] {
        assert!(err.contains(line), "{line:?} is not in: {err}");
    }
    assert!(!err.contains("cargo is not installed"), "{err}");
    assert!(!repo.join("target").exists(), "the cut built");
    assert_eq!(git(&repo, &["ls-remote", "origin"]), "");
    assert_eq!(r.gh_calls(), "");
}
