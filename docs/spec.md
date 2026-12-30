# Spec: TabNest — V1

Status: approved by the owner on 2026-12-29.
Intent: [intent/explorer-tabs.md](intent/explorer-tabs.md)

## Objective

Give the real Windows 10 File Explorer a Windows 11-style tab strip, from a separate program that
never loads code into Explorer. Each tab is a real Explorer window. TabNest groups those windows,
shows the active one, and draws the strip.

### Assumptions

1. Windows 10 22H2, 64-bit only. On any other version TabNest says so and exits.
2. Only File Explorer folder windows become tabs. Control Panel, Open/Save dialogs and Explorer
   windows running as administrator are left alone.
3. A new tab opens the folder Explorer itself opens by default (Quick access or This PC).
4. Several groups can exist. A folder opened from elsewhere joins the most recently used group.
5. The strip is drawn by TabNest and imitates Windows 11. It is not Microsoft's control.
6. V1 makes no network connections and collects nothing.

## Tech stack

| Part | Choice | Why |
|---|---|---|
| Language | Rust, stable, MSVC target | Already installed. One small exe, no runtime to install |
| Windows API | Microsoft's `windows` crate, exact version in `Cargo.lock` | Covers the window, shell and drawing APIs needed |
| Drawing | Direct2D and DirectWrite | Sharp text at every scale |
| Installer | Inno Setup 6, per user | Already installed. Needs no administrator rights |

C# was the alternative. It would need the .NET SDK installed here, and then either a much larger exe
or the older .NET Framework. The cost of Rust is `unsafe` code around Windows calls, so that code is
kept in one crate.

## How it works

- **Noticing windows:** `SetWinEventHook` with `WINEVENT_OUTOFCONTEXT`. Windows queues these events
  and delivers them to our process, so no DLL enters Explorer. They arrive slightly late, which is
  where a flicker can come from.
- **Reading a tab's folder:** the Shell's own list of open windows (`IShellWindows`).
- **Shortcuts:** `RegisterHotKey`, registered only while a tab is in front. There is
  no keyboard hook, so TabNest never sees other typing.
- **Inactive tabs:** stay open, stacked behind the active one at the same place and size. Hiding them
  instead was measured and rejected: Explorer redraws a hidden window from nothing, which took 193 ms
  and flashed on every switch, against 46 ms for stacking (see the [phase 1 plan](phase1-plan.md)).
  Alt+Tab lists every tab (the owner's choice, 2026-12-29). The taskbar shows one button per group.
- **Previews:** the taskbar preview shows a window without its strip. A strip that belongs to the Explorer window
  would show, but Windows then ties our mouse and keyboard handling to Explorer's. The owner chose to leave it
  (2026-12-29, see the [phase 4 plan](phase4-plan.md)).
- **Crash safety:** TabNest records which windows it changed and how they were before. A small guard
  process waits on the main one and restores every window if it ends for any reason. The next start
  also repairs anything left over.

## Commands

The desktop tests arrive in phase 1. The rest work now.

```
Run:     cargo run -p tabnest
Build:   .\build.ps1
Test:    cargo test --workspace
Desktop: cargo test -p tabnest-e2e --features desktop -- --test-threads=1
Lint:    cargo fmt --check; cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
Audit:   cargo deny check
```

## Project structure

```
crates/tabnest-core/  Tab and group rules, settings, recovery record. No Windows calls, no unsafe
crates/tabnest-win/   Every Windows API call, and all unsafe code
crates/tabnest/       The program: strip, tray icon, settings, guard process
crates/tabnest-e2e/   (Phase 1) Tests that drive real Explorer windows on throwaway folders
tools/ui-harness/     (Phase 3) Draws the strip with fake tabs for screenshots
installer/            Inno Setup script and the icon file
docs/                 Intent, this spec, one plan per phase, recovery guide
```

## Code style

`rustfmt` defaults. Rules live in `tabnest-core` as plain functions that return what should happen, and
`tabnest-win` carries it out. Every `unsafe` block has a `SAFETY` comment.

```rust
/// Closes a tab and says which one should be shown next.
pub fn close(&mut self, tab: TabId) -> Option<TabId> {
    let index = self.tabs.iter().position(|t| t.id == tab)?;
    self.tabs.remove(index);
    if self.active == Some(tab) {
        let next = index.min(self.tabs.len().saturating_sub(1));
        self.active = self.tabs.get(next).map(|t| t.id);
    }
    self.active
}
```

## Testing strategy

| Level | Covers | Runs |
|---|---|---|
| Unit tests | Tab order, closing, moving, settings, recovery record | Every change and in CI |
| Safety tests | The "Never" rules below, for example no injection or keyboard-hook calls | Every change and in CI |
| Desktop tests | Real Explorer windows, only those the test opened on temporary folders | On this PC, with a warning first |
| UI harness | Strip screenshots: light/dark, 100–200% scale, 1 to 30 tabs | Every UI change |
| Docs test | Commands, settings and limits in the docs exist in the code | Every change and in CI |
| Owner's test | Daily use, two monitors | End of each phase |

## Boundaries

- **Always:** run lint, tests and the build after each change; restore every window on exit; add a test
  for every bug.
- **Ask first:** a new dependency, a new registry entry, anything that needs the network, and each
  push, merge or release.
- **Never:** load code into Explorer; install a keyboard or mouse hook; change Windows files or
  machine-wide settings; ask for administrator rights; close a window the user didn't ask to close
  (the window's own × asks for all its tabs); write folder names or paths to a log.

## Phases, riskiest first

| Phase | Delivers | Done when |
|---|---|---|
| 0. Foundation (built 2026-12-29) | Repo, license, lint, tests, security checks, CI files, build script | Lint, tests and build pass on an empty program |
| 1. Proof (built 2026-12-29) | Rough strip on real Explorer windows, guard process, measurements | The phase 1 gate below passes |
| 2. Tabs (built 2026-12-29) | **+**, close, switch, shortcuts, opened folders become tabs | A day of use with one Explorer window |
| 3. Polish (built 2026-12-29, day of use still to come) | Final look, drag to reorder and drag out, light/dark, scaling, two monitors | UI pass clean on both of the owner's displays |
| 4. Daily use (built 2026-12-29, update and uninstall still to be tried) | Tray icon, pause, settings, start with Windows, installer | Install, use and uninstall leave nothing behind |
| 5. Release | Security review, README, recovery guide, public GitHub repo, 1.0.0 | Every workflow green, then the owner publishes |

### Phase 1 gate

Phase 1 answers one question: can a separate program do this smoothly and safely? Measured on this PC
over 100 tries each:

- Switching tabs takes 100 ms or less in 95 of 100 tries.
- A folder opened elsewhere becomes a tab within 250 ms in 95 of 100 tries.
- The strip follows moving, resizing, snapping, maximizing and minimizing.
- Ending TabNest abruptly brings back every window, 100 times out of 100.
- Restarting Explorer doesn't crash TabNest or leave a stray strip.

If the title bar position fails, the strip goes above the window. If the last two points fail in both
positions, we stop and rethink the design before building more.

These numbers are starting targets. Phase 1 may show they need changing, and that is the owner's call.

## Success criteria for V1

- Every feature in the "Version 1" column of the intent works on Windows 10 22H2.
- The small desktop tests for switching, opening and crashes pass on the release build. The gate's 100 tries were run
  in phase 1 and aren't repeated (the owner's decision on 2026-12-30).
- Idle CPU use averages below 0.5%, and memory stays below 60 MB with 10 tabs, not counting Explorer. (The
  owner's choice on 2026-12-29: about ten is normal use. 20 tabs passed in phase 3.)
- Pausing, quitting, crashing and uninstalling all leave normal Explorer windows.
- The security review has no open must-fix items.

## Known risks

| Risk | Plan |
|---|---|
| A new window shows briefly before it becomes a tab | Measure in phase 1. The owner accepts an occasional flicker |
| Every tab costs a full Explorer window's memory | Measured with 20 tabs in phase 3, and with 10 before the release |
| The title bar already holds the Quick Access Toolbar | Test beside it in phase 1, else use the strip above |
| Windows warns about the unsigned installer (SmartScreen) | Explain it in the README. Signing is a decision for phase 5 |
| A Windows update changes Explorer | Desktop tests are rerun after major updates |
| The name is shared with several browser extensions | Say "for Windows 10 File Explorer" wherever the name appears |

## Out of scope (deferred)

- Restore tabs after a restart, duplicate a tab: need saved history. (Reopening a closed tab was added in phase 4,
  from memory only.)
- Drop files onto a tab: harder from outside Explorer.
- Middle-click a folder to open it in a new tab: would need a mouse hook, which V1 forbids.
- Pinned tabs, groups and colours: not needed for daily use.
- Automatic updates: need the network and a signing plan.
- Windows 11, other programs, a replacement file manager: not this project.

## Open questions

None block phase 0 or 1. Code signing is decided in phase 5.
