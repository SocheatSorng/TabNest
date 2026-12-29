# Security

## Report a problem

Please don't open a public issue for a security problem. Use
[a private report](https://github.com/SocheatSorng/TabNest/security/advisories/new) instead. TabNest is made by one
person in their free time, so an answer can take a while. Fixes go into the newest version only.

Leave out folder names and other private details.

## What TabNest does and doesn't do

- It runs as a normal program of your account, and never asks for administrator rights.
- It loads nothing into Explorer or any other program, and installs no keyboard or mouse hook. It hears only its own
  shortcuts, and only while a tab is in front.
- It makes no network connections and collects nothing. If you reopen a tab whose folder is on a network drive,
  Windows contacts that drive, as it does when you open the folder yourself.
- It writes no folder names to disk. Its files are in `%LOCALAPPDATA%\TabNest`: two settings, and a record of the
  windows it has changed, by number and position.
- **Start with Windows** adds one value to your own startup list.

Tests check these rules on every change. They read the source code, so they make a mistake hard, not impossible.

## What it can't protect against

Any program that runs in your account can move or close your windows, and can ask TabNest to quit. TabNest doesn't
change that.
