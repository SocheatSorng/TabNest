//! The "Never" rules in `docs/spec.md`, as tests. Never weaken one to make it pass.

mod common;

use common::{read, repo_files};
use std::process::Command;
#[cfg(windows)]
use tabnest_core::support::WindowsVersion;

/// Functions that put code into another program or watch the user's typing and mouse.
const FORBIDDEN_CALLS: [&str; 12] = [
    "SetWindowsHook",
    "CreateRemoteThread",
    "WriteProcessMemory",
    "VirtualAllocEx",
    "VirtualProtectEx",
    "QueueUserAPC",
    "SetThreadContext",
    "NtMapViewOfSection",
    "RegisterRawInputDevices",
    "GetAsyncKeyState",
    "GetKeyboardState",
    "AttachThreadInput",
];

/// In-Explorer events, administrator rights, machine-wide settings and the network.
const FORBIDDEN_WORDS: [&str; 9] = [
    "WINEVENT_INCONTEXT",
    "HKEY_LOCAL_MACHINE",
    "requireAdministrator",
    "highestAvailable",
    "\"runas\"",
    "std::net",
    "Win32_Networking",
    "WinHttp",
    "WinSock",
];

/// Everything that ends up in the program: sources, build scripts, manifests, dependencies.
fn program_files() -> Vec<String> {
    let files: Vec<String> = repo_files()
        .into_iter()
        .filter(|f| f == "Cargo.toml" || (f.starts_with("crates/") && !f.contains("/tests/")))
        .collect();
    assert!(files.iter().any(|f| f == "crates/tabnest/src/main.rs"));
    files
}

#[test]
fn source_never_injects_code_hooks_input_or_uses_the_network() {
    for file in program_files() {
        let text = read(&file);
        for word in FORBIDDEN_CALLS.iter().chain(&FORBIDDEN_WORDS) {
            assert!(!text.contains(word), "{file} contains {word}");
        }
    }
}

/// Checks the compiled program too, so a dependency can't bring one of these in unnoticed.
#[cfg(windows)]
#[test]
fn compiled_program_imports_no_injection_or_input_hooks() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_tabnest")).unwrap();
    let has = |name: &str| exe.windows(name.len()).any(|part| part == name.as_bytes());
    assert!(has("RtlGetVersion"), "import names are not readable");
    for name in FORBIDDEN_CALLS {
        assert!(!has(name), "the exe mentions {name}");
    }
}

#[cfg(windows)]
#[test]
fn compiled_program_asks_for_no_administrator_rights() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_tabnest")).unwrap();
    let text = String::from_utf8_lossy(&exe);
    assert!(text.contains(r#"level="asInvoker""#), "manifest missing");
    assert!(text.contains("PerMonitorV2"), "scaling support missing");
}

/// Closing or moving windows on request is for the desktop tests only.
#[cfg(windows)]
#[test]
fn program_is_built_without_test_hooks() {
    assert!(!tabnest_win::has_test_hooks());
    for file in ["Cargo.toml", "crates/tabnest/Cargo.toml"] {
        assert!(!read(file).contains("test-hooks"), "{file}");
    }
}

#[test]
fn unsafe_code_stays_in_the_windows_crate() {
    for file in [
        "crates/tabnest-core/src/lib.rs",
        "crates/tabnest-e2e/src/lib.rs",
        "crates/tabnest-e2e/src/bin/test-host.rs",
        "crates/tabnest/src/lib.rs",
        "crates/tabnest/src/main.rs",
    ] {
        assert!(read(file).contains("#![forbid(unsafe_code)]"), "{file}");
    }
}

#[test]
fn repository_holds_no_personal_paths() {
    // Built in pieces so this file doesn't match itself.
    let users = ["users", "home"].map(|folder| [format!(r":\{folder}\"), format!("/{folder}/")]);
    for file in repo_files() {
        let text = read(&file).to_lowercase().replace(r"\\", r"\");
        for pattern in users.iter().flatten() {
            assert!(!text.contains(pattern.as_str()), "{file} has {pattern}");
        }
    }
}

#[cfg(windows)]
#[test]
fn program_reports_its_version_and_refuses_other_windows_versions() {
    let output = Command::new(env!("CARGO_BIN_EXE_tabnest"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    let supported = tabnest_win::version::current().is_some_and(WindowsVersion::is_supported);
    assert_eq!(output.status.success(), supported);
}
