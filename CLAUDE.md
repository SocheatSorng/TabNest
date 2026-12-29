# TabNest: project rules for Claude

Windows 11-style tabs for the real Windows 10 File Explorer, from a separate program (Rust).
Intent: [docs/intent/explorer-tabs.md](docs/intent/explorer-tabs.md). Spec and phases:
[docs/spec.md](docs/spec.md). One plan per phase: `docs/phaseN-plan.md`. Tasks: PhaseBoard, key TABN.

## Commands

- Run: `cargo run -p tabnest`. It groups every open folder window, so only the owner runs that. For a safe
  look at the program: `cargo run -p tabnest -- version`
- Format: `cargo fmt --all --check`
- Lint: `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
- Test: `cargo test --workspace --locked`
- One group: `cargo test -p tabnest --test safety` or `cargo test -p tabnest --test docs`
- Desktop tests (open and close real windows, ask the owner first):
  `cargo test -p tabnest-e2e --features desktop -- --test-threads=1`
- The 20-tab test, only with the owner's yes each time:
  `cargo test -p tabnest-e2e --features desktop --test strip -- --ignored`
- Pictures of the strip with fake tabs, in `tools/ui-harness/out/`:
  `cargo run -p tabnest-ui-harness --features pictures`
- Dependency audit: `cargo deny check`
- Everything, plus a release exe and the installer: `./build.ps1`. It installs nothing. Only the owner runs the
  installer or uninstaller
- Hooks: `pre-commit run --all-files`

## Safety rules

- Never load code into Explorer, install a keyboard or mouse hook, use the network, ask for
  administrator rights, or write machine-wide settings. `crates/tabnest/tests/safety.rs` enforces this.
  Never weaken a test to make it pass.
- Whatever happens to TabNest, every Explorer window must come back as a normal window.
- Never close an Explorer window the user didn't ask to close.
- Never write folder names or paths to a log.
- Tests that touch real Explorer windows only use windows they opened themselves, on temporary
  folders. Warn the owner before running them: windows will open and close on their screen.

## Code rules

- All `unsafe` and every Windows call live in `crates/tabnest-win`, each block with a `SAFETY` comment.
- Rules and decisions live in `crates/tabnest-core`, with unit tests.
- No `unwrap`, `expect`, `panic!` or indexing outside tests.
- Ask before adding a dependency.
- Add a test for every bug fixed.

## Working rules

- After every change: format, lint, tests and the build, then report the result.
- Branch per phase. Merge only when the owner says so (`--ff-only`), then re-run the checks on `main`.
- Never push without being asked.
- No personal paths or details in tracked files.
- Pin GitHub Actions to full commit SHAs with a version comment.
- `build.ps1` in Windows PowerShell 5.1: don't redirect its output in the same session. Run it as a
  child `powershell -File`.
- UI passes use the `tabnest-ui-designer` agent and its harness, never the owner's real windows.
