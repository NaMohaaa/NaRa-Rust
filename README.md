# NaRa in Rust

A separate version of [NaRa](https://github.com/NaMohaaa/NEXUS), the app launcher for Windows, written in Rust.

**State: the core and the Windows part are done, the window is being built, and there is nothing to install yet.** The finished NaRa is the C# version; it stays as it is and keeps getting
its own updates. Nothing in this project changes it, and this version never touches its files or settings.

- [What "the same" means](docs/PARITY-CONTRACT.md): what this version must do exactly like the C# one, and how that is checked.
- [What is ported](docs/PROGRESS.md), and how it was compared with the C# version.
- [Behaviour](docs/behaviour): everything the C# version does, written down from its source.
- [The trial](docs/TRIAL.md): one page in Tauri with 200 apps, and how much memory it needs.

## Where things are

`core/` holds the rules, without a window and without the Windows API. `windows/` finds, starts and removes real apps. `app/` is the window. `trial/` is the trial. `compare/` asks the C# version.

## Build the trial

Needs Rust and the C++ build tools of Visual Studio 2022. `cargo test` runs the tests, `cargo run --release -p nara-trial -- --lang ar` opens it in Arabic.
Keep the build files out of OneDrive: set `CARGO_TARGET_DIR` to a folder outside it.

The icons in `trial/ui/apps` are trademarks of their owners, and only there to show which app is meant.
