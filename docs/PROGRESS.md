# What is ported

| Part of the C# version | Here | State |
|---|---|---|
| `Nexus.Core/Search` | `core/src/search` | Done, 2026-12-26 |
| `Nexus.Core/Model` | `core/src/model` | Done, 2026-12-27 |
| `Nexus.Core/Discovery` | `core/src/discovery` | Rules, manifests, merger, differences: done, 2026-12-26. The path probe, source runner and catalog service come with the Windows part |
| `Nexus.Core/Categorization` | `core/src/categories` | Done, 2026-12-26 |
| `Nexus.Core/Storage` | `core/src/storage` | Files, settings, export, import and backups: done, 2026-12-27 |
| `Nexus.Core/Library` | `core/src/library` | Done, 2026-12-27 |
| `Nexus.Core/Localization` | `core/src/language` | Done, 2026-12-27 |
| `Nexus.Core/Diary` | `core/src/diary` | Done, 2026-12-27. Reading what starts with Windows comes with the Windows part |
| `Nexus.Core/Packs` | `core/src/packs` | Done, 2026-12-27 |
| `Nexus.Core/Store` | `core/src/store.rs` | The shelf: done, 2026-12-27. Installing with WinGet: not started |
| Updates, Uninstalling, Fire | | Not started. Only the version number of Updates is there, because the settings hold one |
| `Nexus.Windows`, `Nexus.App`, the installer | | Not started |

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

- An Epic file that is JSON but no object is skipped. The C# version loses all games of that scan.
- A Steam file nested deeper than 64 levels is refused, so that no file can exhaust the stack.
- Names longer than 2,000 bytes are not cleaned. The C# version needs a minute for a program that calls itself 30,000 dashes.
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

- What an import would start is shown as it will be stored. The C# version shows what is in the file, so a space in front of
  `\\server\icon.ico` hides that icon from its user, and so does a path that begins with a %variable%. Signs that look like
  a space count as one here, and each part of a long command is shortened by itself, in its middle, with the number of signs left out.
- It is shown at the app that will have it, even if the file only has an old id of that app and another name for it.
- What was reviewed is what is imported, even if the file changes in between.
- An import with more than a million values is refused.
- A save first swaps in the new file and then makes the one before it the `.bak`. If that is not possible, it stays as `.old`, which is read
  before the `.bak`. A locked `.bak` that was needed at the start is kept as `.bak.unread`.
- A file with the same name twice in one object is read, and the last one counts. The C# version gives up on it when it also needs a repair.
- Half of a character written as an escape ("\ud800") makes the whole file damaged, and 128 nested levels are allowed instead of 64.
- Letters are written as they are and not as escapes. Both versions read both.
- The backup made just now is never the one that is deleted because there are too many. The C# version deletes it at once if the clock was
  ahead for a while and enough backups have later dates.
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

- A user can have more than 200 packs. The C# version saves them, and drops the newest at the next start.
- A name of nothing but signs that nobody can see, such as U+3164, counts as no name.
- A line of an unknown kind, written as a number, is left out. The C# version keeps the number and has no text for it.
- A startup entry that Windows names twice counts once. "Today" and "a week" go by the date, also on the day the clocks change.

## Comparing again

After a change to the C# version (needs the .NET 10 SDK and a finished build of it):

```
dotnet build compare/csharp -c Release
Record.exe search <file> <seed> <libraries> [names.txt]
Record.exe rules <file> <seed> <rounds>
Record.exe merge <file> <seed> <PCs> [scan-cache.json]
Record.exe data <file> <seed> <rounds> [data folder of NaRa]
Record.exe diary <file> <seed> <PCs>
NARA_RECORDED=<search file> NARA_RECORDED_RULES=<rules file> NARA_RECORDED_PCS=<merge file> NARA_RECORDED_DATA=<data or diary file> cargo test --release -p nara-core
```
