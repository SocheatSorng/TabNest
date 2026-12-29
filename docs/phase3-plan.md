# Phase 3 plan: dragging and the final look

Status: approved by the owner on 2026-12-29, with all five proposals.
Spec: [spec.md](spec.md). Results so far: [phase2-plan.md](phase2-plan.md). Tasks are tracked in PhaseBoard,
key TABN.

## Goal

Tabs can be dragged to a new order, out to a window of their own, and back. The strip looks at home in
Windows 10's Explorer, in light and dark mode, at every display scale. The tray icon, pausing, settings
and the installer are phase 4.

## Decisions

| # | Question | Proposal |
|---|---|---|
| 1 | What does a tab become when you drag it out? | A window with its own strip, so you can add tabs to it and drag it back. **Move to its own window** then does the same. Today that window stays a normal one, with no way back into the tabs |
| 2 | Which window gets a folder opened from elsewhere, when several have tabs? | The one you used last, as the spec already says |
| 3 | What do you see while dragging? | The tab's name follows the pointer, and a line shows where it will land. The folder window itself moves only when you let go, and Esc cancels. This is calmer than Windows 11, and a crash halfway leaves every window where it was |
| 4 | Both displays run at 100% and apps use the light theme. How do we check dark mode and scaling for real? | Pictures with fake tabs cover every combination. Then the owner turns on dark mode, and 125% on one display, for a few minutes each. TabNest never changes these settings |
| 5 | May the desktop tests run without asking each time, as in phases 1 and 2? | Yes, with the same limits: only windows the test opened, at most five, about a minute, and a notice just before. The 20-tab test and every Explorer restart are still asked separately |

## Order

Several strips come first, because dragging out needs them and they change the most code that already
works. The look comes after dragging, so everything it has to draw is known by then.

| # | Task | Done when |
|---|---|---|
| 1 | Several strips | **Move to its own window** gives a window with its own strip, **+** and shortcuts. Opened folders join the one used last. Each has one taskbar button. A crash still gives every window back |
| 2 | Drag to reorder | A tab lands where the line shows. Esc, or letting go in the same place, changes nothing. A normal click still switches at once |
| 3 | Drag out | Letting go away from any strip gives the tab its own window at the pointer, always fully on a display |
| 4 | Drag into another strip | The tab joins at the line. A window whose last tab leaves loses its strip, and no folder is closed |
| | **Checkpoint** | The owner tries dragging, also between the two displays |
| 5 | Picture harness | `tools/ui-harness/` draws the real strip with fake names, light and dark, 100% to 200%, 1 to 30 tabs. It opens no Explorer window |
| 6 | Final look, light | Rounded tabs, folder icon, clear hover, pressed and active states, drawn without flicker |
| 7 | Dark mode and high contrast | The strip follows Explorer's theme and changes with it while running |
| 8 | Scaling and two displays | The strip has the right size after moving to a display with another scale |
| 9 | Full names | Pointing at a tab shows its full name, which narrow tabs need most |
| 10 | UI pass | The `tabnest-ui-designer` agent finds nothing left to fix. The 20-tab test runs once more, if the owner agrees, and also measures Explorer's own memory (TABN-24) |
| | **Checkpoint** | A day of use on both displays, with a few minutes of dark mode and of 125%. Then: continue, change or stop |

## Design decisions

**Dragging without a hook.** While the button is down, Windows sends the pointer's position to the strip
where it was pressed, even outside it. So no mouse hook is needed. Esc is claimed with `RegisterHotKey`
only during a drag. A drag starts after the distance Windows itself uses, so a shaky click stays a click.

**Rules without windows.** Where a tab lands, which strip it joins and what is left behind are decided in
`tabnest-core`, with unit tests. A drag names the window it moves, never a position, as clicks do.

**Drawing.** Direct2D and DirectWrite, as in the spec, for smooth corners and sharp text. They are part of
the `windows` crate, so there is **no new dependency**. If they fail, the simple drawing used today takes
over, so there is always a strip.

**Settings that are read, never written:** the light or dark theme, high contrast, and display scale.
There are no registry changes in this phase.

## Risks

| Risk | What we do |
|---|---|
| Several strips break what works now | Task 1 adds no dragging, and every phase 2 test must still pass unchanged, except the one for a window that stays normal |
| A tab gets lost between two strips | One change moves it. A unit test tries every order of moves and checks that each window is in exactly one place |
| The strip stays behind a window (TABN-14, seen once) | More strips make it more likely to show up. The event history then says why, and it gets a test and a fix |
| Direct2D uses more memory | Measure against the 60 MB limit with 20 tabs |
| Explorer's title bar is not quite the colour we expect | Compare pictures of a test window in both themes, and copy what is really there |
| Tabs that stay open through an Explorer restart | Still open (TABN-15), and not part of this phase. Settled before any public release |

## Results

The 20-tab test ran once with the final look, on 2026-12-29:

- TabNest and its guard: 30.6 MB and 0.10% of one core while idle. The limits are 60 MB and 0.5%.
- A click switched tabs in about 21 ms. Ctrl+Tab took 111 ms in the middle and 150 ms at most.
- After a crash, all 19 windows still open had their taskbar button back within 263 ms.
- Explorer itself used about 16 MB more for each open folder window, 321 MB for 20.

The owner tried dragging with a real mouse, and later reported that all is well with the final look. That
was on the same day, so the full day of use is still to come. TABN-14 stays open until then.
