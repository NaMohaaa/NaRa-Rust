# What is ported

The C# version 1.3.1 has every repair that was found while this version was made, and the same new things on its pages. "Different on purpose"
below names what still differs. On the developer's PC both find the same 272 apps in the same 730 places, equal in every field.

| Part of the C# version | Here | State |
|---|---|---|
| `Nexus.Core/Search` | `core/src/search` | Done, 2026-12-26 |
| `Nexus.Core/Model` | `core/src/model` | Done, 2026-12-27 |
| `Nexus.Core/Discovery` | `core/src/discovery` | Rules, manifests, merger, differences: done, 2026-12-26. The source runner and catalog service: done, 2026-12-27. The sources themselves are in `windows/src/discovery` |
| `Nexus.Core/Categorization` | `core/src/categories` | Done, 2026-12-26 |
| `Nexus.Core/Storage` | `core/src/storage` | Files, settings, export, import and backups: done, 2026-12-27 |
| `Nexus.Core/Library` | `core/src/library` | Done, 2026-12-27 |
| `Nexus.Core/Localization` | `core/src/language` | Done, 2026-12-27 |
| `Nexus.Core/Diary` | `core/src/diary` | Done, 2026-12-27. What starts with Windows is read in `windows/src/integration` |
| `Nexus.Core/Packs` | `core/src/packs` | Done, 2026-12-27 |
| `Nexus.Core/Store` | `core/src/store` | The shelf, the queue, the ranking and the errors: done, 2026-12-27. WinGet itself is in `windows/src/store` |
| `Nexus.Core/Updates` | `core/src/updates` | Done, 2026-12-27. Going online and starting the setup are in `windows/src/updating` |
| `Nexus.Core/Uninstalling` | `core/src/uninstalling` | The rules: done, 2026-12-27. Reading the PC and removing are in `windows/src/uninstalling` |
| `Nexus.Core/Fire` | `core/src/fire`, `app/ui/js/fire.js` | Done, 2026-12-27. In Rust for the fire on the desktop, in the page for the ones in the window |
| `Nexus.Windows` | `windows/src` | Done, 2026-12-27 |
| `Nexus.App`, the installer | `app`, `installer` | Done, 2026-12-27. Built, never installed |

What each part has to do is written down in [behaviour](behaviour): the core ([discovery, search, library](behaviour/core-discovery-search.md),
[data and features](behaviour/core-data-features.md)), [Windows](behaviour/windows.md) and [the interface](behaviour/app-interface.md). These
pages come from reading the C# code; where a comparison says something else, the comparison is right.

## Search

- All cases of the C# `SearchEngineTests` and its keyboard tests pass, except two that have no counterpart: the one that rebuilds the index
  during a search (an index never changes here, so a test that shares one between threads stands in), and the speed limit
  (`cargo run --release -p nara-core --example speed` measures instead).
- `compare/csharp` makes random apps and queries in Latin, Arabic and eight other scripts, asks the C# version, and writes its answers down.
  `core/tests/same_as_csharp.rs` asks the Rust version the same. Same means: the same apps in the same order, the same highlighted parts,
  and scores that differ by less than a billionth.
- 790,128 searches (seeds 2 to 5), of which 520,376 found something: **no difference**. A small recording of 3,155 searches (seed 1) is part of
  the tests.
- The first comparison found 3 differences in 197,548 searches: .NET orders names with emoji by character, not by UTF-16 unit. Fixed.

## Finding apps and sorting them into categories

- The C# tests of the rules, the merger and the categories pass under the same names. One has no counterpart: here a categorizer cannot fail.
- `compare/csharp` asks the C# version about random input: texts made from its own 48 patterns, so that each of them matches or just misses, and
  made-up PCs whose programs share folders, names and vendors, scanned three times while programs come, go and are updated.
  `core/tests/rules_same_as_csharp.rs` compares every field of every app, also as written to the file. On the developer's PC parts of its real scan
  are mixed in; that recording never enters this repository.
- 3,152,151 questions about 28 single rules and 110,250 scans with 825,182 apps (seeds 2 to 7 and 100 to 102): **no difference**. Small
  recordings (seed 1) are part of the tests; the one of the rules asks for each of the 2,239 values in the category table.
- Comparing without case was tried with all 63,488 characters .NET sees as one. Twelve letters differ, all new in Unicode 16 and 17.
- The comparison found these, all fixed: "All" as the name for all sources was refused, and two cases with a folder name that ends in a space.
  A review found more, fixed too: a server's shared folder added by hand lost its name, and big Steam files took minutes to read.
- One scan with 729 findings becomes 274 apps in 38 ms, and the program grows from 1.5 to 5.2 MB with all patterns compiled
  (`cargo run --release -p nara-core --example scan <scan-cache.json>`).

Different on purpose:

- A Steam file nested deeper than 64 levels is refused, so that no file can exhaust the stack.
- In patterns "ſ" counts as "s"; vowel signs that some Indian scripts write beside a letter, Roman numerals such as "Ⅱ" and letters beyond
  U+FFFF belong to a word; and a search that needs more than a million steps, in texts of 60,000 characters or more, finds nothing.

## Files, settings, library and backups

- The C# tests of the settings, the library, the backups and the hotkeys pass under the same names.
- `compare/csharp` makes files as a person, a crash or a stranger could leave them: values of the wrong type, unknown names, cut-off text,
  a damaged main file with a good or bad older copy. It also makes random changes to a library, imports, and asks what is shown in each of the
  five orders. `core/tests/data_same_as_csharp.rs` compares the values, the copies left on the disk and the texts of the errors.
- 301,732 questions (seeds 11 to 14, 21 to 24, 31 to 33 and 41 to 44), 66,520 of them whole files, imports, changes and views: **no
  difference**, except the last of 16 digits in one score, because the two languages round a power differently. A small recording (seed 1) is
  part of the tests. The developer's own settings, library and backups gave the same result too; they never enter this repository.
- The comparison found these, all fixed: a comma at the end of a choice ("Dashboard,") was refused, several joined names were refused, a schema
  number of the wrong type left no `.damaged` copy, dates before 1601 or with a dot and no fraction, and an app that gets a new id lost its place
  in the list, which decides between equal ones later.
- Reviews found what such a comparison cannot see, all fixed: a save that failed had replaced the good `.bak` already; a locked file could be
  lost with the second save; a small import could take gigabytes of memory; a date at the end of the year 9999 stopped the program on a PC
  west of London; and huge libraries took minutes, because every app was compared with every category.

Different on purpose:

- A save first swaps in the new file and then makes the one before it the `.bak`. If that is not possible, it stays as `.old`, which is read
  before the `.bak`. A locked `.bak` that was needed at the start is kept as `.bak.unread`.
- A file with the same name twice in one object is read, and the last one counts. The C# version gives up on it when it also needs a repair.
- Half of a character written as an escape ("\ud800") makes the whole file damaged, and 128 nested levels are allowed instead of 64.
- Letters are written as they are and not as escapes. Both versions read both.
- The folder of the data, sorting names in the way of the Windows language, and recognizing NaRa's own programs come with the Windows part. The
  Rust version gets a folder of its own, so that it can never change the files of the C# version.

## PC diary, packs and the shelf

- The C# tests of the diary, the packs and the shelf pass under the same names. The one about the icons of the shelf comes with the interface.
- `compare/csharp` makes PCs on which apps, games, startup entries, drives and the clock change at random for 40 scans, and asks the C# version
  after each of them. 2,000 such PCs (seeds 1 to 8), 80,000 scans: **no difference** in any line of the diary or anything it remembers. 10,000
  questions about what the page shows, and random pack files, damaged diaries and exports with packs (seeds 61 to 63 and 71 to 73) gave none either.
- The comparison found one mistake, fixed: a file of packs with a schema number of the wrong type left no `.damaged` copy.
- Reviews found what the comparison cannot see, all fixed: an app in a file from a stranger could hide what the import changes about an installed
  one; a daily backup made during an import held half of it; and a midnight that the clock skips, as in Cuba, Chile and the Azores, counted to
  the day before. Of the 1,630,512 midnights from 2000 to 2030 in 144 time zones one is still on the wrong day (Samoa, 1 January 2012); in
  .NET it is 15.

Different on purpose:

- A startup entry that Windows names twice counts once. "Today" and "a week" go by the date, also on the day the clocks change.

## Store, updates and uninstalling

- The C# tests of the three pass under the same names. `core/tests/uninstall_same_as_csharp.rs` compares 21 kinds of answers; for uninstalling
  `compare/csharp` makes whole PCs with apps, records, shortcuts, links, 8.3 names and folders of other makers, before and after an uninstaller ran.
- About 34,000 such PCs and 660,000 other answers, **no difference**. 8 of 9 mistakes planted on purpose were caught.
- Three reviews then found 17 mistakes that both versions shared or that a comparison cannot see, all fixed, each with a test. The C# version has
  the same repairs since its version 1.3.1. After that: 6,000 new PCs and 126,396 other answers (seed 78), **no difference**.

What the reviews made more careful, in both versions:

- The uninstaller of an app that lies in a folder further down ("Suite\Other\uninstall.exe") is not taken for that of a program in "Suite".
  If its maker forbids removal, that still counts for both.
- Uninstallers of other apps protect their folder also when Windows knows them as "C:\PROGRA~1\…".
- A program without a folder of its own is not offered when it lies in the folder of another installation, such as "C:\msys64".
- A folder is never offered as a program file.
- A record can only start a program that is there, or an address of a known launcher such as `steam:`.
- A folder that cannot be listed counts as one that may hold work, so it is not ticked. Commands of more than 32,767 characters count as none.

Different on purpose in the store and the updates:

- Cancelling twice, or from inside a listener, is harmless, and a cancelled app can be added again at once.
- Only a release that GitHub confirmed in this session is started, by the real path of the checked file, which stays locked. A release that was
  taken back is no longer used. Cancelling also works while another download runs and while the file is checked.
- The search of the store compares names by character and not in the way of the Windows language; 26 named HTML entities are known, not 253; and
  an answer "gone" (410) counts as an outdated release.
- Two uninstall records are the same if all their values are. One unreadable registry key no longer loses a whole source.

## Windows

- `windows/` is the only part with unsafe code. Every such block says why it is right.
- On the same PC both versions find the same 271 apps with the same launch commands, publishers, versions and categories, and offer the same leftovers
  for each of them. The icons were compared one by one.
- 156 tests work with real shortcuts, folders, registry keys, icons, the Recycle Bin and a web server of their own, all below folders and keys made for
  the test. Two more go online when asked to (`-- --ignored`).
- Three reviews (safety, removing, going online) found 21 mistakes, all fixed. The first three below are fixed in the C# version too, since 1.3.1.

Different on purpose:

- The registry file that runs with administrator rights is called by the path that the open file really has. A link swapped in a moment later no
  longer leads Windows to another file.
- An app on a drive that was pulled out is not "gone", so its entry stays.
- Icons in programs on a stick are read in a way that only fails when the stick is pulled out. Mapped memory would end the whole program.
- When a drive or server goes away in the middle of listing a folder, the last result stays. An extra folder that is away does not hide the others.
- A program that was in use during a scan is looked at again in the next one.
- A cancelled installation counts as cancelled up to the step that was really shown. While WinGet connects, other work can still be cancelled.
- What a proxy says instead of GitHub is no answer of GitHub.
- `.url` files are read by section; addresses of launchers and ids of Store apps also count when they stand in ordinary shortcuts.
- The backup of a registry entry keeps its exact bytes.
- NaRa goes online with Windows' own WinHTTP. That needs no further library, and proxies and certificates work as they are set up.

## Comparing again

After a change to the C# version (needs the .NET 10 SDK and a finished build of it):

```
dotnet build compare/csharp -c Release
Record.exe search <file> <seed> <libraries> [names.txt]
Record.exe rules <file> <seed> <rounds>
Record.exe merge <file> <seed> <PCs> [scan-cache.json]
Record.exe data <file> <seed> <rounds> [data folder of NaRa]
Record.exe diary <file> <seed> <PCs>
Record.exe uninstall <file> <seed> <PCs>
NARA_RECORDED=<search file> NARA_RECORDED_RULES=<rules file> NARA_RECORDED_PCS=<merge file> NARA_RECORDED_DATA=<data or diary file> NARA_RECORDED_UNINSTALL=<uninstall file> cargo test --release -p nara-core
```

## The window

How it is made:

- Rust keeps everything that is true; a page only draws it. So the page can be thrown away 20 seconds after the window is closed, and what it wants to
  find again is kept as a note in Rust. With the window closed NaRa needs 29 MB and one process, also with the fire on the desktop. With the window
  open it is about 145 MB in seven processes, of which six are WebView2 (release build, 212 apps, Windows 11).
- Uninstalling runs in a thread of its own, step by step, and goes on when the window is closed. The page gets the step to show and sends back what was
  chosen, with the number of the step, so an old answer never counts for a new question.
- The pages are plain HTML, CSS and JavaScript without a framework or a build step. They can only call the commands of NaRa, load nothing from outside,
  and links open in the browser after a check.
- A window is shown when its page has drawn itself, or after 4 seconds in any case.
- `app/ui-tests` checks that every text has its Arabic. The window was also driven with real keys and mouse moves: choosing, dragging, own order,
  collections, menus, dialogs, packs, quick search, and closing, enlarging, reopening and quitting. That found three faults, all fixed: enlarging the window hid it,
  quitting while NaRa is the desktop ended in a crash, and a choice made on one page went along to the next.

- Four independent reviews then read the whole of it and found 28 more faults. The ones that mattered most: ticks in the list of leftovers jumped back while
  the sizes came in, the setup of an update could end NaRa in the middle of an installation, "Look for … in Get apps" did not search, and nothing could be
  clicked behind a dialog, not even the title bar. All are fixed and were tried again in the running window.
- One fault came from the browser engine: an animation that runs while a dialog is open keeps the style of a page that is out of reach, and after the dialog
  now and then nothing on the page could be clicked. `dialogs.js` makes the page ask for its style again whenever a dialog closes.
- Everything that begins something the setup of an update would break off asks `Host::unless_updating` first, and the setup starts only when nothing is on
  its way.

New here, and in the C# version since 1.3.1:

- Home begins with the hearth: five flames, and in words how hard the PC works, if the living fire is on.
- Tiles light up in the colour of their icon.
- Whoever quits while apps are being uninstalled is asked first, as while installing.
- White letters are used on a chosen colour only as long as they can be read there.

Different on purpose:

- It is a second program beside the C# one: the name "NaRa Rust", its own data in `%LOCALAPPDATA%\NaRa Rust`, its own entry for the start with Windows,
  its own stored desktop shortcuts. Its shortcut for the quick search is Win+Alt+N where Alt+Space is taken.
- Pack files go on opening with the C# version where that is installed. "Open with" offers this one as well.
- It looks for updates by itself only when its setup installed it. There is no release yet.
- Without WebView2 it says so and ends. Windows 11 always has it.

## Trials on throwaway machines

Every push to a branch `trial/…` builds the setup, has Windows Defender look at it, and uses it on fresh machines of GitHub (`tools/try-*.ps1`), by clicking
like a user: Windows Server 2022 (built like Windows 10, without Mica), Windows Server 2025 and Windows 11 on ARM. Installing, updating with a failure in the middle
and without, installing from another language, beside the C# NaRa, uninstalling and burning sample apps one by one and four at once, undoing it from the Recycle
Bin, an uninstaller that gives up, quitting in the middle by every way there is, and the diary.

What only these trials found:

- The setup had another name than the one the updater looks for, so NaRa could never have updated itself.
- Asked to close by another program, NaRa stayed half alive.
- Up to Windows 10 the picture decoder and the thread of the icons waited for each other. After two such pictures no icon came any more.
- Without Mica the window was see-through and could not be read. It is solid there now.
- The diary did not say which apps NaRa itself had installed.
- A window that another program had made tiny came back tiny.
- Install buttons could be pressed where nothing can be installed yet.
- A screen reader, or any program that presses a menu entry for somebody, takes the keyboard away for a moment. NaRa took that for leaving and closed
  the menu before the press arrived.
- After one failed search the page Get apps stayed "away", and nothing could be installed until "Try again" was pressed (found by a review).

Not tried:

- Refusing Windows' question for administrator rights, a drive without a Recycle Bin, and pulling the plug while files are being moved.
- Several monitors with different scaling, and listening to it with a screen reader.
