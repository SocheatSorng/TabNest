# Phase 1 plan: proof

Status: approved by the owner on 2026-12-29.
Spec: [spec.md](spec.md). Tasks are tracked in PhaseBoard, key TABN.

## Question to answer

Can a separate program group real Explorer windows into tabs smoothly, and always give them back? The
targets are in the "Phase 1 gate" section of the spec.

What comes out is a rough strip: plain boxes with folder names, click to switch. No **+**, shortcuts,
dragging, colours or settings. Those are phases 2 to 4.

## Order

Recovery comes before anything that changes a window, so no step can strand one.

| # | Task | Done when |
|---|---|---|
| 1 | See Explorer windows | TabNest lists open folder windows with their folders, and notices ones that open, close, move or change folder. Control Panel and Open/Save dialogs are ignored |
| 2 | Desktop test kit | Tests open and close their own Explorer windows on temporary folders, and refuse to touch any other window |
| 3 | Recovery record and guard process | Force-ending TabNest brings back every window it had changed. If both processes are ended, the next start repairs the rest |
| 4 | Choose how inactive tabs are kept | Hide and stack are both measured, one is chosen, and the reason is recorded in the spec |
| 5 | Rough strip | It follows moving, resizing, snapping, maximizing and minimizing, in the title bar or above the window |
| 6 | Opened folders become tabs | A folder opened elsewhere joins the group, and the time it was visible on its own is measured |
| 7 | Run the gate | Every target in the spec is measured on the release build and the results are recorded |

Results so far (2026-12-29, real Explorer windows):

- Task 2: the kit refused every window it didn't open, and left the others unchanged.
- Task 3: two hidden windows came back after 5 of 5 crashes, after a normal end, and at the next start
  when the guard was ended too. The gate repeats the crash 100 times.
- Task 1: opening, moving, changing folder and closing are all noticed.
- Task 4: one run, 60 switches each way, timed by watching the pixels until the new tab was fully drawn:

  | | 50% of switches | 95% | Worst | Visible flash |
  |---|---|---|---|---|
  | Hide | 161 ms | 193 ms | 197 ms | 60 of 60, up to 136 ms |
  | Stack | 45 ms | 46 ms | 162 ms | 1 of 60, 131 ms |

  A second run of stacking alone: 45 ms, 47 ms and 47 ms, with no flash in 60 switches.
  Explorer has to redraw a hidden window from nothing. A stacked one is already drawn.
- Task 4b: with two windows grouped, the taskbar shows one button for them. The second button came back
  after 5 of 5 crashes, after a normal end, and at the next start when the guard was ended too.
- Task 5: the strip fits in the title bar, beside the Quick Access Toolbar, so no strip above the window
  is needed. On three test windows it followed moving (21 ms), maximizing, minimizing and restoring,
  with the stacked tabs exactly behind. After a crash each window went back to where it was before
  TabNest moved it. The owner tried it on
  their own folders on 2026-12-29 and it worked well.
- Task 6: an opened folder becomes a tab as soon as its window shows, without waiting for Explorer to
  say that it is a folder, which takes about 185 to 240 ms. If it turns out to be something else, such
  as Control Panel, it goes back to its own place (the owner's choice, 2026-12-29). Debug build:

  | | Openings | Middle | Longest | Within 250 ms |
  |---|---|---|---|---|
  | Waiting for Explorer first | 30 | 240 and 248 ms | 432 ms | 18 of 30 |
  | A tab right away | 53 | 145 ms in the longest run | 220 ms | 53 of 53 |

  In one more opening the strip stayed behind the new window. That is an open bug (TABN-14), and so is
  the strip once ending by itself (TABN-13). The gate has to watch for both.
- Task 7: a new taskbar after an Explorer restart gives every window a button again, so TabNest now
  listens for it and removes the extra ones. Tested with a simulated new taskbar only.
- Bringing a tab forward only works while TabNest has the user's last click or key. Otherwise Windows
  refuses, or brings another program forward. So TabNest gives the new tab the focus first.
- The test windows ran in separate Explorer processes, because the tests started them. Windows opened
  the normal way share one. The gate should also cover that case.

Gate results (2026-12-29, release build, 100 tries each):

| Target | Result |
|---|---|
| Switching takes 100 ms or less in 95 of 100 | Passed: 95% within 35 ms, longest 37 ms, no flashes |
| An opened folder is a tab within 250 ms in 95 of 100 | Passed: 100 of 100, longest 232 ms |
| Ending TabNest abruptly brings back every window | Passed: 100 of 100, longest 91 ms. Places and taskbar buttons checked |
| The strip follows the window | Passed for moving, maximizing, minimizing and restoring. Snapping and resizing by hand: on the steps given to the owner, who said it works well, but not confirmed one by one |
| Restarting Explorer | Half known. When the tabs close with Explorer, TabNest ends normally, seen in one real restart. When they stay open in an Explorer process of their own, only a simulated restart has passed |

TABN-13 and TABN-14 didn't happen in these 100 openings. Their causes are still unknown. The test
windows ran in separate Explorer processes. The owner's own window did too when we looked.

Checkpoints with the owner: after task 3 (recovery works), after task 5 (a first look at the strip),
and after task 7 (continue, change or stop).

## Design decisions

**Window identity.** Windows reuses window numbers. The record stores the number, process, process start
time and window class, and all must match before TabNest touches a window.

**Recovery record.** It is written to disk before a window is changed, not after. It holds window
and process numbers, never folder names. Since task 5 it
also holds where each window was before TabNest first moved it (format 2). It is a plain text file with a version number, so an old
format is never read as a new one.

**Guard process.** The same exe started in a second mode. It holds a pipe from the main process, which
Windows closes however that process ends. Then it repairs the windows and exits. It does nothing else.

**Hide or stack:**

| | Hide inactive windows | Stack them behind the active one |
|---|---|---|
| Alt+Tab and taskbar | Clean: one entry | Each tab may still show, needs extra work |
| If both processes are killed | Tabs stay invisible until the next start | Windows are still there |
| Moving the window | Only the active one moves | All must move, or catch up on switching (task 5) |

Hiding looked likely for the clean Alt+Tab, but it misses the 100 ms target and flashes every time (see
the results above). Stacking was chosen on 2026-12-29. Alt+Tab lists every tab: tidying
that would mean changing the style of every inactive window.

**No new dependencies.** Only more features of the `windows` crate already in use.

## Effect on the owner's PC

- Tests use only windows they opened. Windows will still flash open and shut for a few minutes, so I
  ask before each desktop run.
- The "restart Explorer" check closes every open folder window and blinks the taskbar. It runs once,
  only after the owner says it is a good time.
- Nothing is installed, and the registry isn't changed.

## Risks

| Risk | What we do |
|---|---|
| Windows arrive too late to avoid a visible flash | Measure it. Under 250 ms passes the gate, and the owner judges how it feels |
| Explorer fights changes to its own windows | Prefer the calls Windows supports between programs, and stop at the first sign of instability |
| The Quick Access Toolbar covers the title bar | Fall back to a strip above the window |
| A slow or stuck Explorer window blocks TabNest | Use the non-waiting forms of window calls, so one stuck window can't freeze the rest |
| Snapping and maximizing leave no room above the window | Shrink the window by the strip's height, and put it back on exit |
