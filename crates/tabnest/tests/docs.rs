//! Fails when the docs mention commands, files or limits that don't exist.

mod common;

use common::{read, repo_files, root};
use std::path::Path;

fn markdown_files() -> Vec<String> {
    repo_files()
        .into_iter()
        .filter(|f| Path::new(f).extension().is_some_and(|e| e == "md"))
        .collect()
}

#[test]
fn links_between_docs_work() {
    let mut checked = 0;
    for file in markdown_files() {
        let folder = root().join(&file).parent().unwrap().to_path_buf();
        for part in read(&file).split("](").skip(1) {
            let target = part.split([')', '#']).next().unwrap();
            if target.is_empty() || target.contains("://") {
                continue;
            }
            assert!(folder.join(target).exists(), "{file} links to {target}");
            checked += 1;
        }
    }
    assert!(checked > 3, "only {checked} links found");
}

#[test]
fn commands_in_the_guides_exist() {
    let manifests: Vec<String> = repo_files()
        .into_iter()
        .filter(|f| f.ends_with("/Cargo.toml"))
        .collect();
    // The folder of the package with this name.
    let find = |name: &str| {
        let line = format!("name = \"{name}\"");
        let is_it = |f: &&String| read(f).lines().take(2).any(|l| l == line);
        let manifest = manifests.iter().find(is_it)?;
        manifest.strip_suffix("/Cargo.toml").map(str::to_owned)
    };
    for file in ["README.md", "CLAUDE.md"] {
        let text = read(file);
        assert!(text.contains("build.ps1"), "{file}");
        let word = |part: &str| part.split([' ', '`']).next().unwrap().to_owned();
        for line in text.lines() {
            let mut its_crate = None;
            for part in line.split(" -p ").skip(1) {
                let name = word(part);
                its_crate = find(&name);
                assert!(its_crate.is_some(), "{file} names the crate {name}");
                for feature in line.split("--features ").skip(1).map(word) {
                    let manifest = read(&format!("{}/Cargo.toml", its_crate.as_ref().unwrap()));
                    let known = manifest.contains(&format!("\n{feature} = ["));
                    assert!(known, "{file} names the feature {feature}");
                }
            }
            for part in line.split(" --test ").skip(1) {
                let name = word(part);
                let its_crate = its_crate.as_deref().expect("a test needs its crate");
                let source = root().join(format!("{its_crate}/tests/{name}.rs"));
                assert!(source.exists(), "{file} names the test {name}");
            }
        }
    }
}

#[test]
fn guides_run_the_same_checks_as_the_build_and_ci() {
    let checks = [
        "cargo fmt --all --check",
        "cargo clippy --workspace --all-targets --all-features --locked -- -D warnings",
        "cargo test --workspace --locked",
    ];
    for file in ["CLAUDE.md", "build.ps1", ".github/workflows/ci.yml"] {
        let text = read(file);
        for check in checks {
            assert!(text.contains(check), "{file} lacks {check}");
        }
    }
}

#[test]
fn menu_items_in_the_readme_exist() {
    let menu = read("crates/tabnest-win/src/menu.rs").replace('&', "");
    for item in [
        "Move to its own window",
        "Choose an emoji",
        "Remove the emoji",
    ] {
        assert!(read("README.md").contains(&format!("**{item}**")), "{item}");
        assert!(menu.contains(&format!("\"{item}\"")), "{item}");
    }
    assert!(
        !menu.contains("Quit TabNest"),
        "quitting is only at the icon"
    );
    let tray = read("crates/tabnest-win/src/tray.rs").replace('&', "");
    for item in [
        "Open folders as tabs",
        "Start with Windows",
        "Pause",
        "Resume",
        "Quit TabNest",
    ] {
        assert!(read("README.md").contains(&format!("**{item}**")), "{item}");
        assert!(tray.contains(&format!("\"{item}\"")), "{item}");
    }
}

/// Their licenses ask for a notice, which the installer puts beside the program.
#[test]
fn the_notices_name_every_project_in_the_program() {
    // These four only run while it is built.
    let build_only = ["proc-macro2", "quote", "syn", "unicode-ident"];
    let lock = read("Cargo.lock").replace('\r', "");
    let names = lock.split("\nname = \"").skip(1);
    for name in names.map(|rest| rest.split('"').next().unwrap()) {
        let known = name == "windows"
            || name.starts_with("windows-")
            || name.starts_with("tabnest")
            || build_only.contains(&name);
        assert!(known, "add {name} to THIRD-PARTY.txt, and then here");
    }
    let notices = read("THIRD-PARTY.txt");
    for holder in ["Microsoft", "The Rust Project", "Amanieu", "Alex Crichton"] {
        assert!(notices.contains(holder), "{holder}");
    }
}

/// People read it when something has gone wrong, so what they look for must be what the program says.
#[test]
fn the_recovery_guide_quotes_real_messages_and_places() {
    let guide = read("docs/recovery.md");
    let program = read("crates/tabnest/src/main.rs");
    let messages: Vec<_> = guide
        .lines()
        .filter_map(|line| line.strip_prefix("| TabNest "))
        .map(|line| line.split(" | ").next().unwrap())
        .collect();
    assert_eq!(messages.len(), 4, "{messages:?}");
    for message in messages {
        assert!(
            program.contains(&format!("\"TabNest {message}")),
            "{message}"
        );
    }
    let installer = read("installer/tabnest.iss");
    let id = installer.split("AppId={").nth(1).unwrap();
    let id = id.lines().next().unwrap();
    assert!(guide.contains(&format!("`{id}_is1`")), "{id}");
    for key in [
        r"Explorer\StartupApproved\Run",
        r"%LOCALAPPDATA%\Programs\TabNest",
    ] {
        assert!(guide.contains(key), "{key}");
    }
}

/// Also after a release: a new version needs its own heading.
#[test]
fn the_changelog_describes_this_version() {
    let heading = format!("\n## {} (", env!("CARGO_PKG_VERSION"));
    assert!(read("CHANGELOG.md").contains(&heading), "{heading}");
}

#[test]
fn readme_names_the_supported_windows_build() {
    let build = tabnest_core::support::SUPPORTED_BUILD.to_string();
    assert!(read("README.md").contains(&build));
}
