# TabNest

Windows 11-style tabs for the real Windows 10 File Explorer.

**Status: early development.** The program starts and checks your Windows version. There are no tabs
yet. The plan is in the [spec](docs/spec.md).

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
| Run | `cargo run -p tabnest` |
| Try the rough tabs on the folder windows open now | `cargo run -p tabnest -- try` |
| Test | `cargo test --workspace --locked` |
| Everything, plus a release exe in `dist\` | `.\build.ps1` |

There is no installer yet. It comes in phase 4.

## Contributing

Install the commit checks once with `pre-commit install`. They look for leaked secrets, formatting
problems and unsafe workflow settings before each commit.

## License

[MIT](LICENSE)
