# Phase 2 plan: tabs

Status: built and merged on 2026-12-29. The owner approved all three proposals.
Spec: [spec.md](spec.md). Results so far: [phase1-plan.md](phase1-plan.md). Tasks are tracked in PhaseBoard,
key TABN.

## Goal

The owner can use one Explorer window with tabs for a whole day. The strip still looks rough: the final
look, dragging, dark mode and settings are phases 3 and 4.

## Decisions

| # | Question | Proposal |
|---|---|---|
| 1 | Every opened folder becomes a tab, so how do you see two folders side by side before tabs can be dragged out (phase 3)? | Right-click a tab, then **Move to its own window**. That window stays a normal one until it is closed |
| 2 | What happens after the last tab closes? | TabNest keeps running without a strip. The next folder you open starts a new one. There is no tray icon until phase 4, so you quit from the right-click menu or with Ctrl+C in the terminal |
| 3 | May the desktop tests run without asking each time, as in phase 1? | Yes, with the same limits: only windows the test opened, at most five, about a minute, and a notice just before. Anything bigger, and every Explorer restart, is still asked separately |

## Order

The two rare bugs come first, because everything else builds on the strip. Closing comes before
opening, because it is the only step where a mistake could close the wrong window.

| # | Task | Done when |
|---|---|---|
| 1 | Keep a short event history for the rare bugs | When the strip ends or stays behind a window, a test shows what happened just before. It holds event names and numbers, never folder names. TABN-13 and TABN-14 are then fixed if they show up |
| 2 | Keep running without tabs | Closing the last tab removes the strip, and the next opened folder starts a new one. TabNest can start with no folder open |
| 3 | Close a tab | **×** and middle-click close that tab only, and Ctrl+W the active one. The right neighbour takes over. A window that asks something first stays a tab until it is really closed |
| 4 | Open a tab | **+** opens the folder Explorer opens by default, as the last and active tab |
| 5 | Shortcuts | Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab and Ctrl+1 to Ctrl+9 (9 is the last tab) work while a tabbed window is in front, and reach other programs untouched the rest of the time |
| 6 | Right-click menu | **Close**, **Move to its own window** and **Quit TabNest**. Right-click no longer stops TabNest at once |
| 7 | Many tabs | 20 tabs stay usable. CPU use when idle and memory are measured against the spec |
| 8 | A day of use | The owner uses it for a day and says what gets in the way. Bugs get a test and a fix |

Results so far (2026-12-29, real Explorer windows, release build):

- Task 1: the history led to the cause of TABN-13. Drawing a tab with an empty name crashed TabNest, and
  a window has no name just after it opens or just before it closes. Fixed, with a test that needs no
  windows. TABN-14 did not show up, so it stays open.
- Task 3: when a tab closes, Windows gives the focus to the tab used last, whatever lies behind it. So
  TabNest switches to the right neighbour first and closes the old tab after that.
- Task 4: **+** takes 560 to 890 ms, over the 500 ms target. Explorer itself needs most of that to make a
  window. Starting `explorer.exe` was slower still, so TabNest asks Windows to open the folder.
- Task 4 also showed a new tab that had the focus but lay behind the old one, when both ran in the main
  Explorer process. TabNest now checks the order each time and corrects it.
- Task 5: a switch takes 22 to 150 ms. The shortcuts are given back within 4 ms.
- Task 6: a tab that moves out goes back to where it was before it became a tab, at its normal size. If
  that is where the tabs are, it lands a little lower to the right, so both can be seen.
- Task 6 also showed that Explorer gives a window the focus when it maximizes it, and drops the focus of
  a window it is still restoring. So TabNest waits until both windows are done, at most a moment, before
  it gives the moved tab the focus. Before that, about one move in ten left the focus elsewhere.
- Task 7, with 20 tabs in a window 700 wide: a click switches in about 20 ms, Ctrl+Tab in 105 ms
  (longest 126). TabNest and its guard use 22 MB together, and too little processor time to measure over
  15 seconds. After a crash all 19 remaining windows were normal again in 1.5 seconds.
- Names were blank at that width, so the active tab now stays at least 100 wide and the others shrink.
  They then show about one letter in a small window and more in a maximized one. Narrow tabs have no ×,
  because tabs shift when the active one changes, and a double-click could then close one.
- Task 8: the owner used it and found that it works well.
- Not measured yet: how much memory Explorer itself needs for 20 windows.

Checkpoints with the owner: after task 5 (a first try with **+**, **×** and shortcuts) and after task 8
(continue, change or stop).

## Design decisions

**Closing.** TabNest asks the window to close, as its own **×** does, and never ends a process. It does
so only for a click on that tab, after checking again that it is the same window. The strip changes when
the window has really closed, not when it was asked to. This moves closing from the test-only code into
the program, so the safety test will check that it is used in one place only.

**Shortcuts.** `RegisterHotKey`, claimed when a tabbed window gets the focus and released when it loses
it. No keyboard hook, so TabNest never sees other typing. All of them were free on the owner's PC on
2026-12-29. If another program owns one, that shortcut is skipped and the rest still work.

**One group.** There is still one strip in this phase. A window moved out is left alone, not a second
group. Several groups come with dragging in phase 3.

**No new dependencies and no registry changes.**

## Risks

| Risk | What we do |
|---|---|
| The wrong window is closed | Check its identity right before, and test with a second window at the same place |
| A shortcut is taken for a moment after leaving Explorer | Measure how long releasing takes. Over 50 ms, look for another way |
| A new tab takes too long to appear | Measure from the click. Over 500 ms, tell the owner before going on |
| Each tab is a full Explorer window | Measure 5 tabs, then ask before the 20-tab test, since it is above the five-window limit |
| Tabs that stay open through an Explorer restart | Still open from phase 1 (TABN-15). Settled before any public release |
