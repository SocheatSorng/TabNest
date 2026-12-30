//! The "Never" rules in `docs/spec.md`, as tests. Never weaken one to make it pass.

mod common;
#[cfg(windows)]
mod exe;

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
const FORBIDDEN_WORDS: [&str; 15] = [
    "WINEVENT_INCONTEXT",
    "HKEY_LOCAL_MACHINE",
    "requireAdministrator",
    "highestAvailable",
    "\"runas\"",
    "std::net",
    "net::",
    "TcpStream",
    "UdpSocket",
    "ToSocketAddrs",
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
        .filter(|f| f == "Cargo.toml" || (f.starts_with("crates/") && !is_a_test(f)))
        .collect();
    assert!(files.iter().any(|f| f == "crates/tabnest/src/main.rs"));
    files
}

/// `crates/<name>/tests/...`, and no other folder of that name.
fn is_a_test(file: &str) -> bool {
    file.split('/').nth(2) == Some("tests")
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
    let exe = exe::bytes();
    let has = |name: &str| exe.windows(name.len()).any(|part| part == name.as_bytes());
    assert!(has("RtlGetVersion"), "import names are not readable");
    for name in FORBIDDEN_CALLS {
        assert!(!has(name), "the exe mentions {name}");
    }
}

/// None of these reaches the network. A new one needs a look at what it is for.
#[cfg(windows)]
#[test]
fn compiled_program_uses_only_these_parts_of_windows() {
    const KNOWN: [&str; 14] = [
        "advapi32.dll",
        "api-ms-win-core-synch-l1-2-0.dll",
        "bcryptprimitives.dll",
        "combase.dll",
        "d2d1.dll",
        "dwmapi.dll",
        "dwrite.dll",
        "gdi32.dll",
        "kernel32.dll",
        "ntdll.dll",
        "ole32.dll",
        "oleaut32.dll",
        "shell32.dll",
        "user32.dll",
    ];
    let exe = exe::Exe::new();
    let used = exe.dlls();
    assert!(used.len() > 5, "{used:?}");
    for dll in used {
        assert!(KNOWN.contains(&dll.as_str()), "the exe uses {dll}");
    }
}

/// Otherwise a `dwmapi.dll` beside the exe, for example in Downloads, would run inside it.
#[cfg(windows)]
#[test]
fn compiled_program_loads_dlls_only_from_windows_itself() {
    const SYSTEM32: u16 = 0x800;
    assert_eq!(exe::Exe::new().load_flags(), SYSTEM32);
}

/// The installer uses the same file, so both look the same.
#[cfg(windows)]
#[test]
fn compiled_program_has_the_icon_in_every_size() {
    // The list of pictures only exists in the exe's resources, not in the copy for the taskbar.
    let mut list = tabnest_core::icon::list_start().to_vec();
    let images = tabnest_core::icon::images();
    for (number, image) in (1u16..).zip(&images) {
        list.extend(image.entry);
        list.extend(number.to_le_bytes());
    }
    let exe = exe::bytes();
    let has = |wanted: &[u8]| exe.windows(wanted.len()).any(|part| part == wanted);
    assert!(images.len() == 8 && has(&list));
}

/// Only for the exe that is given to others: `build.ps1` and CI name it.
#[cfg(windows)]
#[test]
fn released_program_holds_no_personal_paths() {
    if std::env::var_os(exe::RELEASED).is_none() {
        return;
    }
    let text = String::from_utf8_lossy(&exe::bytes()).to_lowercase();
    // Built in pieces, for the test about the repository.
    let folder = [":", "users", ""].join("\\");
    if let Some(at) = text.find(&folder) {
        let from = text.floor_char_boundary(at.saturating_sub(2));
        let to = text.ceil_char_boundary((at + 90).min(text.len()));
        panic!("{:?}", text.get(from..to));
    }
}

#[cfg(windows)]
#[test]
fn compiled_program_asks_for_no_administrator_rights() {
    let exe = exe::bytes();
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
    // Imported, and handled by three windows of TabNest's own. Only the one in `tabs` is sent, and the
    // third time there is a comment.
    let mut mentions = uses("WM_CLOSE");
    mentions.sort();
    let wanted = [("emoji_box", 2), ("strip", 2), ("tabs", 3), ("tray", 2)];
    let wanted =
        wanted.map(|(name, times)| vec![format!("crates/tabnest-win/src/{name}.rs"); times]);
    assert_eq!(mentions, wanted.concat());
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
            let (program, tests) = text
                .split_once("#[cfg(test)]\nmod tests")
                .unwrap_or((&text, "\n}\n"));
            let end = tests.find("\n}\n").unwrap_or(0);
            assert_eq!(
                tests.get(end..),
                Some("\n}\n"),
                "{file}: code after the tests"
            );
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
    for word in [
        "OpenOptions",
        "File::options",
        "create_new",
        "CreateFile",
        "fs::copy",
    ] {
        assert_eq!(uses(word).len(), 0, "{word}");
    }
}

/// With administrator rights it would write files where any program can plant a link.
#[test]
fn it_refuses_to_run_as_administrator() {
    let main = read("crates/tabnest/src/main.rs");
    let refuses = main.find("[] if tabnest_win::version::runs_as_administrator()");
    assert!(refuses.unwrap() < main.find("None => start()").unwrap());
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
