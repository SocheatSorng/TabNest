//! The rules for `installer/tabnest.iss`. It writes to the registry and deletes files, so whatever is not
//! listed here is refused. It is only read here, never run.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in the helpers too, a panic is a failed test"
)]

mod common;

use common::{read, root};

const SCRIPT: &str = "installer/tabnest.iss";

/// Every section, once, in this order.
const SECTIONS: [&str; 8] = [
    "[setup]",
    "[tasks]",
    "[files]",
    "[icons]",
    "[registry]",
    "[run]",
    "[uninstalldelete]",
    "[code]",
];

/// These sections are exactly like this.
const CONTENTS: [(&str, &[&str]); 6] = [
    (
        "[tasks]",
        &[
            r#"Name: "startup"; Description: "Start TabNest with &Windows"; Flags: unchecked; Check: IsFirstInstall"#,
        ],
    ),
    (
        "[files]",
        &[
            r#"Source: "..\target\release\tabnest.exe"; DestDir: "{app}"; Flags: ignoreversion"#,
            r#"Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion"#,
            r#"Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion"#,
        ],
    ),
    (
        "[icons]",
        &[r#"Name: "{userprograms}\TabNest"; Filename: "{app}\tabnest.exe""#],
    ),
    (
        "[registry]",
        &[
            r#"Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "TabNest"; ValueData: """{app}\tabnest.exe"""; Tasks: startup"#,
        ],
    ),
    (
        "[run]",
        &[
            r#"Filename: "{app}\tabnest.exe"; Description: "Start TabNest now. The folders that are open become tabs"; Flags: postinstall nowait skipifsilent; Check: not IsAdmin"#,
        ],
    ),
    (
        "[uninstalldelete]",
        &[
            r#"Type: files; Name: "{localappdata}\TabNest\settings.txt""#,
            r#"Type: files; Name: "{localappdata}\TabNest\settings.tmp""#,
            r#"Type: files; Name: "{localappdata}\TabNest\recovery.txt""#,
            r#"Type: files; Name: "{localappdata}\TabNest\recovery.tmp""#,
            r#"Type: files; Name: "{localappdata}\TabNest\tabnest.lock""#,
            r#"Type: dirifempty; Name: "{localappdata}\TabNest""#,
        ],
    ),
];

/// The settings are exactly these, in this order.
const SETUP: [&str; 26] = [
    "AppId={{6E1B7C52-3D0A-4B8E-9C47-52B1D7A0F3E9}",
    "AppName=TabNest",
    "AppVersion={#Version}",
    "AppVerName=TabNest {#Version}",
    "AppPublisher=SocheatSorng",
    "AppPublisherURL=https://github.com/SocheatSorng/TabNest",
    "VersionInfoVersion={#Version}",
    "PrivilegesRequired=lowest",
    r"DefaultDirName={localappdata}\Programs\TabNest",
    "DisableDirPage=yes",
    "UsePreviousAppDir=no",
    "DisableProgramGroupPage=yes",
    r"UninstallDisplayIcon={app}\tabnest.exe",
    "MinVersion=10.0.19045",
    "OnlyBelowVersion=10.0.19046",
    "ArchitecturesAllowed=x64os",
    "ArchitecturesInstallIn64BitMode=x64os",
    "CloseApplications=no",
    "RestartApplications=no",
    r"LicenseFile=..\LICENSE",
    "SetupIconFile=tabnest.ico",
    "WizardStyle=modern",
    "SolidCompression=yes",
    r"OutputDir=..\dist",
    "OutputBaseFilename=TabNest-{#Version}-setup",
    "UsePreviousTasks=no",
];

/// Every word the code may use, besides text in quotes. So a call to anything else fails.
const WORDS: &str = "const var begin end if then not and exit true false function procedure \
    boolean integer string tuninstallstep result code path needsrestart installed command \
    runkey switchkey stillrunning isfirstinstall quittabnest preparetoinstall leavenothingbehind \
    curuninstallstepchanged curuninstallstep usuninstall abort \
    fileexists expandconstant exec sw_hide ewwaituntilterminated extracttemporaryfile \
    suppressiblemsgbox mberror mb_ok idok comparetext \
    regquerystringvalue regdeletevalue hkcu";

/// The lines of a script by section, without comments.
fn sections(script: &str) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = vec![(String::new(), vec![])];
    for line in script.lines().map(str::trim) {
        if line.starts_with('[') {
            found.push((line.to_lowercase(), vec![]));
        } else if !line.is_empty() && !line.starts_with(';') {
            found.last_mut().unwrap().1.push(line.to_owned());
        }
    }
    found
}

/// Pascal code without `{ comments }`, and with every text in quotes replaced by `''`.
fn bare(code: &str) -> String {
    strip(code, false)
}

/// Pascal code without `{ comments }`.
fn strip(code: &str, keep_text: bool) -> String {
    let (mut bare, mut quoted, mut comment) = (String::new(), false, false);
    for letter in code.chars() {
        match letter {
            _ if keep_text && quoted && letter != '\'' => bare.push(letter),
            '\'' if !comment => {
                quoted = !quoted;
                bare.push(letter);
            }
            '{' if !quoted => comment = true,
            '}' if comment => comment = false,
            _ if quoted || comment => {}
            _ if keep_text => bare.push(letter),
            _ => bare.push(letter.to_ascii_lowercase()),
        }
    }
    bare
}

/// What is wrong with a script, if anything.
fn check(script: &str) -> Result<(), String> {
    let sections = sections(script);
    let names: Vec<_> = sections.iter().skip(1).map(|(n, _)| n.as_str()).collect();
    if names != SECTIONS {
        return Err(format!("sections: {names:?}"));
    }
    let lines = |name: &str| {
        let found = sections.iter().find(|(n, _)| n == name);
        found.map(|(_, lines)| lines.clone()).unwrap()
    };
    for (name, wanted) in CONTENTS {
        if lines(name) != wanted {
            return Err(format!("{name} is not as listed"));
        }
    }
    let start = lines("");
    if start.len() != 3 || !start[0].starts_with("#ifndef") || start[2] != "#endif" {
        return Err("something before the first section".into());
    }

    let setup = lines("[setup]");
    if setup != SETUP {
        let odd = setup.iter().find(|l| !SETUP.contains(&l.as_str()));
        return Err(format!("[setup] is not as listed: {odd:?}"));
    }

    let code = bare(&lines("[code]").join("\n"));
    let words = code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    for word in words.filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic())) {
        if !WORDS.split_whitespace().any(|known| known == word) {
            return Err(format!("the code uses {word}"));
        }
    }
    // The last two start other kinds of comments, which `strip` doesn't know.
    for odd in ["#", "$", "//", "(*"] {
        if code.contains(odd) {
            return Err(format!("the code uses {odd}"));
        }
    }
    check_code(&strip(&lines("[code]").join("\n"), true))
}

/// The order of things: every folder window is back before anything is replaced or removed.
fn check_code(code: &str) -> Result<(), String> {
    let part = |name: &str| {
        let after = code.split_once(name).map(|(_, after)| after)?;
        // Up to the next one, because a block inside also finishes with `end;`.
        let after = after.split("\nfunction ").next()?;
        after.split("\nprocedure ").next().map(str::to_owned)
    };
    let in_order = |name: &str, wanted: &[&str]| {
        let mut rest = part(name).ok_or(format!("no {name}"))?;
        for step in wanted {
            let (_, after) = rest.split_once(step).ok_or(format!("{name}: {step}"))?;
            rest = after.to_owned();
        }
        Ok::<_, String>(())
    };
    in_order(
        "function QuitTabNest(",
        &["Exec(Path, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);"],
    )?;
    in_order(
        "function PrepareToInstall(",
        &[
            r"CompareText(ExpandConstant('{app}'), ExpandConstant('{localappdata}\Programs\TabNest')) <> 0 then",
            "Result := 'TabNest can only be installed in its own folder.';\nexit;",
            r"if not QuitTabNest(ExpandConstant('{tmp}\tabnest.exe')) then",
            "Result := StillRunning;",
        ],
    )?;
    in_order(
        "procedure LeaveNothingBehind;",
        &[
            "if not FileExists(Installed) then",
            "Abort;",
            "if not QuitTabNest(Installed) then",
            "Abort;",
            "if RegQueryStringValue(HKCU, RunKey, 'TabNest', Command) and",
            "(CompareText(Command, '\"' + Installed + '\"') <> 0) then\nexit;",
            "RegDeleteValue(HKCU, RunKey, 'TabNest');",
            "RegDeleteValue(HKCU, SwitchKey, 'TabNest');",
        ],
    )?;
    // After the question, not before it.
    in_order(
        "procedure CurUninstallStepChanged(",
        &["if CurUninstallStep = usUninstall then\nLeaveNothingBehind;"],
    )?;
    for (call, times) in [("Exec(", 1), ("RegDeleteValue(", 2), ("Abort;", 2)] {
        if code.matches(call).count() != times {
            return Err(format!("{call} not {times} times"));
        }
    }
    Ok(())
}

#[test]
fn the_installer_keeps_every_rule() {
    assert_eq!(check(&read(SCRIPT)), Ok(()));
}

/// The check itself has to notice each of these.
#[test]
fn a_script_that_breaks_a_rule_is_refused() {
    let good = read(SCRIPT);
    let add = |to: &str, line: &str| good.replacen(to, &format!("{to}\n{line}"), 1);
    let change = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        good.replacen(from, to, 1)
    };
    let bad = [
        add("[Run]", r#"Filename: "powershell.exe""#),
        add("[Files]", r#"Source: "x"; DestDir: "{sys}""#),
        add(
            "[Icons]",
            r#"Name: "{commondesktop}\TabNest"; Filename: "x""#,
        ),
        add(
            "[UninstallDelete]",
            r#"Type: filesandordirs; Name: "{app}""#,
        ),
        add("[Registry]", r"Root: HKLM; Subkey: x"),
        format!("{good}\n[UninstallRun]\nFilename: \"x\""),
        format!("{good}\n[uninstalldelete]\nType: files; Name: \"x\""),
        add("begin", "deltree('x', True, True, True);"),
        add("begin", "{ hidden } DelTree('x', True, True, True);"),
        add("begin", "ExecAsOriginalUser('x', '', '', 0, 0, Code);"),
        add("begin", "RegDeleteKeyIncludingSubkeys(HKCU, RunKey);"),
        add("begin", "RegDeleteValue(HKCU, RunKey, 'Other');"),
        add("[Setup]", "PrivilegesRequiredOverridesAllowed=dialog"),
        add("[Setup]", "closeapplications=yes"),
        add("[Setup]", "#include \"x.iss\""),
        change("PrivilegesRequired=lowest", "PrivilegesRequired=admin"),
        change("CloseApplications=no", "CloseApplications=yes"),
        change("; Check: not IsAdmin", ""),
        change("  if not QuitTabNest(Installed) then", "  if False then"),
        change(
            "CurUninstallStep = usUninstall",
            "CurUninstallStep = usPostUninstall",
        ),
        change(" and (Code = 0)", ""),
        add("[Setup]", "Uninstallable=no"),
        add("[Setup]", "ChangesEnvironment=yes"),
        change(
            "  if not QuitTabNest(Installed) then",
            "  { if not QuitTabNest(Installed) then",
        )
        .replacen("  { A copy somewhere", "  } { A copy somewhere", 1),
        change(
            "  if not QuitTabNest(Installed) then",
            "  // if not QuitTabNest(Installed) then",
        ),
        change(
            "  if not QuitTabNest(Installed) then",
            "  (* if not QuitTabNest(Installed) then",
        ),
    ];
    for (number, script) in bad.iter().enumerate() {
        assert_ne!(script, &good, "{number} changes nothing");
        assert!(check(script).is_err(), "{number} was accepted");
    }
}

/// The value and the files are the ones that the program itself uses.
#[test]
fn it_removes_what_the_program_makes() {
    let program = read("crates/tabnest-win/src/startup.rs");
    let script = read(SCRIPT);
    for (name, key) in [
        ("RunKey", r"Software\Microsoft\Windows\CurrentVersion\Run"),
        (
            "SwitchKey",
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ),
    ] {
        assert!(program.contains(&format!("r\"{key}\"")), "{name}");
        assert!(script.contains(&format!("{name} = '{key}';")), "{name}");
    }
    for (file, name) in [
        ("tabnest-core/src/recovery.rs", "\"recovery.txt\""),
        ("tabnest-core/src/settings.rs", "\"settings.txt\""),
        ("tabnest/src/session.rs", "\"tabnest.lock\""),
        ("tabnest/src/main.rs", "only == \"quit\""),
        ("tabnest/src/main.rs", ".join(\"TabNest\")"),
    ] {
        assert!(read(&format!("crates/{file}")).contains(name), "{name}");
    }
}

#[test]
fn it_accepts_the_same_windows_version_as_the_program() {
    let build = tabnest_core::support::SUPPORTED_BUILD;
    let script = read(SCRIPT);
    assert!(script.contains(&format!("\nMinVersion=10.0.{build}\n")));
    assert!(script.contains(&format!("\nOnlyBelowVersion=10.0.{}\n", build + 1)));
}

/// `tools/ui-harness` draws it. Copy `out/tabnest.ico` here if the icon changes.
#[test]
fn its_icon_is_the_programs_icon() {
    let icon = std::fs::read(root().join("installer/tabnest.ico")).unwrap();
    assert!(icon == tabnest_core::icon::file(), "copy the new one");
}
