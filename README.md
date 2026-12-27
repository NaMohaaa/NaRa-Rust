# NaRa in Rust

A separate version of [NaRa](https://github.com/NaMohaaa/NEXUS), the app launcher for Windows, written in Rust.

**State: finished, tried on one PC and on throwaway machines, not published.** The NaRa that everybody uses is the C# version; it stays as it is and keeps getting
its own updates. Nothing in this project changes it, and this version never touches its files or settings.

- [What "the same" means](docs/PARITY-CONTRACT.md): what this version must do exactly like the C# one, and how that is checked.
- [What is ported](docs/PROGRESS.md), and how it was compared with the C# version.
- [Behaviour](docs/behaviour): everything the C# version does, written down from its source.
- [The trial](docs/TRIAL.md): what one page with 200 apps in Tauri cost in memory, before the real window was built.

## Where things are

`core/` holds the rules, without a window and without the Windows API. `windows/` finds, starts and removes real apps. `app/` is the window: `app/src` in Rust, `app/ui` its pages. `compare/` asks the C# version. `installer/` is the setup, and
`tools/notices.mjs` collects the licences of all libraries.

## Is it safe?

Every build is scanned with Windows Defender and stops if that finds anything. The setup is not signed, though, so Windows would still say
"Windows protected your PC" to whoever downloads it: that means "few people have this file yet", not "this is a virus".

## Build it

Needs Rust and the C++ build tools of Visual Studio 2022. `cargo run --release -p nara` builds and opens it. `cargo test --workspace` runs the tests of the Rust part, and
`node --test "app/ui-tests/*.test.mjs"` those of the pages (Node 22 or newer). Keep the build files out of OneDrive: set `CARGO_TARGET_DIR` to a folder outside it.

With `NARA_RUST_DATA` set to a folder, NaRa keeps everything there and runs beside another copy. That is good for trying things out.

`.\build.ps1 -Installer` runs all tests and makes the setup. It needs Inno Setup 6 and installs nothing.

## License

[MIT](LICENSE), like the C# version. It covers the code and the pictures of NaRa itself, not the libraries it uses and not the names and icons of other apps.

The icons in `app/ui/apps` are trademarks of their owners, and only there to show which app is meant.
