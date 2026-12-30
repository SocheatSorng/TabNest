# If something goes wrong

TabNest never changes Explorer or Windows itself. It moves your folder windows, takes their buttons off the
taskbar while they are tabs, and draws the strip. Your files are never touched. So the worst case is a folder
window that is hard to find, and you can always get it back.

## A folder window is missing

Try these in order. Stop when it is back.

1. **Quit TabNest.** Click its icon beside the clock, then **Quit TabNest**. Every tab becomes a normal window at
   its old place, with its own taskbar button. **Pause** in the same menu does the same, and TabNest stays.
2. **Start TabNest again, then quit it.** If it was ended in the middle, it has a record of the windows it had
   changed, and puts them back when it starts.
3. **Look in Alt+Tab.** It lists every tab, also when a taskbar button is missing. Choose the window.
4. **The window is chosen, but you can't see it.** Press Windows key + Up arrow. That maximizes it on a display.
5. **Restart Explorer.** Open Task Manager with Ctrl+Shift+Esc, right-click **Windows Explorer**, then **Restart**.
   This closes your folder windows, so use it last.

## TabNest has stopped, or was ended in Task Manager

Nothing to do: a second, small `tabnest.exe` waits for this and puts every window back at once. If you ended both,
start TabNest once more. It repairs the rest.

## TabNest doesn't start

| It says | What to do |
|---|---|
| TabNest needs Windows 10 22H2. | It works on no other version, because Explorer is different there |
| TabNest doesn't run as administrator. | Start it normally, from the Start menu |
| TabNest is already running, or still starting. | Look for its icon beside the clock, also behind the small arrow there |
| TabNest has stopped because of a problem. | Start it again. If that keeps happening, please [report it](https://github.com/SocheatSorng/TabNest/issues) |

If it should start with Windows and doesn't, look in Task Manager under **Startup** whether it is switched off.

## The tabs are gone after Explorer restarted

If you restart Explorer in Task Manager, Explorer closes all its folder windows, with or without TabNest. Open a
folder, and it has tabs again. Your files are safe.

## Updating or uninstalling says that TabNest is still running

It stops there on purpose: nothing is removed while a folder window isn't back yet. Quit TabNest at its icon, and
try again. If there is no icon, start TabNest, quit it, and try again.

If it says that the program is missing, run the installer again and then uninstall.

## Remove everything by hand

Only if uninstalling doesn't work. Quit TabNest first, so that every window is back.

1. Delete these, if they are there. Paste the folders' names into Explorer's address bar.
   - The folder `%LOCALAPPDATA%\Programs\TabNest`, which holds the program
   - The folder `%LOCALAPPDATA%\TabNest`, which holds the settings and the record of changed windows
   - The shortcut **TabNest** in `%APPDATA%\Microsoft\Windows\Start Menu\Programs`
2. Open `regedit`. Under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion`, delete only these:
   - In `Run`, the value `TabNest`
   - In `Explorer\StartupApproved\Run`, the value `TabNest`
   - In `Uninstall`, the key `{6E1B7C52-3D0A-4B8E-9C47-52B1D7A0F3E9}_is1`

That is everything TabNest and its installer make. After uninstalling, a copy of the uninstaller may stay in
`%TEMP%`, in a folder whose name starts with `is-` and ends with `-uninstall.tmp`. You can delete that too.
