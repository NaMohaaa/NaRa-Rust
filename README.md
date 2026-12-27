<img src="docs/images/nara.gif" width="128" align="right" alt="Purple fire on black, the picture of NaRa">

# NaRa in Rust

One place for every app on your PC. NaRa finds what is installed, keeps the list up to date by itself, and opens anything with a click or a
few letters. It works offline and needs no account. On a new PC it can also download the apps you need. In English and Arabic.

This is NaRa written again in Rust, so that it needs little while it waits: about 30 MB with its window closed, measured on one PC.

**[Download NaRa Rust](https://github.com/NaMohaaa/NaRa-Rust/releases/latest)** (free, Windows 10 and 11)

![NaRa showing the apps of a PC](docs/images/home.png)

- **Get apps and packs.** Set up a new PC in one go: choose Discord, Steam, Chrome and others from one page, or a whole pack, and share your own pack as a file.
- **PC diary.** Something stopped working since yesterday? See day by day what was added, updated or removed, and what now starts with Windows.
- **Burn it.** Uninstalls an app together with what it leaves behind, while its icon burns to ash. Or tick several and be rid of them in one go.
- **Living fire.** The flames on the home page are calm while your PC rests and wild while it works hard. One can burn on your desktop too.

![Apps to install from one page](docs/images/get-apps.png)

## This one or the one in C#?

There are two versions of NaRa, and both look and do nearly the same. The [one in C#](https://github.com/NaMohaaa/NEXUS) came first. They can be on the
same PC: this one is called *NaRa Rust*, has its own data, and never touches the other. Each gets only its own updates.

**Moving over from the C# version:** choose *Export* in its Settings, then *Import* in the Settings of this one. Favorites, collections, settings
and packs come along. The PC diary starts anew. Quit the C# version first if **Alt+Space** should open this one.

## Install

1. Download `NaRa-Rust-Setup-….exe` from the [latest release](https://github.com/NaMohaaa/NaRa-Rust/releases/latest) and run it.
2. Windows may say **"Windows protected your PC"**, because NaRa is not code-signed. Choose **More info**, then **Run anyway**.
3. Press **Alt+Space** and type the name of an app. If another app already uses that, such as the C# version, it is usually **Win+Alt+N**. You can change it in Settings.

![Quick search](docs/images/search.png)

It needs 64-bit Windows 10 (version 2004 or newer) or Windows 11; PCs with an ARM processor need Windows 11. It draws its window with
*Microsoft Edge WebView2*, which Windows 11 always has. If a Windows 10 PC lacks it, NaRa says so; it is free
[from Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/). NaRa needs no administrator rights and installs only for you, in
`%LOCALAPPDATA%\Programs\NaRa Rust`.

**No "Run anyway"?** Some Windows 11 PCs have *Smart App Control* switched on, which blocks apps that are not signed. NaRa cannot run
there for now. Turning that protection off for one app is not worth it.

**Is it safe?** The message means "few people have this file yet", not "this is a virus". Every build is scanned with Windows Defender and
stops if that finds anything. Each release lists the SHA-256 of its setup: compare it with `Get-FileHash` in PowerShell.

**Update:** when a new version is ready, NaRa asks you to install it before you go on. One click does it, and your settings stay. If it doesn't work, for example without internet, you can go on with the version you have. Whoever switches off *Check for updates* in Settings is not asked.
**Uninstall:** in Windows Settings, like any other app.

If something is wrong, [open an issue](https://github.com/NaMohaaa/NaRa-Rust/issues) and describe what you did. The log is in `%LOCALAPPDATA%\NaRa Rust\logs`;
read it before you attach it, because it can name your apps and folders.

**Not tried yet:** a real Windows 10 PC (Windows Server 2022, which is built like it, was tried), several monitors with different scaling, and
listening with a screen reader.

## Your data

NaRa collects nothing about you. Once a day it asks GitHub if there is a newer version, which you can switch off in Settings, under *Updates*. *Get apps* and *Packs*
go online when you open them. All of it is in the [privacy policy](docs/PRIVACY.md).

## Code signing policy

NaRa is not signed yet. We plan to apply to the [SignPath Foundation](https://signpath.org), which signs open source programs for free.
Who may change, review and sign what: [code signing policy](docs/CODE_SIGNING.md).

## Build it yourself

Needs Rust and the C++ build tools of Visual Studio 2022. `cargo run --release -p nara` builds and opens it. `cargo test --workspace` runs the tests of the Rust part, and
`node --test "app/ui-tests/*.test.mjs"` those of the pages (Node 22 or newer). Keep the build files out of OneDrive: set `CARGO_TARGET_DIR` to a folder outside it.

With `NARA_RUST_DATA` set to a folder, NaRa keeps everything there and runs beside another copy. That is good for trying things out.

`.\build.ps1 -Installer` runs all tests and makes the setup. It needs Inno Setup 6 and installs nothing.

`core/` holds the rules, without a window and without the Windows API. `windows/` finds, starts and removes real apps. `app/` is the window: `app/src` in Rust, `app/ui` its pages. `compare/` asks the C# version. `installer/` is the setup, and
`tools/notices.mjs` collects the licences of all libraries.

To release a new version, raise the version in `app/Cargo.toml` and `Cargo.lock`, write in [CHANGELOG.md](CHANGELOG.md) what is new, and push. If all tests on clean
Windows machines pass, GitHub publishes it ([publish.sh](tools/publish.sh)), and every NaRa Rust offers it. Do not rename the repository or the account: installed copies ask at this address.

How it was made the same as the C# version:

- [What "the same" means](docs/PARITY-CONTRACT.md), and how that is checked.
- [What is ported](docs/PROGRESS.md), how it was compared, and what differs on purpose.
- [Behaviour](docs/behaviour): everything the C# version does, written down from its source.
- [The trial](docs/TRIAL.md): what one page with 200 apps in Tauri cost in memory, before the real window was built.

## License

[MIT](LICENSE). It covers the code and the pictures of NaRa itself, not the libraries it uses; their licences are in the program folder, in `THIRD-PARTY-NOTICES.txt`.
The names and icons of the apps in *Get apps* and *Packs* are trademarks of their owners, and only there to show which app is meant. NaRa is not connected with any of them.
