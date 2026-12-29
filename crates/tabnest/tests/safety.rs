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
const FORBIDDEN_WORDS: [&str; 11] = [
    "WINEVENT_INCONTEXT",
    "HKEY_LOCAL_MACHINE",
    "requireAdministrator",
    "highestAvailable",
    "\"runas\"",
    "std::net",
    "Win32_Networking",
    "WinHttp",
    "WinSock",
    "WinInet",
    "InternetOpen",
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

/// A window may close only because the user asked for that tab to close.
#[test]
fn windows_are_closed_from_one_place_only() {
    assert_eq!(uses("tabs::close("), ["crates/tabnest/src/app.rs"]);
    // For a tab the user closed, and for the others after a click on the window's own ×.
    assert_eq!(uses(".ask_to_close("), ["crates/tabnest/src/app.rs"; 2]);
    assert_eq!(uses(".close_others("), ["crates/tabnest/src/app.rs"; 2]);
    let app = read("crates/tabnest/src/app.rs");
    assert_eq!(app.matches("self.cross.closed(").count(), 2);
    assert_eq!(uses("WM_CLOSE, WPARAM"), ["crates/tabnest-win/src/tabs.rs"]);
    for word in [
        "SC_CLOSE",
        "EndTask",
        "TerminateProcess",
        ".Quit()",
        "taskkill",
    ] {
        assert!(uses(word).is_empty(), "{word}");
    }
}

/// The program's own source files that use `word`, once for each time.
fn uses(word: &str) -> Vec<String> {
    let mut found = Vec::new();
    for file in program_files() {
        if !file.contains("e2e") && !file.contains("test_hooks") {
            // Tests come last in every file.
            let text = read(&file);
            let program = text
                .split_once("#[cfg(test)]\nmod tests")
                .map_or(text.as_str(), |(program, _)| program);
            let times = program.matches(word).count();
            found.extend(vec![file; times]);
        }
    }
    found
}

/// One value in the user's own startup list, and nothing else.
#[test]
fn the_registry_is_written_in_one_place_only() {
    let place = "crates/tabnest-win/src/startup.rs";
    let program = |word: &str| {
        let text = read(place);
        let (code, _) = text.split_once("#[cfg(test)]").unwrap();
        code.matches(word).count()
    };
    for word in ["RegSetKeyValueW(", "RegDeleteKeyValueW("] {
        assert!(uses(word).iter().all(|file| file == place), "{word}");
        assert_eq!(program(word), 1, "{word}");
    }
    let others = [
        "RegDeleteTree",
        "RegCreateKey",
        "RegOpenKey",
        "RegSetValue",
        "RegDeleteKeyW",
        "RegDeleteKeyEx",
        "RegDeleteValue",
        "SHSetValue",
        "SHDelete",
        "SHRegSet",
    ];
    for word in others {
        assert!(uses(word).is_empty(), "{word}");
    }
}

/// The only program started is the guard. An `explorer.exe` started by us could become the desktop.
#[test]
fn no_other_program_is_started() {
    assert_eq!(uses("Command::new("), ["crates/tabnest/src/session.rs"]);
    assert_eq!(
        uses("ShellExecuteExW(&"),
        ["crates/tabnest-win/src/launch.rs"]
    );
    // Only folders have this verb, so a file that takes a folder's place just now can't run.
    assert_eq!(uses("lpVerb"), ["crates/tabnest-win/src/launch.rs"]);
    assert_eq!(
        uses("lpVerb: w!(\"opennewwindow\")"),
        ["crates/tabnest-win/src/launch.rs"]
    );
    for word in ["ShellExecuteW", "ShellExecuteA", "CreateProcess", "WinExec"] {
        assert!(uses(word).is_empty(), "{word}");
    }
}

/// It writes its own two small files and never deletes one. The uninstaller does that, by name.
#[test]
fn the_program_deletes_no_files() {
    for word in [
        "remove_file",
        "remove_dir",
        "DeleteFile",
        "RemoveDirectory",
        "SHFileOperation",
        "IFileOperation",
    ] {
        assert!(uses(word).is_empty(), "{word}");
    }
    assert_eq!(
        uses("fs::rename("),
        [
            "crates/tabnest-core/src/recovery.rs",
            "crates/tabnest-core/src/settings.rs"
        ]
    );
}

/// Where the tabs are is kept in memory only. Nothing that writes a file or the event log knows it.
#[test]
fn folder_names_are_never_saved() {
    for file in [
        "crates/tabnest-core/src/history.rs",
        "crates/tabnest-core/src/recovery.rs",
        "crates/tabnest-core/src/settings.rs",
        "crates/tabnest/src/session.rs",
        "crates/tabnest-win/src/startup.rs",
    ] {
        for word in ["Location", "parsing_name", "Reopen"] {
            assert!(!read(file).contains(word), "{file} knows {word}");
        }
    }
    // Only while the program is built.
    assert_eq!(uses("fs::write("), ["crates/tabnest/build.rs"]);
    // The third is the empty file that keeps a second copy from starting.
    let mut written = uses("File::create(");
    written.sort();
    assert_eq!(
        written,
        [
            "crates/tabnest-core/src/recovery.rs",
            "crates/tabnest-core/src/settings.rs",
            "crates/tabnest/src/session.rs"
        ]
    );
    assert_eq!(uses("OpenOptions").len(), 0);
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
    // Never without a command here: that would group the folders that are open on this PC.
    let output = Command::new(env!("CARGO_BIN_EXE_tabnest"))
        .arg("version")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    let supported = tabnest_win::version::current().is_some_and(WindowsVersion::is_supported);
    assert_eq!(output.status.success(), supported);
}
