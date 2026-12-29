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
    for file in ["README.md", "CLAUDE.md"] {
        let text = read(file);
        assert!(text.contains("build.ps1"), "{file}");
        for part in text.split(" -p ").skip(1) {
            let name = part.split([' ', '`', '\n', '\r']).next().unwrap();
            let manifest = root().join("crates").join(name).join("Cargo.toml");
            assert!(manifest.exists(), "{file} names the crate {name}");
        }
        for part in text.split(" --test ").skip(1) {
            let name = part.split([' ', '`', '\n', '\r']).next().unwrap();
            let source = root().join(format!("crates/tabnest/tests/{name}.rs"));
            assert!(source.exists(), "{file} names the test {name}");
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
    for item in ["Move to its own window", "Quit TabNest"] {
        assert!(read("README.md").contains(&format!("**{item}**")), "{item}");
        assert!(menu.contains(&format!("\"{item}\"")), "{item}");
    }
}

#[test]
fn readme_names_the_supported_windows_build() {
    let build = tabnest_core::support::SUPPORTED_BUILD.to_string();
    assert!(read("README.md").contains(&build));
}
