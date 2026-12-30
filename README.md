# TabNest

Windows 11-style tabs for the real Windows 10 File Explorer.

![The tabs in light and dark mode, one of them with an emoji](docs/tabs.png)

Every folder window becomes a tab in one window, and folders you open join it. Each tab is still a real Explorer
window, so everything in it works as before. If TabNest stops, for whatever reason, your folders are normal windows
again.

**[Download TabNest](https://github.com/SocheatSorng/TabNest/releases/latest)** for Windows 10 22H2 (build 19045),
64-bit. It refuses other versions of Windows. It's free and open source.

- It runs as its own program and loads nothing into Explorer.
- It needs no administrator rights and makes no network connections.
- It changes no Windows files, and uninstalling removes everything it made.

## Install, update and uninstall

Download `TabNest-<version>-setup.exe` and run it. It installs TabNest for your account only.

- **Windows may warn you** that it protected your PC, because the installer isn't signed. If you downloaded it from
  this project's page, choose **More info**, then **Run anyway**.
- **To check the download**, run `Get-FileHash .\TabNest-<version>-setup.exe` in PowerShell, in the folder where it is.
  It must show the same code as `SHA256SUMS.txt` on the download page. GitHub builds the installer from the source
  code here, and keeps a [signed proof](https://github.com/SocheatSorng/TabNest/attestations) of that.
- **To update**, run the newer installer. It asks a running TabNest to quit first, so your folders become
  normal windows. Your settings stay. TabNest never looks for updates by itself.
- **To uninstall**, use **Apps & features** in Windows Settings. It asks TabNest to quit in the same way, then
  removes the program, its settings and the startup value.

## Using the tabs

| To | Do this |
|---|---|
| Open a tab | **+** or Ctrl+T, or open any folder |
| Close a tab | The **×** on the tab, a middle-click or Ctrl+W |
| Close the window with all its tabs | The window's own **×**, at the top right |
| Reopen what closed last | Ctrl+Shift+T. After a window's own **×**, all its tabs come back. Press it again for the one before |
| Switch tabs | A click, Ctrl+Tab, Ctrl+Shift+Tab, or Ctrl+1 to Ctrl+8. Ctrl+9 is the last tab |
| Change the order | Drag a tab. A blue line shows where it lands, and Esc cancels |
| See two folders side by side | Drag a tab out of the strip, or right-click it, then **Move to its own window** |
| Bring a tab back | Drag it into the other strip |
| Show an emoji instead of the name | Right-click the tab, then **Choose an emoji**. **Win + .** opens Windows' own list. **Remove the emoji** brings the name back |
| Stop TabNest | Click the icon beside the clock, then **Quit TabNest** |

With many tabs, only the active one stays easy to read, and only that one has a **×**. Point at a tab to see
its whole name. To close another one, use a middle-click or the right-click menu. A **×** that has just appeared
ignores a click for a moment, so that a double-click on a tab doesn't close it.

A tab keeps its emoji until you close it or TabNest stops. Nothing about it is saved. Windows 10 has no pictures
of country flags, so those show as two letters.

Ctrl+Shift+T works while a tab is in front, so open any folder first if you closed them all. TabNest remembers the
last 20 times that something closed, in memory only, and forgets them when it stops. Searches, ZIP files and
folders that no longer exist don't come back.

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

## Known limits

The preview you get by pointing at the taskbar button, and the pictures in Alt+Tab, show the folder without
its tabs. All tabs are still open.

Tested on one PC with two displays, on Windows 10 22H2 in English. Other languages and programs that change
Explorer may behave differently.

Every tab uses as much memory in Explorer as a window of its own, about 16 MB. TabNest itself uses about 30 MB.

## If something goes wrong

The [recovery guide](docs/recovery.md) brings back a missing folder window, and says how to remove everything by
hand. To report a security problem, see [SECURITY.md](SECURITY.md). What changed is in the
[changelog](CHANGELOG.md).

## Build it yourself

You need [Rust](https://rustup.rs) (stable), the Visual Studio 2022 C++ build tools,
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny), and [Inno Setup 6](https://jrsoftware.org/isinfo.php) for
the installer. How it works and why is in the [spec](docs/spec.md).

In your project folder:

| Task | Command |
|---|---|
| Run it. The folders that are open become tabs | `cargo run -p tabnest` |
| Stop it from a terminal | `cargo run -p tabnest -- quit` |
| Test | `cargo test --workspace --locked` |
| Everything, plus the program and its installer in `dist\` | `.\build.ps1` |

## Contributing

Install the commit checks once with `pre-commit install`. They look for leaked secrets, formatting
problems and unsafe workflow settings before each commit.

## License

[MIT](LICENSE). The program contains code from the projects in [THIRD-PARTY.txt](THIRD-PARTY.txt).
