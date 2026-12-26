# What is ported

| Part of the C# version | Here | State |
|---|---|---|
| `Nexus.Core/Search` | `core/src/search` | Done, 2026-12-26 |
| `Nexus.Core/Model` | `core/src/model` | Apps, categories, moments: done, 2026-12-26. Settings, user data and hotkeys come with Storage |
| `Nexus.Core/Discovery` | `core/src/discovery` | Rules, manifests, merger, differences: done, 2026-12-26. The path probe, source runner and catalog service come with the Windows part |
| `Nexus.Core/Categorization` | `core/src/categories` | Done, 2026-12-26 |
| Storage, Library, Diary, Packs, Store, Updates, Uninstalling, Fire, Localization | | Not started |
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

Still open, for the Storage part: dates without an offset, and enum values written as numbers or in other upper and lower case, which the C#
version reads in files that were edited by hand.

## Comparing again

After a change to the C# version (needs the .NET 10 SDK and a finished build of it):

```
dotnet build compare/csharp -c Release
Record.exe search <file> <seed> <libraries> [names.txt]
Record.exe rules <file> <seed> <rounds>
Record.exe merge <file> <seed> <PCs> [scan-cache.json]
NARA_RECORDED=<search file> NARA_RECORDED_RULES=<rules file> NARA_RECORDED_PCS=<merge file> cargo test --release -p nara-core
```
