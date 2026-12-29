# TabNest

Windows 11-style tabs for the real Windows 10 File Explorer.

**Status: early development.** Tabs open, close, switch and can be dragged, and folders you open become
tabs. An icon beside the clock pauses it and holds the settings. An installer is missing. The plan is in the [spec](docs/spec.md).

## What it will do

- Put a tab strip on File Explorer, with **+**, close, switch and drag.
- Open new folders as tabs in the window you already have.
- Stay outside Explorer: it runs as its own program, needs no administrator rights, and makes no
  network connections.

## Requirements

Windows 10 22H2 (build 19045), 64-bit. Other versions are refused.

To build it you also need [Rust](https://rustup.rs) (stable), the Visual Studio 2022 C++ build tools,
and [cargo-deny](https://github.com/EmbarkStudios/cargo-deny).

## Run, test and build

In your project folder:

| Task | Command |
|---|---|
| Run it. The folders that are open become tabs | `cargo run -p tabnest` |
| Stop it from a terminal | `cargo run -p tabnest -- quit` |
| Test | `cargo test --workspace --locked` |
| Everything, plus a release exe in `dist\` | `.\build.ps1` |

There is no installer yet. It comes in phase 4.

## Using the tabs

| To | Do this |
|---|---|
| Open a tab | **+** or Ctrl+T, or open any folder |
| Close a tab | **×**, a middle-click or Ctrl+W |
| Switch tabs | A click, Ctrl+Tab, Ctrl+Shift+Tab, or Ctrl+1 to Ctrl+8. Ctrl+9 is the last tab |
| Change the order | Drag a tab. A blue line shows where it lands, and Esc cancels |
| See two folders side by side | Drag a tab out of the strip, or right-click it, then **Move to its own window** |
| Bring a tab back | Drag it into the other strip |
| Stop TabNest | Right-click a tab or click the icon beside the clock, then **Quit TabNest** |

With many tabs, only the active one stays easy to read, and the **×** disappears. Point at a tab to see
its whole name. Use a middle-click, Ctrl+W or the right-click menu to close one then.

The tabs follow the light, dark and high contrast settings of Windows.

A folder you open joins the window with tabs that you used last.

## The icon beside the clock

Windows may hide it behind the small arrow there. Click it for this menu:

| Item | What it does |
|---|---|
| **Open folders as tabs** | On: folders you open become tabs. Off: each gets a window of its own, and only **+** and Ctrl+T add tabs |
| **Start with Windows** | Starts TabNest when you sign in. It adds one value to your own startup list, and unticking removes it |
| **Pause** | Every tab becomes a normal window at once, and new folders are left alone |
| **Resume** | Makes tabs of the open folders again. Starting TabNest again does the same |
| **Quit TabNest** | Stops it |

If you switched TabNest off in Task Manager, under **Startup**, switch it on there again.

When TabNest stops, every folder is a normal window again. The shortcuts belong to TabNest only while a
tab has the focus.

## Contributing

Install the commit checks once with `pre-commit install`. They look for leaked secrets, formatting
problems and unsafe workflow settings before each commit.

## License

[MIT](LICENSE)
