# Code signing policy

**State: NaRa is not signed yet.** We plan to apply to the [SignPath Foundation](https://signpath.org), which signs open source programs for
free. Until it accepts NaRa, neither the setup nor `NaRa Rust.exe` has a signature. If you find one that has, it is not from us.

Once accepted, this applies: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What gets signed

- Only the setup of NaRa and the programs in it that are built from the source code in this repository.
- Only files that GitHub Actions built from the `main` branch ([build.yml](../.github/workflows/build.yml)). A setup is published only after all tests passed.
- Never a file from somebody's own PC, and never parts from others. Those are named in `THIRD-PARTY-NOTICES.txt` in the program folder.

## Who does what

| Role | Who |
|---|---|
| Authors, who may change the code | [NaMohaaa](https://github.com/NaMohaaa) |
| Reviewers, who check every change that comes from somebody else | [NaMohaaa](https://github.com/NaMohaaa) |
| Approvers, who allow each signature by hand | [NaMohaaa](https://github.com/NaMohaaa) |

Everybody with one of these roles must use two-factor authentication for GitHub and SignPath before anything is signed.

## What NaRa changes on your PC

NaRa installs, changes or removes another app only when you tell it to, and shows what it will do first. The setup makes NaRa open
`.narapack` files. Starting with Windows, hiding the desktop icons and tidying desktop shortcuts happen only if you choose them, and can be
undone in Settings. NaRa can be uninstalled in Windows Settings. What it sends over the internet is in the [privacy policy](PRIVACY.md).

## Something wrong?

If a file of NaRa looks harmful or its signature looks odd, please [open an issue](https://github.com/NaMohaaa/NaRa-Rust/issues). For a signature
of the SignPath Foundation you can also write to support@signpath.io.
