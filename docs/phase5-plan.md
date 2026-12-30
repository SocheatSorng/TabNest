# Phase 5 plan: release

Status: approved by the owner on 2026-12-29, with all six proposals.
Spec: [spec.md](spec.md). Results so far: [phase4-plan.md](phase4-plan.md). Tasks are tracked in PhaseBoard,
key TABN.

## Goal

Anyone with Windows 10 22H2 can download TabNest 1.0.0 from a public GitHub page, understand what it does and
doesn't do, install it, and get their windows back if anything goes wrong.

## Decisions

| # | Question | Proposal |
|---|---|---|
| 1 | Is the GitHub repo public from the first push? | Yes, with the whole history, after the privacy check in task 5. On a private repo, some of the free security checks don't run. Nothing can be downloaded until the first release |
| 2 | Is the installer signed? | Not for 1.0.0. Windows then warns about it, and the README explains that. After the release, apply to SignPath Foundation, which signs open source projects for free but chooses which ones. Even a signed installer can bring the warning at first |
| 3 | Where is the installer built? | On GitHub, from a version tag, with a checksum and GitHub's proof of which commit it was built from. The other way is to upload the one from this PC, but then nobody can check what is in it |
| 4 | Straight to 1.0.0? | Yes, without a 0.9.0 first (changed by the owner on 2026-12-30). The release is made as a draft, so the owner can download and try it before anyone else sees it |
| 5 | How do people report problems? | GitHub Issues, with a form that asks for the version and the steps, and warns not to post folder names. Security problems go through GitHub's private reports. The owner answers when they want to; the README promises no support |
| 6 | May the small desktop tests run without asking each time, as in phases 1 to 4? | Yes, with the same limits: only windows the test opened, at most five, and a notice just before. The 10-tab test, every Explorer restart, and installing or uninstalling are not included |

## Order

Problems with real windows come first, because they could change the program. Publishing comes last, because it
can't be undone.

| # | Task | Done when |
|---|---|---|
| 1 | Finish what phase 4 left open | The 10-tab test passes. The owner updates while TabNest runs, then uninstalls, and the comparison with the snapshot finds nothing left behind |
| 2 | Prove the release build | The small desktop tests for switching, opening and crashes pass, with idle CPU and memory measured at 10 tabs. No 100-try run (the owner's decision on 2026-12-30: test what people really do). TABN-14 and TABN-42 are each fixed, or explained in **Known limits** |
| 3 | Security review of the whole program | The `security-auditor` agent reads everything, not only what changed. Every must-fix item is fixed, with a test |
| | **Checkpoint** | The owner decides whether the program is good enough to show to others |
| 4 | Documents for strangers | README with a picture (fake folder names), a recovery guide, `SECURITY.md`, a changelog and the license notices of the code TabNest contains, which the installer also installs. The docs test covers the new files |
| 5 | First push | A search of all files and the history finds no personal details. The owner creates the empty repo and says yes to the push. Every workflow is green, with causes fixed and no check switched off |
| 6 | Release workflow | A tag on `main` that matches the version builds, tests and makes the installer. The part that may publish runs none of the repo's own code. A wrong tag is refused. It names one exact Rust version and uses no cache from other runs |
| 7 | 1.0.0 | After the owner's yes. The spec's success criteria are ticked off one by one. The owner installs it from the draft over the current version. The checksum and the proof are right |

Afterwards: apply to SignPath, and run the desktop tests again after each major Windows 10 update.

## Results

- Task 3, security review of the whole program on 2026-12-29: nothing critical or high, one medium and six low
  findings, all fixed.
  - A window whose display is gone was put back where that display had been. It now goes to the nearest one, however
    TabNest ends.
  - After a crash the windows' places come back at once, also while Explorer is restarting. Only their buttons wait
    for the taskbar.
  - Windows' own DLLs are only loaded from its own folder, never from beside the program.
  - TabNest refuses to run as administrator.
  - A release build no longer names the folder of whoever built it, and the build checks that.
  - The tests of the installer and of the safety rules missed some ways to break a rule. They now refuse those too,
    and compare the parts of Windows that the finished program uses with a fixed list.

- Task 2, first part, on 2026-12-29: every small desktop test passes on the reviewed version. Two tests were
  unreliable, and the program wasn't at fault. Windows' own emoji list doesn't always open for the emoji test, which
  now tries again. And with **+** clicked twice within a quarter of a second, Explorer sometimes shows the later
  window first. Both tabs show the same folder, so that test now accepts either order.

- Task 2, second part, on 2026-12-30: the 10-tab test passes. A click switches tabs in 21 to 22 ms, and Ctrl+Tab in
  63 ms (middle) to 84 ms (longest). While idle, TabNest and its guard measured 0.00% of one core and use 30 MB. Each
  tab costs Explorer about 16 MB. After a crash, every window had its taskbar button again within 525 ms.

- Task 5, first push, on 2026-12-30: the repo is public, and CI, Security and CodeQL pass on `main`.

- Task 6, release workflow, on 2026-12-30: written, and explained in [releasing.md](releasing.md). It makes only a draft,
  which the owner publishes on GitHub. A trial run on GitHub built the installer. The proof and the draft only run
  with a real tag.

## Ready for 1.0.0?

The spec's success criteria, on 2026-12-30:

| Criterion | State |
|---|---|
| Every version 1 feature works on Windows 10 22H2 | Yes: each has a desktop test, and the owner has used it |
| The small desktop tests pass on the release build | Yes, on 2026-12-29. Only the icon and the version number changed in the program since |
| Idle use with 10 tabs | Yes: 0.00% of one core and 30 MB |
| Pausing, quitting and crashing leave normal windows | Yes: tested |
| Updating while TabNest runs, and uninstalling | Yes: the owner did both with the installer from the draft. Compared with a snapshot from before the first installation, nothing of TabNest was left in the registry, the Start menu or its folders. Inno Setup left its own copy of the uninstaller (4 MB) in the temporary folder |
| The security review has no open must-fix items | Yes: all seven findings are fixed |

## What the recovery guide answers

- A folder window is missing, or lies outside the screen.
- TabNest was ended in Task Manager, or doesn't start.
- The tabs or the icon are gone after an Explorer restart.
- Uninstalling says that TabNest is still running.
- How to remove everything by hand, with the exact files and registry entries.

Each step is tried on real windows that a test opened, or by the owner, before it goes into the guide.

## What only the owner does

- Creates the GitHub repo, and switches on private security reports and Dependabot alerts.
- Signs in for the push, if Windows asks.
- Says yes to the first push and to 1.0.0, each time separately. Publishes the draft.
- Runs every installer and uninstaller.

## Risks

| Risk | What we do |
|---|---|
| The workflows have never run. GitHub's Windows isn't Windows 10 22H2 | Expect failures at the first push, and fix the causes. Tests that need real Explorer windows only run on this PC |
| Inno Setup may be missing on GitHub's machines | The release workflow installs one exact version and checks its checksum |
| People don't trust an unsigned program that moves their windows | Say plainly what it does, show the source, the checksum and the proof of the build |
| A personal detail becomes public | Search files and history before the first push. All commits already use GitHub's no-reply address |
| Someone's Explorer looks different: other language, scaling or add-ons | The report form asks for these. **Known limits** says what was tested |
| A bad release | Publish a fixed version, and mark the old one. The installer updates over any older version |

Not in this phase: automatic updates, the winget store, Windows 11 and the intent's "Later" list.
