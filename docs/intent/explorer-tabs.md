# Intent: tabs for File Explorer on Windows 10

Status: confirmed by the owner on 2026-12-29.

- **Outcome:** a small Windows 10 program that gives the real File Explorer Windows 11-style tabs.
  Folders opened from elsewhere become tabs in the window that is already open.
- **User:** the owner first, on their own PC, then anyone on Windows 10 through a public GitHub
  release.
- **Why now:** Windows 10 has no Explorer tabs, and the existing add-ons are cluttered, paid, closed
  source or unreliable after updates.
- **Success:**
  - The owner uses it every day with one Explorer window, and every version 1 feature works.
  - If TabNest is closed or crashes, every open folder comes back as a normal window.
- **Constraint:** stability comes before looks. Nothing of ours loads inside Explorer, no Windows
  files are changed, and no administrator rights are needed. An occasional flicker is acceptable, and
  so is a strip above the window if the title bar proves unreliable.
- **Out of scope:** Windows 11 support, a replacement file manager, tabs for other programs, and the
  "Later" list until version 1 is released.

## Feature split

| Version 1 | Later |
|---|---|
| **+** button and Ctrl+T for a new tab | Reopen a closed tab (Ctrl+Shift+T) |
| Close with **×**, Ctrl+W or middle-click | Restore tabs after a restart |
| Switch with a click, Ctrl+Tab or Ctrl+1–9 | Drop files onto a tab to move or copy them |
| Folders opened elsewhere become tabs (can be turned off) | Pinned tabs, tab groups and colours |
| Drag to reorder tabs, or drag one out to its own window | Middle-click a folder to open it in a new tab |
| Light and dark mode, correct sizes on scaled displays | Duplicate a tab |
| Start with Windows, tray icon to pause or quit | Automatic updates |

## Other decisions

- Name: TabNest. License: MIT.
- Maintenance: automated tests and security checks on GitHub, a recheck after major Windows 10
  updates, and a test for every bug fixed.
