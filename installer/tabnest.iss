; Installs TabNest for one user, without administrator rights. Built by build.ps1, which passes the version.
; crates/tabnest/tests/installer.rs checks the rules in here.

#ifndef Version
  #error Run build.ps1 instead, or pass /DVersion=
#endif

[Setup]
; Never change this: Windows recognises an installed TabNest by it.
AppId={{6E1B7C52-3D0A-4B8E-9C47-52B1D7A0F3E9}
AppName=TabNest
AppVersion={#Version}
AppVerName=TabNest {#Version}
AppPublisher=SocheatSorng
AppPublisherURL=https://github.com/SocheatSorng/TabNest
VersionInfoVersion={#Version}

; Everything goes into the user's own folders and registry.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\TabNest
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\tabnest.exe

; Windows 10 22H2, 64-bit, like the program itself.
MinVersion=10.0.19045
OnlyBelowVersion=10.0.19046
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os

; Never offer to close other programs, because that could be Explorer. TabNest is asked to quit below.
CloseApplications=no
RestartApplications=no

LicenseFile=..\LICENSE
SetupIconFile=tabnest.ico
WizardStyle=modern
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=TabNest-{#Version}-setup

; An update keeps what was chosen in TabNest itself.
UsePreviousTasks=no

[Tasks]
Name: "startup"; Description: "Start TabNest with &Windows"; Flags: unchecked; Check: IsFirstInstall

[Files]
Source: "..\target\release\tabnest.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\TabNest"; Filename: "{app}\tabnest.exe"

[Registry]
; The same value that the tick in TabNest's menu adds and removes. The uninstaller looks at it below.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "TabNest"; ValueData: """{app}\tabnest.exe"""; Tasks: startup

[Run]
; Not if the user started this as administrator: TabNest would then have those rights too.
Filename: "{app}\tabnest.exe"; Description: "Start TabNest now. The folders that are open become tabs"; Flags: postinstall nowait skipifsilent; Check: not IsAdmin

[UninstallDelete]
; Only what TabNest itself wrote, by name. The folder stays if anything else is in it.
Type: files; Name: "{localappdata}\TabNest\settings.txt"
Type: files; Name: "{localappdata}\TabNest\settings.tmp"
Type: files; Name: "{localappdata}\TabNest\recovery.txt"
Type: files; Name: "{localappdata}\TabNest\recovery.tmp"
Type: files; Name: "{localappdata}\TabNest\tabnest.lock"
Type: dirifempty; Name: "{localappdata}\TabNest"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  { Where Task Manager notes that it switched a program off. }
  SwitchKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';
  StillRunning = 'TabNest is still running, or could not put every folder window back. Click its icon beside the clock, choose Quit TabNest, and try again.';

function IsFirstInstall: Boolean;
begin
  Result := not FileExists(ExpandConstant('{localappdata}\Programs\TabNest\tabnest.exe'));
end;

{ Asks a running TabNest to quit. It puts every folder window back first, and this waits for that. }
function QuitTabNest(Path: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(Path, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{localappdata}\Programs\TabNest')) <> 0 then
  begin
    Result := 'TabNest can only be installed in its own folder.';
    exit;
  end;
  { With the new program, because the running one may not come from this installer. }
  ExtractTemporaryFile('tabnest.exe');
  if not QuitTabNest(ExpandConstant('{tmp}\tabnest.exe')) then
    Result := StillRunning;
end;

{ Nothing may be removed before every folder window is back, or the record of them would be lost. }
procedure LeaveNothingBehind;
var
  Installed, Command: String;
begin
  Installed := ExpandConstant('{app}\tabnest.exe');
  if not FileExists(Installed) then
  begin
    SuppressibleMsgBox('The TabNest program is missing, so it cannot check your folder windows. Run the TabNest installer again, then uninstall.', mbError, MB_OK, IDOK);
    Abort;
  end;
  if not QuitTabNest(Installed) then
  begin
    SuppressibleMsgBox(StillRunning, mbError, MB_OK, IDOK);
    Abort;
  end;
  { A copy somewhere else may have written this value. Then it isn't ours to remove. }
  if RegQueryStringValue(HKCU, RunKey, 'TabNest', Command) and
     (CompareText(Command, '"' + Installed + '"') <> 0) then
    exit;
  RegDeleteValue(HKCU, RunKey, 'TabNest');
  RegDeleteValue(HKCU, SwitchKey, 'TabNest');
end;

{ This step comes after the user said yes, and before anything is removed. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    LeaveNothingBehind;
end;
