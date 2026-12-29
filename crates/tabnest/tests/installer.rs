//! The rules for `installer/tabnest.iss`. It writes to the registry and deletes files, so a change that
//! breaks one of these must fail at once. It is only read here, never run.

mod common;

use common::{read, root};

const SCRIPT: &str = "installer/tabnest.iss";

/// The script without comments, line by line.
fn lines() -> Vec<String> {
    let text = read(SCRIPT);
    let lines = text.lines().map(str::trim);
    let used = lines.filter(|l| !l.is_empty() && !l.starts_with(';') && !l.starts_with('{'));
    used.map(str::to_owned).collect()
}

/// The lines of one section.
fn section(name: &str) -> Vec<String> {
    let title = format!("[{name}]");
    let all = lines();
    let after = all.iter().skip_while(|l| **l != title).skip(1);
    after.take_while(|l| !l.starts_with('[')).cloned().collect()
}

#[test]
fn it_installs_for_one_user_without_administrator_rights() {
    let setup = section("Setup");
    for rule in [
        "PrivilegesRequired=lowest",
        r"DefaultDirName={localappdata}\Programs\TabNest",
        "DisableDirPage=yes",
    ] {
        assert!(setup.iter().any(|line| line == rule), "{rule}");
    }
    let text = lines().join("\n").to_lowercase();
    for word in [
        "privilegesrequiredoverridesallowed",
        "hklm",
        "hka",
        "hkcr",
        "hkey_local_machine",
        "{common",
        "{auto",
        "{sys",
        "{win",
        "{pf",
        "runas",
        "shellexec",
    ] {
        assert!(!text.contains(word), "{word}");
    }
}

#[test]
fn it_never_closes_other_programs() {
    let setup = section("Setup");
    for rule in ["CloseApplications=no", "RestartApplications=no"] {
        assert!(setup.iter().any(|line| line == rule), "{rule}");
    }
    let text = lines().join("\n").to_lowercase();
    for word in [
        "taskkill",
        "explorer.exe",
        "restartreplace",
        "alwaysrestart",
    ] {
        assert!(!text.contains(word), "{word}");
    }
    // The only thing it runs by itself asks TabNest to quit.
    let code = section("Code").join("\n");
    assert_eq!(code.matches("Exec(").count(), 1);
    assert!(code.contains("Exec(Path, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code)"));
    assert!(read("crates/tabnest/src/main.rs").contains(r#"only == "quit""#));
}

/// Both ways, `TabNest` puts every folder window back before its file is replaced or removed.
#[test]
fn it_stops_if_tabnest_does_not_quit() {
    let code = section("Code").join("\n");
    let part = |name: &str| {
        let (_, after) = code.split_once(&format!("function {name}")).unwrap();
        after.split("\nend;").next().unwrap().to_owned()
    };
    let install = part("PrepareToInstall");
    assert!(install.contains("if not QuitTabNest("));
    assert!(install.contains("Result := 'TabNest is still running"));
    let uninstall = part("InitializeUninstall");
    assert!(uninstall.contains("Result := (not FileExists(Installed)) or QuitTabNest(Installed);"));
}

#[test]
fn it_deletes_only_what_tabnest_made() {
    let mut names: Vec<_> = section("UninstallDelete")
        .iter()
        .map(|line| {
            let name = line.split("Name: ").nth(1).unwrap().trim_matches('"');
            let kind = line.split(';').next().unwrap();
            let folder = name == r"{localappdata}\TabNest";
            assert_eq!(kind == "Type: dirifempty", folder, "{line}");
            assert_eq!(kind == "Type: files", !folder, "{line}");
            name.strip_prefix(r"{localappdata}\TabNest")
                .unwrap()
                .trim_start_matches('\\')
                .to_owned()
        })
        .collect();
    names.sort();
    let made = [
        "",
        "recovery.tmp",
        "recovery.txt",
        "settings.tmp",
        "settings.txt",
        "tabnest.lock",
    ];
    assert_eq!(names, made);
    // The program's own names for them.
    for (file, name) in [
        ("tabnest-core/src/recovery.rs", "recovery.txt"),
        ("tabnest-core/src/settings.rs", "settings.txt"),
        ("tabnest/src/session.rs", "tabnest.lock"),
    ] {
        let source = read(&format!("crates/{file}"));
        assert!(source.contains(&format!("\"{name}\"")), "{file}");
    }
    let text = lines().join("\n");
    for word in [
        "filesandordirs",
        "recursesubdirs",
        "DelTree",
        "DeleteFile",
        "RemoveDir",
        "[InstallDelete]",
        "*",
    ] {
        assert!(!text.contains(word), "{word}");
    }
}

/// The value is written and removed in the same place, and in the same form, as by the program.
#[test]
fn it_changes_the_same_registry_value_as_the_program() {
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let switches = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    let program = read("crates/tabnest-win/src/startup.rs");
    assert!(program.contains(&format!("r\"{run}\"")));
    assert!(program.contains(&format!("r\"{switches}\"")));
    let written = section("Registry");
    let line = format!(
        "Root: HKCU; Subkey: \"{run}\"; ValueType: string; ValueName: \"TabNest\"; \
         ValueData: \"\"\"{{app}}\\tabnest.exe\"\"\"; Tasks: startup"
    );
    assert_eq!(written, [line]);

    let code = section("Code").join("\n");
    assert!(code.contains(&format!("RunKey = '{run}';")));
    assert!(code.contains(&format!("SwitchKey = '{switches}';")));
    let removed: Vec<_> = code.lines().filter(|l| l.contains("RegDelete")).collect();
    assert_eq!(
        removed,
        [
            "RegDeleteValue(HKCU, RunKey, 'TabNest');",
            "RegDeleteValue(HKCU, SwitchKey, 'TabNest');"
        ]
    );
    // Not if another copy wrote it.
    let (check, _) = code.split_once("RegDeleteValue").unwrap();
    assert!(check.contains("CompareText(Command, '\"' + ExpandConstant('{app}\\tabnest.exe')"));
    for word in ["RegWrite", "RegDeleteKey"] {
        assert!(!code.contains(word), "{word}");
    }
}

#[test]
fn it_accepts_the_same_windows_version_as_the_program() {
    let build = tabnest_core::support::SUPPORTED_BUILD;
    let setup = section("Setup");
    for rule in [
        format!("MinVersion=10.0.{build}"),
        format!("OnlyBelowVersion=10.0.{}", build + 1),
    ] {
        assert!(setup.contains(&rule), "{rule}");
    }
}

/// `tools/ui-harness` draws it. Copy `out/tabnest.ico` here if the icon changes.
#[test]
fn its_icon_is_the_programs_icon() {
    let icon = std::fs::read(root().join("installer/tabnest.ico")).unwrap();
    assert!(icon == tabnest_core::icon::file(), "copy the new one");
}
