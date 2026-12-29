# Phase 4 plan: daily use

Status: approved by the owner on 2026-12-29, with all six proposals.
Spec: [spec.md](spec.md). Results so far: [phase3-plan.md](phase3-plan.md). Tasks are tracked in PhaseBoard,
key TABN.

## Goal

TabNest becomes a normal program: you install it, it can start with Windows, and an icon beside the clock
lets you pause it, change its settings or quit. Uninstalling leaves nothing behind.

## Decisions

| # | Question | Proposal |
|---|---|---|
| 1 | What happens to folders that are already open when TabNest starts? | They become tabs in one window, as `try` does today |
| 2 | What does **Pause** do? | Every tab becomes a normal window at once, and new folders are left alone. **Resume** makes tabs of the open folders again. A pause ends when TabNest is next started |
| 3 | Where are the settings? | In the tray icon's menu, as items with a tick: **Open folders as tabs** (on) and **Start with Windows** (off until you tick it, or choose it in the installer). Two switches don't need a window of their own. One can come later if there are more |
| 4 | How does it start with Windows? | One value named `TabNest` in your own `Run` key in the registry, which Task Manager can also switch off. It needs no administrator rights. **This is a new registry entry, so it needs your yes** |
| 5 | What may the installer change? | It installs for your account only: the program in `%LOCALAPPDATA%\Programs\TabNest`, a Start menu shortcut, and the entry in **Apps & features** that every installer needs. **That entry is also in your part of the registry** |
| 6 | May the small desktop tests run without asking each time, as in phases 1 to 3? | Yes, with the same limits: only windows the test opened, at most five, about a minute, and a notice just before. The 20-tab test, every Explorer restart, and installing or uninstalling are not included. You do those yourself, or I ask first |

If **Open folders as tabs** is off, each opened folder keeps a window of its own, and only **+** and Ctrl+T
add tabs. That window gets a strip too, or there would be no **+** to click.

## Order

The riskiest part comes first: changing between tabs and normal windows while the program keeps running.
Until now that only happened once, at the end.

| # | Task | Done when |
|---|---|---|
| 1 | Pause and resume | Pausing gives every window back with its place and taskbar button, and resuming groups them again, ten times in a row. A crash while paused changes nothing |
| 2 | Tray icon and menu | The icon shows whether TabNest is paused, looks right on a light and a dark taskbar, and comes back after an Explorer restart |
| 3 | A normal program | Starting it shows no console window. Starting it twice changes nothing and says it is already running. `tabnest quit` ends it cleanly, for the uninstaller |
| 4 | Settings | Both ticks work at once and survive a restart. A damaged settings file counts as the standard settings |
| 5 | Start with Windows | The tick adds and removes exactly one value, and shows the truth if Task Manager or another program changed it |
| | **Checkpoint** | The owner uses the tray icon, pause and settings, and signs in to Windows once with **Start with Windows** on |
| 6 | Tabs that stay open through an Explorer restart (TABN-15) | The test waits, the owner restarts Explorer in Task Manager, and the tabs and the tray icon are right afterwards |
| 7 | Installer | `.\build.ps1` also makes an installer. It installs, updates over a running TabNest and uninstalls without administrator rights, and folder windows come back each time |
| 8 | Safety review | The `security-auditor` agent reviews the registry, file deletion, `quit` and installer parts. Every must-fix item is fixed, with a test |
| | **Checkpoint** | The owner installs, uses it for a day, and uninstalls. A before and after comparison finds nothing left behind. Then: continue, change or stop |

## Results

- Tasks 1 to 5 were built on 2026-12-29. The desktop tests pass. The owner tried the
  icon, pause, the settings and signing in on the same day, and found that it works well.
- Pausing and resuming ten times in a row gave three windows back each time, with their places and taskbar
  buttons. A crash during a pause moved nothing.
- `tabnest quit` ends in about 0.1 to 0.2 seconds, also with a menu open. Explorer moves its windows back by
  itself, up to 65 ms after that.
- Three older desktop tests failed once each in between. Two didn't wait long enough, and do now. The third,
  `opened_folders_become_tabs`, isn't explained: once, a window seemed covered or without its strip for ten
  seconds. A window of another program had just taken the focus. It passed 43 more openings, and now says what
  covers the window if it happens again.
- Task 6, a real restart with Task Manager's **Restart** button: both icons came back, no strip was left behind,
  and both copies of TabNest kept running. But Explorer closed every folder window, also those in processes of
  their own, as in phase 1. So tabs that stay open have still only been seen in the rehearsal. That can happen
  when only the main Explorer process ends, for example in a crash.
- So the owner then ended only that process, and started Explorer again. Both tabs stayed open and lined up,
  with their strip, and both icons came back. The first run failed after that, at a key press of the
  test itself, which it no longer needs. The second run passed to the end: one taskbar button while the windows
  were tabs, and two after quitting. That settles TABN-15, open since phase 1.
- Task 7: `.\build.ps1` makes an installer of about 2 MB. It is built and its rules are tested, but nobody has
  run it yet. Uninstalling also removes the note that Task Manager keeps if it switched TabNest off, because
  nothing should stay behind. If another copy of TabNest wrote the startup value, that value stays.
- Task 8, safety review on 2026-12-29: nothing critical or high, three medium and six low findings. All nine are
  fixed:
  - Quitting, updating and uninstalling now succeed only when no copy runs and every recorded window is back,
    also after both processes were force-ended. Uninstalling needs the program for that, so it stops if
    `tabnest.exe` is missing.
  - The uninstaller asks TabNest to quit after the user said yes, not before.
  - Closing the hidden window or a strip from outside means quitting.
  - A pause that didn't fully work says so and keeps trying. The other messages say what really happened.
  - The installer refuses any other folder, and doesn't start TabNest if it was run as administrator.
  - The installer's tests now list everything it may do, and prove that 21 bad scripts are refused.
- Found by the owner in daily use on 2026-12-29: the second **+** shrank a maximized window and opened no tab.
  Windows showed the Quick access tab again that was already there, at its normal size. **+** now always asks for a
  new window. The tests also showed that a new tab in a maximized window took the group to the display where
  Explorer had opened it. It now goes to the group's display, also with two new tabs in a row.
- Also found by the owner that day: the strip covered the small title bar buttons on some tabs, and the tabs jumped
  sideways between tabs. While Explorer shows **Picture Tools**, its window calls those buttons empty. The part of
  the window that draws the ribbon still answers correctly, so TabNest now asks that one. The strip starts right
  after the buttons on every tab and covers the **Manage** heading, which does the same as the ribbon tab below it.
- The owner also found resizing laggy, and saw hidden tabs trail behind a window that was dragged. Measured with
  five tabs: a slow resize step took 274 ms instead of 59 without TabNest, and in a fast drag hidden tabs showed
  80% of the time, by up to 433 pixels. They followed every step. Now they move below the screen once, at their own
  size, and line up when the window has rested for 300 ms. Both are now as fast as without TabNest, and a crash
  in the middle still brings every window back.
- The owner noticed that the taskbar's full-size preview leaves out the strip. Tried with plain test windows in
  two programs: keeping the strip out of the glass effect left it missing there and floating over other previews.
  A copy owned by the window showed correctly, 3 of 3 times, but only if it was made before the preview began.
  While it exists, a frozen TabNest could hold up Explorer's input, so the owner chose to leave the preview alone.
- **Quit TabNest** is no longer in a tab's right-click menu, where it was easy to click by accident (the owner's
  choice). It stays in the menu of the icon beside the clock.
- Emoji tabs were added at the owner's wish, see the [intent](intent/emoji-tabs.md). The × of an emoji tab only
  shows while it is active, so it ignores a click that comes within a double-click's time. The text box is the only
  window of TabNest's that takes the focus.
- The window's own × closes all its tabs, at the owner's wish. Without a mouse hook, TabNest hears that a title
  bar button holds on to the mouse, and checks that the pointer is on the ×. The other tabs are asked to close
  only once that window is really closing. One that asks something first becomes a normal tab again after a
  second. The × of a tab, Ctrl+W, Alt+F4 and the taskbar still close one tab.
- The owner saw each tab open as a small window that grows, once, after maximizing. Only the active tab is
  maximized, because Windows would give every other one the focus. The first switch then showed Windows' animation,
  and a grey window while Explorer drew it. TabNest now turns the animation off for that moment, and covers the
  new tab with Windows' live thumbnail of the old one for about 0.1 seconds. The cover is TabNest's own window, so
  it can't stay behind after a crash.
- With many tabs no tab had a ×, because the tabs shift when another one becomes active, and a double-click could
  then close one. The owner missed it. The active tab always has one now, with the same protection as an emoji
  tab.
- Ctrl+Shift+T moved here from the "Later" list, at the owner's wish, because a window's own × closes all its tabs.
  A closed window can't be asked for its folder, so a thread asks for it while the window is open: when it opens,
  when its title changes and just before it closes. Folders are kept in memory only, and come back one at a time,
  so that the tabs keep their order.
- Second safety review on 2026-12-29, of everything added since the first: nothing critical or high, four medium and
  four low findings, all fixed.
  - Hidden tabs stayed below the screen if their window was maximized or minimized while it was dragged. The next
    one shown took the whole group along. They now come back at once, and an active tab that is still below the
    screen is brought back.
  - A busy window could still carry out an old move after it was put back. Its place is now always set again.
  - The × of a new window that hasn't said yet what it shows, such as Control Panel, closes only that window.
  - A press on the × that was let go beside it counts for one second instead of three.
  - Its test found one more: a hidden tab that was maximized before the group was minimized came back maximized,
    behind a smaller window. It now gets its normal size.
  - Smaller ones: the window animation is always switched on again after a crash, the emoji box closes if it
    doesn't get the focus, folders closed during a pause are forgotten, and a test pins the verb that only folders
    have.
- Still open in task 8: the owner's install, day of use and uninstall.

## Design decisions

**Pause** uses the same steps as quitting, which every crash and exit test already covers. The program and its
tray icon stay, and the guard has nothing to restore while paused.

**Asking a running TabNest to quit.** `tabnest quit` sends a message to TabNest's own hidden window and waits
until every folder is back. Only programs of the same user can send it, and all it can do is quit.

**Settings** are two lines in `%LOCALAPPDATA%\TabNest\settings.txt`, written to a new file first and then
swapped, as the recovery record is. No folder names are stored.

**Uninstalling** asks TabNest to quit and waits. Then it removes the program, the `Run` value and the files
TabNest itself made, by name. It never deletes a folder with everything in it.

**The tests never touch the real `Run` value or the owner's settings.** They use a test key and temporary
folders. The owner tries the real ones.

**No new dependency.** Inno Setup is already installed here, and only building the installer needs it.

## Risks

| Risk | What we do |
|---|---|
| Resuming groups a window wrongly, or loses one | Pause and resume ten times in a test, and compare every place and button |
| TabNest starts before Explorer is ready at sign-in | Wait for the taskbar, and ask for the tray icon again when it appears. The owner signs in once to check |
| Updating while TabNest runs leaves old files or lost tabs | The installer asks it to quit first, and stops if it doesn't |
| Windows warns about the unsigned installer | Explain it in the README. Signing is decided in phase 5 |
| Nobody sees an error without a console | The tray icon says what went wrong in plain words. No folder names, and nothing is written to a log |
| The day of use from phase 3 finds a problem | It gets a task, a test and a fix before the installer is built |

Not in this phase: the public GitHub repo, the recovery guide, code signing and version 1.0.0. Those are
phase 5.
