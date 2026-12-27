//! `--global` installs: a role for the user, in `HOME`'s skill directories, recorded
//! in `$XDG_DATA_HOME/rolesmith/global.toml`, and nothing written into the project the command runs
//! in. `HOME` and the XDG directories are temporary ones (tests/common).

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{Machine, published, stderr};
use serde_json::{Value, json};

/// Every file under `dir`, by its path relative to `dir`, with its bytes; none when it is missing.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(at) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let rel = path.strip_prefix(dir).unwrap().to_str().unwrap().to_owned();
                files.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    files
}

const CORE: &str = ".claude/skills/rolesmith-app-store-releaser/SKILL.md";
const SKILL: &str = ".claude/skills/rolesmith-app-store-releaser-submit-build/SKILL.md";

/// Installs the role for the user.
const USE: &[&str] = &[
    "use",
    "app-store-releaser",
    "--into",
    "claude-code",
    "--global",
];

/// A machine with source `felix` (role app-store-releaser, published at the returned rev), a skill
/// of the user's own in `~/.claude/skills/`, and a project directory to run commands in.
fn setup() -> (Machine, common::Library, String, std::path::PathBuf) {
    let m = Machine::new();
    let (lib, rev) = published(&m, "felix", &["app-store-releaser"]);
    m.json(&["source", "add", "felix", lib.url()]);
    let home = m.path("home");
    std::fs::create_dir_all(home.join(".claude/skills/my-own")).unwrap();
    std::fs::write(home.join(".claude/skills/my-own/SKILL.md"), "mine\n").unwrap();
    let project = m.path("project");
    std::fs::create_dir_all(project.join(".claude/skills")).unwrap();
    std::fs::write(project.join(".gitignore"), "/target\n").unwrap();
    std::fs::write(project.join("CLAUDE.md"), "# Mine\n").unwrap();
    (m, lib, rev, project)
}

#[test]
fn a_global_install_goes_to_home_and_is_recorded_in_global_toml_writing_nothing_into_the_project() {
    let (m, lib, first, project) = setup();
    let home = m.path("home");
    let before = snapshot(&project);

    // `--global` takes the place of `--project` and of `--auto`: given with either, a usage error.
    let p = project.to_str().unwrap();
    for args in [
        &["status", "--global", "--project", p][..],
        &[USE, &["--project", p]].concat(),
        &["use", "--auto", "--into", "claude-code", "--global"],
    ] {
        let o = m.rolesmith(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", stderr(&o));
    }
    assert!(
        !m.path("data/rolesmith/global.toml").exists(),
        "a usage error recorded a role"
    );

    let out = m.json_in(Some(&project), USE);
    assert_eq!(out["project"], Value::Null);
    assert_eq!(
        out["roles"],
        json!([{ "name": "app-store-releaser", "source": "felix", "url": lib.url(),
                 "rev": first, "into": ["claude-code"] }])
    );
    assert_eq!(out["written"], json!([SKILL, CORE, "global.manifest.json"]));
    let core = std::fs::read_to_string(home.join(CORE)).unwrap();
    assert!(
        core.contains(&format!("from felix/app-store-releaser at {first}")),
        "{core}"
    );
    assert!(home.join(SKILL).is_file());
    assert_eq!(
        std::fs::read_to_string(home.join(".claude/skills/my-own/SKILL.md")).unwrap(),
        "mine\n"
    );
    assert!(
        !home.join(".gitignore").exists(),
        "no .gitignore lines for HOME"
    );

    // The record has rolesmith.toml's fields; the manifest is beside it.
    let data = m.path("data/rolesmith");
    let record = std::fs::read_to_string(data.join("global.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&record).unwrap();
    assert_eq!(parsed["role"][0]["rev"].as_str(), Some(first.as_str()));
    assert_eq!(parsed["role"][0]["url"].as_str(), Some(lib.url()));
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(data.join("global.manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest, json!({ "files": [SKILL, CORE] }));

    // Nothing under the current directory, and no project remembered.
    assert_eq!(snapshot(&project), before);
    assert!(!data.join("projects.toml").exists());

    // Idempotent; sync and status see the same record from anywhere.
    let again = m.json_in(Some(&project), USE);
    assert_eq!(
        (&again["written"], &again["removed"]),
        (&json!([]), &json!([]))
    );
    // The first `sync --global` also generates the global file and links it; the next is up
    // to date.
    let file = m.path("data/rolesmith/global/AGENTS.md");
    let o = m.rolesmith(&["sync", "--global"]);
    let file = file.display();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        format!(
            "felix/app-store-releaser at {first} into claude-code\nwrote {file}\nlinked ~/.claude/CLAUDE.md to {file}\nlinked ~/.codex/AGENTS.md to {file}\n- asc: its check passes, left alone\n"
        )
    );
    let o = m.rolesmith(&["sync", "--global"]);
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        format!(
            "felix/app-store-releaser at {first} into claude-code\nup to date\n- asc: its check passes, left alone\n"
        )
    );
    assert_eq!(snapshot(&project), before);
}

#[test]
fn global_status_and_update_follow_the_source_and_leave_the_project_alone() {
    let (m, lib, first, project) = setup();
    let home = m.path("home");
    m.json_in(Some(&project), USE);
    let before = snapshot(&project);

    let mut out = m.json_in(Some(&project), &["status", "--global"]);
    let global = out.as_object_mut().unwrap().remove("global").unwrap();
    assert_eq!(
        global["drift"].as_array().unwrap().len(),
        3,
        "never synced: {global}"
    );
    assert_eq!(
        out,
        json!({ "project": null, "roles": [{ "name": "app-store-releaser", "source": "felix", "served_by": "felix",
                 "rev": first, "main": first, "behind": 0, "ahead": 0, "requires": [], "drift": [] }] })
    );

    lib.write(
        "roles/app-store-releaser/core.md",
        "# Core\n\nSecond rule.\n",
    );
    let second = m.publish(&lib, "second");
    m.json(&["source", "update"]);
    std::fs::write(home.join(CORE), "edited by hand\n").unwrap();
    let role = &m.json_in(Some(&project), &["status", "--global"])["roles"][0];
    assert_eq!(
        (&role["main"], &role["behind"], &role["drift"]),
        (&json!(second), &json!(1), &json!([CORE]))
    );

    let out = m.json_in(
        Some(&project),
        &["update", "app-store-releaser", "--global"],
    );
    assert_eq!(out["roles"][0]["rev"], second.as_str());
    assert_eq!(out["written"], json!([SKILL, CORE]));
    let core = std::fs::read_to_string(home.join(CORE)).unwrap();
    assert!(
        core.contains("Second rule.") && core.contains(&second),
        "{core}"
    );
    let record = std::fs::read_to_string(m.path("data/rolesmith/global.toml")).unwrap();
    assert!(record.contains(&format!("rev = \"{second}\"")), "{record}");
    let role = &m.json_in(Some(&project), &["status", "--global"])["roles"][0];
    assert_eq!((&role["behind"], &role["drift"]), (&json!(0), &json!([])));

    let o = m.rolesmith_in(Some(&project), &["update", "rust-cli", "--global"], "");
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o)
            .contains("global.toml records no role rust-cli (it records: app-store-releaser)"),
        "{}",
        stderr(&o)
    );
    assert_eq!(snapshot(&project), before);
    assert!(!project.join("rolesmith.toml").exists());
}

#[test]
fn global_remove_leaves_home_as_it_was_and_source_remove_waits_for_it() {
    let (m, _lib, _, project) = setup();
    let home = m.path("home");
    let data = m.path("data/rolesmith");
    let (home_before, project_before) = (snapshot(&home), snapshot(&project));
    m.json_in(Some(&project), USE);

    let o = m.rolesmith(&["--json", "source", "remove", "felix"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        stderr(&o).contains(
            "source felix is recorded by 1 record(s); `rolesmith remove` its roles there first:\n  --global: app-store-releaser"
        ),
        "{}",
        stderr(&o)
    );
    let doc: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(
        doc["error"]["projects"],
        json!([{ "project": null, "roles": ["app-store-releaser"] }])
    );
    assert!(data.join("sources/felix").is_dir());

    let o = m.rolesmith_in(
        Some(&project),
        &["remove", "app-store-releaser", "--global"],
        "",
    );
    assert_eq!(o.status.code(), Some(0), "{}", stderr(&o));
    let human = String::from_utf8(o.stdout).unwrap();
    assert!(
        human.starts_with("no roles in global.toml\nremoved ") && !human.contains("up to date"),
        "{human}"
    );
    assert_eq!(snapshot(&home), home_before);
    assert!(!data.join("global.toml").exists());
    assert!(!data.join("global.manifest.json").exists());
    assert_eq!(snapshot(&project), project_before);

    assert_eq!(m.json(&["source", "remove", "felix"])["removed"], "felix");
}

#[test]
fn a_global_install_does_not_overwrite_a_skill_rolesmith_did_not_generate() {
    let (m, _lib, _, project) = setup();
    let home = m.path("home");
    std::fs::create_dir_all(home.join(CORE).parent().unwrap()).unwrap();
    std::fs::write(home.join(CORE), "the user's own\n").unwrap();
    let o = m.rolesmith_in(Some(&project), USE, "");
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("will not overwrite"), "{}", stderr(&o));
    assert_eq!(
        std::fs::read_to_string(home.join(CORE)).unwrap(),
        "the user's own\n"
    );
    assert!(
        !m.path("data/rolesmith/global.toml").exists(),
        "the record is put back"
    );
}

/// A `brew` that records each call's arguments in `<machine>/brew/calls` and answers only
/// `brew --repository`, with `<machine>/brew`; anything else fails, so a test sees any other use.
const BREW_STANDIN: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$BREW_STANDIN/calls"
if [ "$*" = "--repository" ]; then
    echo "$BREW_STANDIN"
    if [ -e "$BREW_STANDIN/fails" ]; then exit 1; fi
    exit 0
fi
echo "the stand-in brew answers only --repository" >&2
exit 1
"#;

const GLOBAL_TEXT: &str = "# Felix's agents\n\nAnswer in Chinese.\n";

/// The setup of [`setup`], with the library also holding `global.md` and naming the tap
/// `fake/tap`, and brew's clone of that tap holding four formulas: one marked for agents with its
/// when-to-use line, one unmarked, one marked but disabled, and one marked that the library names
/// under `unlisted`; a cask marked too.
fn setup_global() -> (Machine, String) {
    let (m, lib, _, _) = setup();
    lib.write("global.md", GLOBAL_TEXT);
    lib.write(
        "library.toml",
        "name = \"felix\"\ntaps = [\"fake/tap\"]\nunlisted = [\"books\"]\n",
    );
    let rev = m.publish(&lib, "global text and taps");
    m.json(&["source", "update"]);

    let brew = m.path("bin/brew");
    std::fs::write(&brew, BREW_STANDIN).unwrap();
    std::fs::set_permissions(&brew, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let tap = m.path("brew/Library/Taps/fake/homebrew-tap");
    let formula = |name: &str, lines: &str| {
        std::fs::create_dir_all(tap.join("Formula")).unwrap();
        std::fs::write(
            tap.join(format!("Formula/{name}.rb")),
            format!("class X < Formula\n{lines}  desc \"The {name} formula\"\nend\n"),
        )
        .unwrap();
    };
    formula(
        "slowtests",
        "  # audience: agent\n  # agent-when: Use when a repo's tests are slow\n",
    );
    formula("plain", "");
    formula(
        "retired",
        "  # audience: agent\n  disable! date: \"2026-01-01\", because: :unmaintained\n",
    );
    formula("books", "  # audience: agent\n");
    std::fs::create_dir_all(tap.join("Casks")).unwrap();
    std::fs::write(
        tap.join("Casks/app.rb"),
        "cask \"app\" do\n  # audience: agent\nend\n",
    )
    .unwrap();
    m.git(&tap, &["init", "--quiet", "-b", "main"]);
    m.git(&tap, &["add", "-A"]);
    m.git(&tap, &["commit", "--quiet", "-m", "formulas"]);
    (m, rev)
}

/// Run `rolesmith --json <args>` where no network can be reached: git may use only local
/// repositories and every proxy points at a closed port. Answers its exit code and document.
fn offline(m: &Machine, args: &[&str]) -> (Option<i32>, Value, String) {
    let o = offline_human(m, &[&["--json"], args].concat());
    let doc = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    (o.status.code(), doc, stderr(&o))
}

/// [`offline`], printing human text.
fn offline_human(m: &Machine, args: &[&str]) -> std::process::Output {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_rolesmith"));
    cmd.args(args);
    m.env(&mut cmd);
    cmd.env("BREW_STANDIN", m.path("brew"))
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1");
    for proxy in [
        "http_proxy",
        "https_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
    ] {
        cmd.env(proxy, "http://127.0.0.1:9");
    }
    cmd.output().unwrap()
}

fn global_file(m: &Machine) -> std::path::PathBuf {
    m.path("data/rolesmith/global/AGENTS.md")
}

#[test]
fn sync_global_generates_the_whole_global_file_from_the_libraries_and_the_tap_offline() {
    let (m, rev) = setup_global();
    let file = global_file(&m);

    let (code, out, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        out["global"],
        json!({ "file": file.to_str().unwrap(), "written": true,
                "linked": ["~/.claude/CLAUDE.md", "~/.codex/AGENTS.md"],
                "adopted": [], "untapped": [] })
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let tap_rev = m.git(
        &m.path("brew/Library/Taps/fake/homebrew-tap"),
        &["rev-parse", "HEAD"],
    );
    let first = text.lines().next().unwrap();
    assert!(
        first.starts_with(&format!(
            "<!-- Generated by rolesmith from felix@{rev}, tap fake/tap@{tap_rev}. Do not edit it"
        )) && first.contains("then run `rolesmith sync --global`"),
        "{first}"
    );
    let at = |s: &str| {
        text.find(s)
            .unwrap_or_else(|| panic!("{s} is not in:\n{text}"))
    };
    assert!(
        at(GLOBAL_TEXT)
            < at("## Roles\n\n- felix/app-store-releaser: The app-store-releaser of felix\n")
    );
    assert!(
        at("## Roles")
            < at("## Tools\n\nBefore a task one of these tools covers, run `<tool> --help`")
    );
    assert!(at("- slowtests: Use when a repo's tests are slow\n") < at("## rolesmith"));
    assert!(
        at("## rolesmith") < at("run `rolesmith sync`")
            && at("rolesmith sync") < at("Run `rolesmith doctor <role>`")
    );
    for absent in ["plain", "retired", "books", "app"] {
        assert!(!text.contains(&format!("- {absent}")), "{absent}:\n{text}");
    }
    for link in [".claude/CLAUDE.md", ".codex/AGENTS.md"] {
        assert_eq!(std::fs::read_link(m.path("home").join(link)).unwrap(), file);
    }
    // brew was asked only where its repository is: nothing reached the network.
    assert_eq!(
        std::fs::read_to_string(m.path("brew/calls")).unwrap(),
        "--repository\n"
    );

    let (code, again, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        (
            &again["global"]["written"],
            &again["global"]["linked"],
            &again["written"]
        ),
        (&json!(false), &json!([]), &json!([]))
    );
    let human = String::from_utf8(offline_human(&m, &["sync", "--global"]).stdout).unwrap();
    assert!(
        human.contains("up to date\n") && !human.contains("wrote"),
        "{human}"
    );

    // A link put back alone is a change, not up to date.
    std::fs::remove_file(m.path("home/.codex/AGENTS.md")).unwrap();
    let human = String::from_utf8(offline_human(&m, &["sync", "--global"]).stdout).unwrap();
    assert!(
        human.contains("linked ~/.codex/AGENTS.md") && !human.contains("up to date"),
        "{human}"
    );

    // A path that cannot be read is refused, never taken to be missing.
    std::fs::remove_dir_all(m.path("home/.claude")).unwrap();
    std::fs::write(m.path("home/.claude"), "a file where a directory goes\n").unwrap();
    let (code, _, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(1), "{err}");
    assert!(
        err.contains("cannot read") && err.contains(".claude/CLAUDE.md"),
        "{err}"
    );
}

#[test]
fn a_tap_not_tapped_is_named_never_fetched_and_doctor_global_finds_it() {
    let (m, rev) = setup_global();
    std::fs::remove_dir_all(m.path("brew/Library/Taps/fake")).unwrap();
    // A source whose clone is gone is recorded beside the sound one.
    let sources = m.path("config/rolesmith/sources.toml");
    let record = std::fs::read_to_string(&sources).unwrap();
    std::fs::write(
        &sources,
        record + "\n[source.gone]\nurl = \"https://example.com/gone.git\"\n",
    )
    .unwrap();
    let (code, out, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out["global"]["untapped"], json!(["fake/tap"]));
    let text = std::fs::read_to_string(global_file(&m)).unwrap();
    assert!(
        text.starts_with(&format!(
            "<!-- Generated by rolesmith from felix@{rev}, gone (no main), tap "
        )),
        "a source with no main is named, and nothing of it read: {text}"
    );
    assert!(
        text.lines()
            .next()
            .unwrap()
            .contains("tap fake/tap (not tapped)"),
        "{text}"
    );
    assert!(
        text.contains("`brew tap fake/tap`, then `rolesmith sync --global`"),
        "{text}"
    );

    // A brew that fails is not believed, whatever it printed.
    std::fs::create_dir_all(m.path("brew/Library/Taps/fake/homebrew-tap/Formula")).unwrap();
    std::fs::write(m.path("brew/fails"), "").unwrap();
    let (_, out, _) = offline(&m, &["sync", "--global"]);
    assert_eq!(out["global"]["untapped"], json!(["fake/tap"]));

    let (code, doc, err) = offline(&m, &["doctor", "--global"]);
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(
        doc["error"]["missing"],
        json!([{ "kind": "tap", "name": "fake/tap",
                 "reason": "not tapped here, so the global file lists none of its tools",
                 "fix": "brew tap fake/tap && rolesmith sync --global" }])
    );
}

#[test]
fn sync_global_refuses_links_that_point_elsewhere_unless_adopt_moves_them_aside() {
    let (m, _) = setup_global();
    let home = m.path("home");
    let file = global_file(&m);
    std::fs::create_dir_all(home.join("dotfiles")).unwrap();
    std::fs::write(home.join("dotfiles/CLAUDE.md"), "# hand-written\n").unwrap();
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::os::unix::fs::symlink(
        home.join("dotfiles/CLAUDE.md"),
        home.join(".claude/CLAUDE.md"),
    )
    .unwrap();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    std::fs::write(home.join(".codex/AGENTS.md"), "# codex's own\n").unwrap();
    let before = snapshot(&home);

    let (code, doc, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(1));
    assert!(
        err.contains(&format!(
            "~/.claude/CLAUDE.md is a link to {}",
            home.join("dotfiles/CLAUDE.md").display()
        )) && err.contains("~/.codex/AGENTS.md is a file")
            && err.contains("rolesmith sync --global --adopt"),
        "{err}"
    );
    assert_eq!(
        doc["error"]["links"][1],
        json!({ "path": "~/.codex/AGENTS.md", "is": "a file" })
    );
    assert_eq!(snapshot(&home), before, "a refusal changes nothing");
    assert!(
        std::fs::symlink_metadata(home.join(".claude/CLAUDE.md"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!file.exists());
    assert!(!m.path("data/rolesmith/global.manifest.json").exists());

    let (code, out, err) = offline(&m, &["sync", "--global", "--adopt"]);
    assert_eq!(code, Some(0), "{err}");
    let adopted = out["global"]["adopted"].as_array().unwrap();
    assert_eq!(adopted.len(), 2, "{out}");
    for (a, rel) in adopted
        .iter()
        .zip([".claude/CLAUDE.md", ".codex/AGENTS.md"])
    {
        assert_eq!(a["path"], format!("~/{rel}"));
        let to = a["to"].as_str().unwrap();
        assert!(
            to.starts_with(&format!("{}.rolesmith-adopted-", home.join(rel).display())),
            "{to}"
        );
        assert_eq!(std::fs::read_link(home.join(rel)).unwrap(), file);
    }
    // The old link is kept as a link, still to what it pointed at; the file as it was.
    let kept = adopted[0]["to"].as_str().unwrap();
    assert_eq!(
        std::fs::read_link(kept).unwrap(),
        home.join("dotfiles/CLAUDE.md")
    );
    assert_eq!(
        std::fs::read_to_string(adopted[1]["to"].as_str().unwrap()).unwrap(),
        "# codex's own\n"
    );
}

#[test]
fn status_global_names_a_hand_edit_and_a_replaced_link_as_drift() {
    let (m, _) = setup_global();
    let home = m.path("home");
    let file = global_file(&m);
    let (code, _, err) = offline(&m, &["sync", "--global"]);
    assert_eq!(code, Some(0), "{err}");
    let (_, clean, _) = offline(&m, &["status", "--global"]);
    assert_eq!(clean["global"]["drift"], json!([]));

    std::fs::write(
        &file,
        std::fs::read_to_string(&file).unwrap() + "my own line\n",
    )
    .unwrap();
    std::fs::remove_file(home.join(".codex/AGENTS.md")).unwrap();
    std::os::unix::fs::symlink(home.join("elsewhere.md"), home.join(".codex/AGENTS.md")).unwrap();
    let (code, doc, err) = offline(&m, &["status", "--global"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        doc["global"]["drift"],
        json!([
            { "path": file.to_str().unwrap(), "why": "differs from what `rolesmith sync --global` generates" },
            { "path": "~/.codex/AGENTS.md",
              "why": format!("links to {}, not the global file", home.join("elsewhere.md").display()) }
        ])
    );
}
