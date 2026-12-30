//! The release workflow keeps its rules, and a version tag that doesn't fit the code is refused.
#![allow(
    clippy::unwrap_used,
    reason = "its helpers are test code too, and a panic is a failed test"
)]

mod common;

use common::{read, repo_files};
use std::path::{Path, PathBuf};
use std::process::Command;

fn workflow(file: &str) -> String {
    read(file).replace('\r', "")
}

/// The part that builds, and the part that may publish.
fn check(text: &str) -> Result<(), String> {
    let (build, publish) = text.split_once("\n  publish:\n").ok_or("no publish job")?;
    let must = |ok: bool, what: &str| if ok { Ok(()) } else { Err(what.to_owned()) };
    must(
        text.contains("\non:\n  push:\n    tags: [\"v*\"]\n  workflow_dispatch:\n"),
        "it starts for something else",
    )?;
    must(text.contains("\npermissions: {}\n"), "rights for every job")?;
    must(!build.contains(": write"), "the build may change something")?;
    must(
        build.contains("tools/check-release.ps1"),
        "the tag isn't checked",
    )?;
    let exact = build
        .split("toolchain: \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .is_some_and(|v| v.split('.').count() == 3 && !v.contains(|c: char| c.is_alphabetic()));
    must(exact, "no exact Rust version")?;
    must(!text.contains("cache"), "files from another run")?;
    must(
        build.contains("Get-FileHash") && build.contains("INNO_SHA256: "),
        "Inno Setup isn't checked",
    )?;
    must(
        publish.contains("    if: github.event_name == 'push' && github.ref_type == 'tag'\n"),
        "it can publish without a tag",
    )?;
    must(
        ["checkout", "cargo", ".ps1", "setup.exe /"]
            .iter()
            .all(|w| !publish.contains(w)),
        "the publish job runs the repo's code",
    )?;
    must(publish.contains("sha256sum -c"), "the files aren't checked")?;
    must(publish.contains(" --draft "), "it publishes at once")?;
    must(!publish.contains("${{ github.ref"), "a tag's name as code")
}

#[test]
fn the_release_workflow_keeps_every_rule() {
    check(&workflow(".github/workflows/release.yml")).unwrap();
}

#[test]
fn a_release_workflow_that_breaks_a_rule_is_refused() {
    let good = workflow(".github/workflows/release.yml");
    for (old, new) in [
        ("tags: [\"v*\"]", "branches: [main]"),
        ("permissions: {}", "permissions: write-all"),
        ("      contents: read", "      contents: write"),
        ("tools/check-release.ps1", "tools/other.ps1"),
        ("toolchain: \"", "toolchain: \"stable\" # \""),
        ("Get-FileHash", "Get-Item"),
        ("    if: github.event_name", "    # github.event_name"),
        ("sha256sum -c", "echo"),
        (" --draft ", " "),
        ("cd release", "cd release; cargo build"),
    ] {
        assert!(good.contains(old), "{old}");
        assert!(check(&good.replace(old, new)).is_err(), "{old} -> {new}");
    }
}

/// A name like `v4` can be moved to other code later. A commit can't.
#[test]
fn every_action_is_pinned_to_a_commit() {
    let mut checked = 0;
    let files = repo_files();
    for file in files.iter().filter(|f| f.starts_with(".github/workflows/")) {
        for used in workflow(file).split("uses: ").skip(1) {
            let line = used.lines().next().unwrap();
            let commit = line.split(['@', ' ']).nth(1).unwrap();
            let pinned = commit.len() == 40 && commit.chars().all(|c| c.is_ascii_hexdigit());
            assert!(pinned && line.contains(" # "), "{file}: {line}");
            checked += 1;
        }
    }
    assert!(checked > 10, "only {checked} found");
}

/// A small repository of its own, so nothing here touches the real one.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str, version: &str, changelog: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("tabnest-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let repo = Self(folder);
        let manifest = format!("[workspace.package]\nversion = \"{version}\"\n");
        std::fs::write(repo.0.join("Cargo.toml"), manifest).unwrap();
        std::fs::write(repo.0.join("CHANGELOG.md"), changelog).unwrap();
        // Beside the code, like the real one, because it finds the code from its own place.
        std::fs::create_dir(repo.0.join("tools")).unwrap();
        let script = read("tools/check-release.ps1");
        std::fs::write(repo.0.join("tools/check-release.ps1"), script).unwrap();
        repo.git(&["init", "-q"]);
        repo.commit();
        repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo
    }

    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=none"])
            .args(args)
            .current_dir(&self.0)
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "test"]);
    }

    /// The release notes, or why the tag was refused.
    fn check(&self, tag: &str) -> Result<String, String> {
        let notes = self.0.join("notes.md");
        let done = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(self.0.join("tools/check-release.ps1"))
            .args(["-Tag", tag, "-Notes"])
            .arg(&notes)
            .output()
            .unwrap();
        if done.status.success() {
            Ok(std::fs::read_to_string(notes).unwrap())
        } else {
            assert!(!Path::new(&notes).exists(), "refused, but wrote the notes");
            Err(String::from_utf8_lossy(&done.stdout).into_owned())
        }
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const CHANGELOG: &str = "# Changelog\n\n## Not released yet\n\n- Later\n\n## 0.9.0 (2027-01-05)\n\n\
    - Tabs \u{2b50}\n\n## 0.8.0\n\n- Old\n";

#[test]
fn a_fitting_tag_gives_the_notes_of_that_version() {
    let notes = Repo::new("fits", "0.9.0", CHANGELOG)
        .check("v0.9.0")
        .unwrap();
    assert!(notes.contains("- Tabs \u{2b50}"), "{notes}");
    assert!(
        !notes.contains("Later") && !notes.contains("Old"),
        "{notes}"
    );
    assert!(notes.contains("SHA256SUMS.txt"), "{notes}");
}

#[test]
fn a_tag_that_does_not_fit_is_refused() {
    let repo = Repo::new("tags", "0.9.0", CHANGELOG);
    for tag in [
        "v0.9.1",
        "0.9.0",
        "v0.9",
        "v0.9.0-rc1",
        "V0.9.0",
        "v0.9.0;x",
    ] {
        let why = repo.check(tag).unwrap_err();
        assert!(why.contains("Refused"), "{tag}: {why}");
    }
    let why = Repo::new("notes", "0.9.1", CHANGELOG).check("v0.9.1");
    assert!(why.unwrap_err().contains("CHANGELOG.md"));
}

#[test]
fn a_commit_that_is_not_on_main_is_refused() {
    let repo = Repo::new("branch", "0.9.0", CHANGELOG);
    repo.commit();
    assert!(repo.check("v0.9.0").unwrap_err().contains("main"));
}
