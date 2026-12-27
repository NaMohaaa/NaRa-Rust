# Privacy policy

NaRa collects nothing about you. It has no account, no ads and no statistics, and its makers receive no data from it.
This page is about NaRa Rust. The version in C# has [its own project](https://github.com/NaMohaaa/NEXUS).

## What stays on your PC

- In `%LOCALAPPDATA%\NaRa Rust`: your apps, favorites, collections and settings, the PC diary, the log, daily backups, and when and how often you
  opened each app with NaRa. *Clear* next to *Launch history* in Settings deletes the last one from NaRa, but not from earlier backups.
- In `Documents\NaRa Rust`: saved copies of removed registry entries, and desktop shortcuts you tidied away.

NaRa sends none of this anywhere. Three things to know:

- If OneDrive or another program backs up your Documents folder, it copies `Documents\NaRa Rust` as well.
- A file you make with *Export* contains your launch history too. Think about that before you give it to somebody.
- The log can name your apps and folders. Read it before you attach it to an issue.

## When NaRa goes online

| When | Where to | What is sent | How to stop it |
|---|---|---|---|
| Once a day, to look for a newer version; if that fails, again some hours later. **On from the start** | GitHub | The name NaRa and its version | Settings, *Updates* |
| When you choose *Check now* or *Update now* | GitHub | The same | Do not choose it |
| When you open *Get apps* or *Packs*, search there, or install an app | The Windows Package Manager on your PC asks Microsoft's public list of apps, and downloads an app from its maker | What the Windows Package Manager sends | Do not open these pages. You can hide them from the sidebar, but *Get it again* in the PC diary, *Look for … in Get apps* in the search and a `.narapack` file still open them |
| When you click a link: the website, license or terms of an app, the download page of NaRa, the Microsoft Store | That site, in your browser or the Store | What your browser or the Store sends | Do not click it |

As with any visit to a website, the other side sees your IP address. These services have rules of their own:
[GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement),
[Microsoft](https://www.microsoft.com/privacy/privacystatement). For an app you install, the privacy policy of its maker applies.

NaRa draws its window with Microsoft Edge WebView2, a part of Windows. Its pages come with NaRa and load nothing from the internet. WebView2 itself
can send Microsoft data about its use, according to the diagnostics setting of your Windows: Windows Settings, *Privacy & security*, *Diagnostics & feedback*.

## Removing everything

Uninstall NaRa Rust in Windows Settings and answer **Yes** when it asks whether to delete your settings. `Documents\NaRa Rust` stays until you delete it.

Questions: [open an issue](https://github.com/NaMohaaa/NaRa-Rust/issues). Issues are public.
