# Behaviour of the C# version: core, discovery, categories, search, library

What `src/Nexus.Core/{Model,Discovery,Categorization,Search,Library}`, the files directly in `src/Nexus.Core` and the output of `src/Nexus.Probe` do, so that a port can be checked against it.

- **Source:** commit `60b12d9`, branch `icons-uninstall`, version 1.3.0. Paths such as `Discovery/AppNames.cs:14` are relative to `src/Nexus.Core/`; `Probe/…` is `src/Nexus.Probe/…`, `tests/…` is `tests/Nexus.Tests/…`.
- **How this was made:** by reading. No test was run and NaRa was not started. Statements about .NET marked **(measured)** were tried in F# Interactive on .NET 10 on Windows 11, outside the C# project; the others come from the documentation or from knowledge of .NET.
- "Unit" means a UTF-16 code unit. "Ordinal" means by unit value. "Ignoring case" means `OrdinalIgnoreCase`, see [2.1](#21-text).
- "Blank" means null, empty or only white space (`string.IsNullOrWhiteSpace`).

Contents: [1 Map](#1-map) · [2 .NET rules](#2-net-rules-that-decide-results) · [3 Root](#3-files-directly-in-nexuscore) · [4 Model](#4-model) · [5 Discovery](#5-discovery) · [6 Categorization](#6-categorization) · [7 Search](#7-search) · [8 Library](#8-library) · [9 Files on disk](#9-files-on-disk) · [10 Probe](#10-probe-the-seam) · [11 Not covered by tests](#11-behaviour-that-no-test-proves) · [Appendix: all patterns](#appendix-all-patterns)

---

## 1 Map

### 1.1 Dependencies

| Module | Needs | Leaf |
|---|---|---|
| Model (Apps, Launch, Categories, Settings, UserData, ShownParts, HotkeyGesture) | nothing | yes |
| OwnName, NexusPaths, Log | nothing (NexusPaths needs OwnName) | yes |
| ByteSize | `L` (translation) | no |
| Digest, SteamKeyValues, PathRules, AppNames, PathProbe | nothing | yes |
| Publishers | AppNames | no |
| GameManifests | SteamKeyValues, Model | no |
| IdentityKeys | PathRules, `ResolvedApp.LooksLikeUri` (Library) | no |
| EntryClassifier and ExeRules | **each other** (`IsInstaller`, `IsUninstallerFile`), AppNames, PathRules, `LooksLikeUri` | no |
| MergeGroup, CatalogMerger | everything above in Discovery, `IPathProbe`, `ICategorizer`, Log | no |
| CatalogDiff | Model | no |
| SourceRunner, CatalogService | CatalogMerger, CatalogDiff, PathProbe, JsonFile, Log | no |
| FoldedText, KeyboardLayout | nothing | yes |
| SearchAliases | Model | no |
| SearchQuery, IndexedDocument, Matcher, SearchEngine | FoldedText, KeyboardLayout | no |
| CategoryRules (data) | category ids | yes |
| RuleBasedCategorizer | CategoryRules, **`Search.FoldedText`** | no |
| ResolvedApp, UsageRank, LibraryQuery | Model, OwnName | no |
| LibraryRules, LibraryReconciler | Model, categories | no |
| DocumentStore | JsonFile, Log | no |
| LibraryService | all of Library, `L` and `Arabic` (names of categories in both languages) | no |

`LooksLikeUri` is used by Discovery but lives in Library. Put it beside `LaunchSpec`, or there is a cycle between the modules.

### 1.2 Proposed order

1. Model with its JSON form, Digest, OwnName, `LooksLikeUri`.
2. PathRules, AppNames, Publishers.
3. IdentityKeys; SteamKeyValues, GameManifests; EntryClassifier together with ExeRules.
4. MergeGroup, CatalogMerger, CatalogDiff. **First strong check:** feed the `scan-cache.json` of the C# probe into the Rust merger and compare the catalog. That needs no Windows code at all.
5. JsonFile, PathProbe, SourceRunner, CatalogService, the probe. Second check: both probes on one PC.
6. FoldedText, then Categorization (it needs only FoldedText from Search), then Search.
7. DocumentStore, LibraryRules, LibraryReconciler, LibraryService, ResolvedApp.

### 1.3 The places where a port goes wrong most easily

1. Which of several possible merges wins, and which old id a group gets ([5.9](#59-catalogmerger)). A wrong id detaches what the user chose.
2. 48 patterns with .NET semantics ([2.2](#22-regular-expressions)).
3. `OrdinalIgnoreCase`, which is neither ASCII-only nor Unicode case folding ([2.1](#21-text)).
4. Sorting names the user sees with the collation of the Windows region ([8.1](#81-resolvedappcs-94)).
5. Reading damaged or old JSON files piece by piece ([8.5](#85-documentstorecs)).
6. Who shares, waits for and cancels a scan ([5.11](#511-catalogservice)).

---

## 2 .NET rules that decide results

### 2.1 Text

| C# | What it does | In Rust |
|---|---|---|
| `string.Length`, indices, `[..n]` | UTF-16 units | Count `encode_utf16()`. Matters for: publisher ≤ 100, presentable name 2-60, query ≤ 200, order by path length, coverage in search scores, highlight ranges, `Digest` |
| `ToLowerInvariant`, `ToUpperInvariant` | One character for one. Unchanged: `İ` `ı` (both ways), `ß` (up). `Σ` always becomes `σ`, also at the end of a word. `ẞ`→`ß`, `K` (Kelvin)→`k` **(measured)**. Characters beyond U+FFFF are mapped too | `str::to_lowercase` maps a final `Σ` to `ς` and `İ` to two characters. Map character by character and keep the original when the result is not exactly one |
| `StringComparison.OrdinalIgnoreCase` | Compares what `ToUpperInvariant` yields, so `_` `[` `\` `^` come **after** letters (`"ab"` < `"a_"`), and an emoji comes after U+FB01, although it is before it in `CompareOrdinal` **(measured)** | Compare upper-cased `char`s, not units and not lower case |
| — exception | `ſ` (U+017F) is **not** equal to `S`, although `ToUpperInvariant` maps it to `S`. The only such character below U+10000 **(measured)** | Special case |
| — Greek with iota | `ᾀ`→`ᾈ` and 26 more (U+1F80-1F87, 1F90-1F97, 1FA0-1FA7, 1FB3, 1FC3, 1FF3) have a one-character capital in .NET; `char::to_uppercase` yields two or three characters for them **(measured against the full mapping)** | Irrelevant in practice; a table of 27 if exactness is wanted |
| — Unicode version | .NET 10.0.x does not know the case pairs and letters that Unicode 16/17 added (for example U+1C89/1C8A, U+A7CB-A7DC, U+088F) **(measured)** | A newer crate knows more letters. Accept |
| `CompareOrdinal`, `StringComparer.Ordinal` | By unit. Null sorts before everything | `a.encode_utf16().cmp(b.encode_utf16())`; comparing `str` bytes differs for characters beyond U+FFFF against U+E000-FFFF |
| `char.IsLetterOrDigit` | Categories Lu Ll Lt Lm Lo Nd of one **unit**; halves of surrogate pairs are neither | `char::is_alphanumeric` also accepts Nl (`Ⅷ`), No (`²`) and marks |
| `char.IsLetter`, `IsUpper`, `IsLower` | By category only (`ª` is no lower-case letter) **(measured)** | `char::is_lowercase` uses `Other_Lowercase` as well |
| `char.IsWhiteSpace`, `Trim()`, `\s` | U+0009-000D, 0020, 0085, 00A0, 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000; not U+200B, not U+FEFF **(measured)** | Same set as `char::is_whitespace` |
| `Normalize(FormKC)` | Throws `ArgumentException` for text with half a surrogate pair or U+FFFE **(measured)**. Nothing in Discovery catches it, except in a source thread, where it makes that source fail | Rust text has no half pairs. Decide at the border to Windows: replace them with U+FFFD, as the JSON writer of .NET does |
| `CurrentCultureIgnoreCase` | ICU collation of the Windows **region** (not of the language of NaRa) | See [8.1](#81-resolvedappcs-94) |
| `int.TryParse(text)` | Accepts blanks around, a sign, leading zeros and trailing `\0`; refuses `4,0`, `4.0` and Arabic digits **(measured)**. Used for `StateFlags` and `F1`-`F24` | `str::parse` refuses blanks |
| `$"{x:0.0}"` on a double | Rounds half away from zero: 1.25→`1.3`, 2.5→`3` **(measured)** | `{:.1}` rounds half to even on the exact binary value: 1.25→`1.2` |

### 2.2 Regular expressions

All options seen: `IgnoreCase | CultureInvariant` (most), `CultureInvariant` only, none (`\s+`), and `IgnorePatternWhitespace` for two.

- **`$` also matches before a final `\n`** **(measured)**. Names are free of line breaks before they are matched (`StripDecorations`), so this can only matter for arguments, publishers and version info. Write `(?=\n?\z)` or accept.
- **`\w`** is L, Mn, Nd, Pc in .NET: spacing marks (Mc), `Ⅷ`, ZWJ and ZWNJ are not `\w`, but `\b` treats ZWJ and ZWNJ as part of a word **(measured)**. In Rust `\w` is Alphabetic + M + Nd + Pc + Join_Control.
- **Characters beyond U+FFFF are two characters** for `.` and `[^x]` **(measured)**; matters only for counted repeats, and there are none on such classes here.
- **Case**: in .NET `k` matches the Kelvin sign, `å` the Ångström sign, `ω` the Ohm sign, `ß` matches `ẞ`; but `s` does not match `ſ`, `σ` does not match `ς`, `µ` does not match `μ`, `i` matches neither `İ` nor `ı` **(measured)**. Rust folds `ſ`, `ς` and `µ` as well.
- **Look-around** is used by AppNames (`(?<=\S)` in three suffixes), EntryClassifier (`UninstallName`, `RemoveFile`, `QuotedOrPlainPath`) and ExeRules (`DoubtfulFile`). The `regex` crate has none; use `fancy-regex` or code. `(?<!down|up)loader` has alternatives of different length; `(?<!down)(?<!up)loader` means the same.
- **`(?x)` differs:** .NET keeps blanks inside `[ ]`; Rust's verbose mode ignores them there too, according to its documentation. The appendix gives the two verbose patterns with the layout already removed, so they need no `x`.
- Alternatives are tried left to right in both (`a|ab` finds `a`), and both find the leftmost match.

### 2.3 Collections and sorting

- `List<T>.Sort` is **not stable** **(measured with 20 items)**; LINQ `OrderBy`, `ThenBy`, `MinBy` are stable (first of equals). Every comparer given to `List.Sort` here is a total order except when all compared fields are equal; use a stable sort in Rust.
- `Dictionary` without removals enumerates in insertion order. Code that relies on it is marked below. Use `IndexMap` or a `Vec`, never `HashMap`.
- Comparing nullable values: `a > b` is **false** when either is null.
- Records compare lists **by reference**, strings by value, `DateTimeOffset` by instant (04:00+04:00 equals 00:00+00:00) **(measured)**.

### 2.4 `System.IO.Path`

- `GetFileNameWithoutExtension` cuts at the last `.`: `b.c.exe`→`b.c`, `.minecraft`→`` (empty). It works on URIs too: `steam://x/12`→`12` **(measured)**. `PathRules.FileStem` is different: a dot at position 0 does not count.
- `HasExtension("10.0")` is true, `("a.")` false, `(".minecraft")` true **(measured)**.
- `GetPathRoot(@"\\server\share\x")` is `\\server\share`; of `manual:man_1` it is empty **(measured)**.

---

## 3 Files directly in Nexus.Core

**Abstractions.cs** (114 lines of code): interfaces only. `ScanOptions` (7-16): `Enabled`=All, `ExtraFolders`=[], `ManualApps`=[], `ShortcutArchive`=null, `Force`=false. `IAppSource` (19-27): `Kind`; `GetFingerprint` (null means: always scan); `Scan`. Both are called on the source's own STA thread. `SearchDocument`, `TextRange(Start, Length)` in units of the original name, `SearchHit` (61-71).

**ByteSize.cs** (10), size for people. `bytes ≥ 2^30` → `"{0} GB"` with `0.0`; `≥ 2^20` → `"{0} MB"` with `0`; else `"{0} KB"` with `max(1, bytes >> 10)`, so 0 bytes and negative sizes read `1 KB`. The text goes through `L.T`. Quirk: the GB and MB numbers are formatted with the **region** of Windows (`1,3` in German, `1٫3` in ar-SA **(measured)**) although everything else in `L` uses the invariant culture. 1023.9 MB reads `1024 MB`.

**Log.cs** (42), `logs\nexus.log`. Line: local time `yyyy-MM-dd HH:mm:ss.fff` in the invariant calendar, level `INF`/`WRN`/`ERR`, `[thread id]`, message, and ` | ` + exception when there is one (30-31). Before each line: if the file is **larger than** 524,288 bytes it is moved to `nexus.old.log`, overwriting it; if that fails with an I/O or access error the line is dropped (42-50). UTF-8; .NET writes a byte order mark when it creates the file. Before `Init`, and after a failed `Init`, lines go nowhere. Never throws. Test: `Core/LogTests.cs` `An_error_that_repeats_for_weeks_does_not_fill_the_disk`.

**NexusPaths.cs** (51), where files live.
1. `root ?? NEXUS_DATA`. Not blank: `Root` is that text as it is, archive is `Root\Desktop shortcuts` (8-13).
2. Otherwise `Root = OwnFolder(LocalAppData, 2, marks)` with marks `library.json`, `catalog.json`, `scan-cache.json`, `logs\nexus.log`, and the archive is `OwnFolder(Documents, 1, "Desktop shortcuts", "Removed apps")\Desktop shortcuts` (16-22).
3. `OwnFolder`: `NEXUS` when `NaRa` has fewer than the needed marks and `NEXUS` has enough of them, else `NaRa` (52-64). A mark is any file or folder of that name.
4. Files: `catalog.json`, `scan-cache.json`, `library.json`, `settings.json`, `packs.json`, `diary.json`; folders `icons`, `logs`, `backups`, `updates`. `EnsureCreated` makes the root, `icons`, `logs`, `backups`, not `updates` and not the archive.
- **Trap:** a blank `NEXUS_DATA` (`" "` or empty) is *not* a redirection: the program, and also the probe, then uses the real data folder of the user. A comparison script must always set a fresh, non-blank folder.
- Tests: `Core/OwnNameTests.cs` `A_new_user_gets_a_folder_with_the_new_name`, `Whoever_used_NEXUS_keeps_that_folder`, `The_new_folder_wins_once_it_is_in_use`, `Another_program_called_Nexus_is_left_alone`.

**OwnName.cs** (16): `Now`="NaRa", `Before`="NEXUS", `Publisher`="NaMoha". `Is(name)` equals one of them ignoring case. `IsProgram(file)`: extension `.exe` ignoring case and `Is(stem)`. `IsOwnProgram(file)`: `IsProgram`, and the company in the version info is missing/empty **or** equals the publisher (trimmed, ignoring case); I/O, access and argument errors count as ours. Tests: `Both_names_are_its_own`, `A_foreign_Nexus_exe_is_not_its_own`.

---

## 4 Model

### 4.1 Apps.cs (99)

`AppSources` flags: `None`=0, `AppsFolder`=1, `StartMenu`=2, `Desktop`=4, `Registry`=8, `AppPaths`=16, `ProgramFolders`=32, `Games`=64, `Manual`=128, `All`=255.
`EntryKind` in this order: `App`, `Game`, `SystemTool`, `WebLink`, `Document`, `Uninstaller`, `Helper`. A **helper** is every kind ≥ `WebLink`.
`Catalog`: `schema` 1, `lastScan`, `entries`. `CatalogChange`: catalog, added, removed, updated, reports, duration. `SourceReport`: source, found, ms, from cache, error.

JSON property order as declared (order need not be kept, the set must be):
- `AppCandidate`: source, name, launch, kind, kindReason, originPath, targetPath, arguments, workingDirectory, aumid, packageFamilyName, publisher, version, description, installLocation, iconPath, iconIndex, installedAt, uninstallKey, enrichOnly. Required when reading: source, name. `IsUnread` is never written.
- `AppEntry`: id, name, launch, kind, kindReason, targetPath, arguments, workingDirectory, aumid, packageFamilyName, publisher, version, description, installLocation, iconPath, iconIndex, autoCategory, keys, originPaths, sources, firstSeen, installedAt. Required: id, name, launch.
- `LaunchSpec`: kind (`ShellItem`, `AppsFolder`, `Uri`), target, arguments, workingDirectory.

### 4.2 The JSON dialect (`Storage/NexusJson.cs:31-35`)

Writing **(measured with the same options, but the reflection-based serializer instead of the generated one)**:
- Two blanks per level, `\r\n` line ends, `"name": value`, empty list `[]`. File ends without a line break.
- camelCase names. **Null is left out**; `false`, `0`, `""` and `[]` are written.
- Enums as names. Flags joined with `", "` in ascending order; 255 is `"All"`, 0 is `"None"`, a value with unknown bits is a number (`256`).
- Every character outside ASCII and also ``" ' < > & + ` `` and U+007F becomes `\uXXXX` with upper-case hex, a character beyond U+FFFF as two of them; `\\`, `\t`, `\n`, `\r`, `\b`, `\f` are short; `/` and `~` stay. Half a surrogate pair is written as `\uFFFD`.
- `DateTimeOffset`: `2026-01-02T03:04:05.123+04:00`: up to 7 digits after the point, trailing zeros cut, none at all when zero, always `±hh:mm` and never `Z`. No date is `0001-01-01T00:00:00+00:00`.

Reading **(measured in the same way)**:
- Property names are case-sensitive, unknown ones are ignored, the last of two equal ones wins. No comments, no trailing comma. A byte order mark is an error for `JsonFile`; `DocumentStore` skips it.
- Enums: names in any case, blanks around them allowed, flags in any order, numbers accepted too (also undefined ones and `"3"`). An unknown name or `""` is an error.
- Dates: also without offset (**taken as local time**), without seconds, without a time, with `+04`; more than 7 fractional digits are cut off, not rounded. Refused: a blank instead of `T`, lower-case `t`/`z`, hour 24.
- Integers: `1.0`, `1e2`, `"1"` and overflow are errors.
- **A property that is missing** ends up as `false`, `0` or null and *not* as the default written in the record, because the generated reader sets every `init` property (`Library/DocumentStore.cs:259-262`). `DocumentStore` repairs that for the top level only. Not measured here; it follows from that comment and its test `Core/SettingsServiceTests.cs` `Settings_added_since_the_file_was_written_get_their_default`. So a `catalog.json` without `schema` has schema 0 and is refused.
- A missing `required` property is an error for the whole object.

**Traps for the port:** `settings.json` has `"sources": "All"` by default, so a reader that knows only the eight single names refuses every settings file. The same holds for numbers and other upper/lower case in hand-edited files, and for dates without offset.

### 4.3 Categories.cs (30)

Ids and order of display, with English name and glyph: `games` Games E7FC · `creative` Creative E790 · `development` Development E943 · `media` Media E8D6 · `communication` Communication E8BD · `internet` Internet E774 · `productivity` Productivity E8A5 · `hardware` Hardware E950 · `utilities` Utilities E90F · `system` **Windows** E770 · `other` Other E71D. `CategoryInfo`: id, name, glyph, builtIn (default true).

### 4.4 HotkeyGesture.cs (53)

Text such as `Alt+Space` ⇄ modifiers (Alt 1, Control 2, Shift 4, Win 8) and a virtual key.
- `TryParse`: blank → false. Split at `+`, trim, drop empty parts. Each part lower-cased: `alt`; `ctrl`, `control`; `shift`; `win`, `windows`. Any other part is the key; a second key → false. Key: a name of the table (ignoring case), one ASCII letter or digit (upper case is the code), or `F` + 1..24 (0x70-0x87).
- Table: Space 20, Tab 09, Enter 0D, Backspace 08, Insert 2D, Delete 2E, Home 24, End 23, PageUp 21, PageDown 22, Left 25, Up 26, Right 27, Down 28, `` ` `` C0, `-` BD, `=` BB, `[` DB, `]` DD, `\` DC, `;` BA, `'` DE, `,` BC, `.` BE, `/` BF (hex).
- Valid: a key, and either Ctrl, Alt or Win, or the key is F1-F24. Shift alone does not count. `TryParse` returns validity but fills the out value even when invalid.
- `ToString`: Win, Ctrl, Alt, Shift, key, joined with `+`.
- Quirks: `+` itself cannot be a key. `F01` and `F 1` are accepted as F1, because of `int.TryParse`.
- Tests: `HotkeyGestureTests.cs` `Round_trips`, `Rejects_unusable`.

### 4.5 Settings.cs (55), UserData.cs (52), Launch.cs (14), ShownParts.cs (9)

Defaults of `NexusSettings` (18-82): schema 1; Language System; Theme Dark; Accent `#5B8CFF`; SidebarColor, HeadingColor null; Backdrop Mica; Animations on; IconScale Medium; Layout Grid; Sort Name; HiddenParts []; FlameFollowsPc on; FlameOnDesktop off; GridClick Double; HotkeyEnabled on; Hotkey `Alt+Space`; HotkeyAction QuickSearch; StartWithWindows off; StartMinimized on; CloseToTray on; MinimizeToTray on; HideAfterLaunch off; DesktopMode Supplement; WatchForChanges on; RescanMinutes 60 (0 = off); Sources All; ExtraFolders []; ShowHelpers off; ShowSystemTools on; NotifyNewApps on; UpdateCheck on; FlameSpot, Placement, LastUpdateCheck, AnnouncedUpdate null; FirstRunDone false. `Shows(part)`: not in HiddenParts ignoring case. `WithoutNotes`: Placement, FlameSpot, LastUpdateCheck, AnnouncedUpdate set to null.

Enum members in order: UiLanguage System, English, Arabic · ThemeMode Dark, Light, System · BackdropMode Mica, Acrylic, Solid · IconScale Small, Medium, Large · LibraryLayout Grid, List · ClickMode Single, Double · SortMode Custom, Name, MostUsed, RecentlyUsed, RecentlyInstalled · HotkeyAction QuickSearch, Dashboard · DesktopMode Supplement, Replace. (`default` of an enum is the first member, which is what a missing nested value becomes.)

`AppUserData`: favorite, hidden, removed, name, categoryId, iconPath, nameColor, target, arguments, workingDirectory, alwaysAdmin, launchCount, lastLaunched, recentLaunches, keys, lastKnownName. `AppCollection`: id, name, glyph (E8B7), color (`#7C8CFF`), appIds. `ManualApp`: id, name, target, arguments, workingDirectory, addedAt. `ArchivedShortcut`: originalPath, archivedPath, movedAt. `LibraryData`: schema 1, apps (map id → user data), favoriteOrder, customOrder, collections, customCategories, manualApps, archivedShortcuts.

ShownParts codes: `section:collections`, `section:categories`, `home:favorites`, `home:recent`, `home:frequent`, `home:collections`, `home:apps`, `row:` + lower-case name, `collection:` + id, `category:` + id.

---

## 5 Discovery

### 5.1 AppNames.cs (100): cleaning and comparing names

`StripDecorations(raw)` (14-21), in this order:
1. every run of `\s` → one blank, trim; 2. remove `ShortcutSuffix`; 3. remove `ShortcutPrefix`; 4. remove `ExecutableSuffix`; trim. An empty result yields `raw.Trim()`.

`Clean(raw, allVersions=false)` (28-41): `StripDecorations`, then at most **4 passes**: remove `LanguageSuffix`, then `ArchitectureSuffix`, then `AnyVersionSuffix` (allVersions) or `LongVersionSuffix`, then cut any of blank `-` `_` `,` `·` `–` from the end. Stop **without taking** the result when it is unchanged or shorter than 2 units.

`Key(name)` (43-52) → `(Base, Version, Architecture)`:
1. `plain = StripDecorations(name)`, `bare = Clean(plain, true)`.
2. `tail` = what `plain` has after `bare` if it starts with it (ordinal), else empty.
3. Architecture = first `ArchitectureTag` in the tail, lower-cased: contains `arm` → `arm64`; contains `64` → `x64`; else `x86` (so `x86_64` is `x64`, `win32` is `x86`).
4. Version = first `VersionNumber` in the tail after all architecture tags were replaced by a blank.
5. `Base = Fold(bare)`.

`Fold(name)` (55-66): NFKC, then per unit: letters and digits lower-cased, `+` and `#` kept, nonspacing marks (Mn) kept, everything else dropped. If the name contains `™` or `℠`, the result is instead that of the name without them (NFKC would add `tm`). Accents stay: `é`≠`e`, unlike in search.

`VersionsConflict(a, b)` (69-77): null on either side → no. Compare the dot-separated parts up to the shorter length, each without leading zeros, as text.

`IsAcronym(short, long)` (80-91): short has ≥ 2 units and no blank. Initials of long = each letter or digit whose predecessor is neither, or each capital after a lower-case letter. At least two, equal to short ignoring case. Not symmetric: callers ask both ways.

Tests: `Discovery/RuleTests.cs` class `AppNamesTests`: `Strips_what_the_shell_added`, `Registry_names_lose_versions`, `Vendor_names_keep_the_short_version`, `Key_separates_version_and_architecture`, `Knows_when_versions_differ`, `Recognises_initials`.

### 5.2 PathRules.cs (114): paths as text, never the disk

`Normalize` (27-44):
1. trim white space, then trim `"` (not white space again); `/`→`\`; lower-case.
2. Collapse doubled `\`, but keep a leading `\\`: then the search starts at index 2, so `\\\x` keeps three.
3. Only if the text contains `\.` and has a segment `.` or `..`: drop `.`; `..` removes the segment before it when more than one is kept, otherwise it is dropped. A path that *begins* with `.\` and has no other dot segment is therefore left alone.
4. Longer than 3 units: cut all trailing `\` (`c:\` stays).

`IsUnder(path, folder)`: strictly inside, both normalised. `SamePath`: normalised equality. `IsWindowsPath`: normalised, longer than 11 units, and `:\windows\` at index 1 (any drive; the folder itself is not in it).
`FileName`: after the last `\` or `/`. `FileStem`, `Extension` (lower-cased, with dot): a dot at index 0 or none means no extension. `Folder`: before the last separator, null when that is at index ≤ 0.

`ContainerLength(segments)` (128-147) = number of leading segments that unrelated programs share. First rule that applies:

| Condition (lower-cased segments `p`) | Result |
|---|---|
| `steamapps\common` anywhere from index 1 | index of `steamapps` + 2 |
| fewer than 2 segments | 1 |
| `p[0]` empty (network share) | 4 |
| `p[1]` = `windows` | 1 |
| `p[1]` in DriveContainers | 3 if `p[2]` = `windowsapps`, else 2 |
| `p[1]` ≠ `users`, or fewer than 4 segments | 1 |
| `p[3]` = `appdata` and more than 5 segments | not `local` → 5; `local\programs`, `local\temp` → 6; `local\microsoft\windowsapps` → 7; else 5 |
| `p[3]` = `scoop`, `p[4]` = `apps` | 5 |
| `p[3]` in UserContainers or begins with `onedrive` | 4 |
| else | 3 |

- DriveContainers: `program files`, `program files (x86)`, `programdata`, `xboxgames`, `games`, `apps`, `tools`, `portable`, `portableapps`, `epic games`, `gog games`.
- UserContainers: `desktop`, `documents`, `downloads`, `onedrive`, `apps`, `tools`, `games`.
- StructuralFolders: `app`, `apps`, `application`, `applications`, `bin`, `bin32`, `bin64`, `binaries`, `build`, `cef`, `client`, `common`, `core`, `current`, `data`, `dist`, `lib`, `main`, `portal`, `production`, `program`, `release`, `resources`, `root`, `runtime`, `system_tray`, `webdeploy`, `win32`, `win64`, `x64`, `x86`, `32bit`, `64bit`, `amd64`, `arm64`, `_retail_`, `production_`.

`InstallRoot(file)` / `InstallRootOfFolder(folder)`: the first container+1 segments if the container is shorter than the number of folders, else null. `ProductFolder(file)` (109-118): the same, and one segment deeper when there is one that is neither structural nor version-like. `IsVersioned(path)`: any segment matches `VersionSegment` (case-sensitive, on lower-cased text). `IsStructuralFolder(name)`: in the list or version-like, after lower-casing.

Tests: class `PathRulesTests`: `Finds_the_install_folder`, `Finds_the_product_folder`, `Normalises_paths`, `Knows_what_is_inside_what`, `Spots_paths_that_change_with_updates`.

### 5.3 Digest.cs (25): fingerprints and ids

- `Add(long)`: 8 bytes little endian. `Add(string?)`: length in units (−1 for null) as `Add(long)`, then the UTF-16LE bytes. `Add(DateTime)`: its ticks (100 ns since year 1). `Finish`: SHA-256, first 12 bytes, lower-case hex (24 characters), and starts over.
- `ShortId(text)`: SHA-256 of the UTF-8 bytes, first 6 bytes, lower-case hex (12 characters). **App ids are made of it**, so it must be identical for imported libraries to fit.
- Check values, computed from these formulas: `ShortId("steam:381210")` = `9e4a10fbeb3d`; `ShortId("exe:c:\app\app.exe|")` = `6453db55e7c8`; `Add("ab").Add(5).Add(null)` = `c67f2854cc2522261d2f74ed`; `Add("ab").Add("c")` = `eea8c92c3f613a0a7284e4fa`; `Add("a").Add("bc")` = `e105ad3d258917421efefc19`.
- No test of its own.

### 5.4 IdentityKeys.cs (95): "this is the same app"

`For(candidate)` (13-34), in this order:
1. Source Manual and origin begins with `manual:` (ordinal) → the origin as it is.
2. Aumid not blank → `aumid:` + trimmed, lower-cased.
3. For each URI among TargetPath and, for launch kinds Uri and AppsFolder, the launch target: `UriKey`, once each.
4. If `FilePath` (TargetPath that is no URI and does not begin with `::`) exists: (a) arguments match `SteamGame` and the file is `steam.exe` → `steam:` + number; (b) unless the file is a browser host **with no meaningful arguments** → `ExeKeys`.
5. Origin with extension `.lnk`, `.url` or `.appref-ms` → `lnk:` + normalised path.
6. No key so far, and there is a launch → `aumid:` + launch target, lower-cased but not trimmed.

`ExeKeys(path, args)` (40-48): `exe:{normalised path}|{MeaningfulArguments(args, file name)}`. For `update.exe` with `ProcessStart` in the arguments also `exe:{folder}\{that name, lower}|`.
`UriKey` (50-56): `SteamUri` → `steam:` + number. Otherwise `uri:` + text, trimmed, without trailing `/`, lower-cased; an Epic URI (`com.epicgames.launcher:`, ignoring case) is cut at the first `?` before that. In code it can never be null.
`Strength` (59-67): `manual:` 100, `steam:` 90, `aumid:` 80 (`aumid:microsoft.autogenerated.` 20), `uri:` 70, `exe:` 60 (30 when the path before the first `|` is versioned), everything else 40.
`MeaningfulArguments` (70-89): blank → empty. Tokens by `Token`; quotes removed, lower-cased; dropped if `NoiseArgument` matches; `--processstart` followed by the target file itself (its quotes trimmed, ignoring case) drops both. Joined with one blank.
`IsHostedApp` (92-93): arguments match `HostedApp`, or the file is a browser host (`…_proxy.exe`, `…_pwa_launcher.exe`). `WebAppId` (99-100): 32 letters a-p, lower-cased.

Tests: class `IdentityKeysTests` (`Shortcut_yields_file_and_link_keys`, `Steam_game_has_the_same_key_however_it_is_started`, `Keeps_only_arguments_that_matter`, `Every_kind_of_finding_has_a_key`); `CatalogMergerTests` `Squirrel_apps_are_one_entry_whatever_starts_them`, `Update_exe_starting_two_programs_gives_two_apps`, `Arguments_that_only_say_where_the_app_was_started_from_are_ignored`, `Epic_shortcut_matches_its_manifest_despite_other_options`.

### 5.5 EntryClassifier.cs (182): app, game, or something around it

`Classify` (55-87). `name` = `StripDecorations`; `target` = trimmed or null when blank; `path` normalised; `file`, `extension` from it. First rule that applies:

| # | Condition | Kind, reason |
|---|---|---|
| 1 | target looks like a URI | see below |
| 2 | target is a folder | Document, `Folder` |
| 3 | extension `.url` | WebLink, `Web link` |
| 4 | document extension | Document, `Document` |
| 5 | is an uninstaller | Uninstaller, `Uninstaller` |
| 6 | path matches `InstallerStore` | Helper, `Setup or repair` |
| 7 | in the Windows folder, file is a host, and hosted rule gives an answer | that |
| 8 | arguments match `WebArgument` and file is a browser | WebLink, `Web link` |
| 9 | helper reason | Helper, that reason |
| 10 | no path and no aumid: `DocumentName` → Document `Document`; `WebName` → WebLink `Web link` | |
| 11 | Windows tool | SystemTool, `Windows tool` |
| 12 | is a game | Game, null |
| 13 | else | App, null |

**URI** (93-101), prefixes ignoring case: `http://` `https://` `mailto:` `ftp://` → WebLink; `file:` → Document; `ms-settings:` `shell:` → SystemTool; a game protocol → Game; else App.

**Uninstaller** (103-111): file matches `UninstallerFile` and is not `uninstalltool.exe`, or arguments match `UninstallArgument` → yes. `msiexec.exe` with `MsiRemoval` → yes. Name matches `UninstallName` → yes, except the whole name `uninstall tool` or `total uninstall` (this ends the question). Name matches `RemoveName` → only if there is no file and no aumid, or the file is an installer or matches `RemoveFile`.

**Hosted** (114-127), only with non-blank arguments: `msiexec.exe` → Helper `Setup or repair`; `WebArgument` → WebLink; `notepad.exe`, `hh.exe`, `write.exe`, `wordpad.exe` → Document `Document`; helper reason → Helper; `explorer.exe` → App if the arguments contain `shell:appsfolder` (ignoring case) else Document `Folder`; any path in the arguments (`QuotedOrPlainPath`, quotes trimmed) outside the Windows folder → App; else no answer.

**Helper reason** (129-141), in this order: `CrashReporter` name or `CrashFile` file → `Crash reporter`; `UpdateCheck` → `Update check`; `Diagnostics` → `Diagnostics`; `ResetOrRepair` → `Reset or repair`; `DriverHelper` → `Driver helper`; `ExtraInstall` → `Extra components`; `AboutBox` → `About box`; `SetupWord` name **and** installer file → `Installer`.

**Windows tool** (143-151): extension `.msc` or `.cpl`; aumid begins with a system package; path begins with `::{` → yes unless the aumid is `Microsoft.Windows.Explorer`; in the Windows folder → yes unless it is an everyday program outside `\syswow64\`.

**Game** (153-163): `GameArgument`; or path contains `\steamapps\common\`, `\xboxgames\`, `\gog galaxy\games\`, or `\epic games\` without `\epic games\launcher\` and `\epic games\ue_`.

Lists (all compared in lower case):
- Documents: `.chm .hlp .pdf .txt .htm .html .mht .rtf .md .doc .docx .xls .xlsx .ppt .pptx .odt .csv .log .ini .cfg .xml .json .nfo .wri .epub .ps .xps .png .jpg .jpeg .gif .bmp .mp4 .mp3 .wav .zip .rar .7z .iso`
- Everyday: `notepad calc mspaint snippingtool explorer taskmgr cmd powershell wt` (each `.exe`)
- Hosts: `cmd powershell pwsh wscript cscript mshta rundll32 conhost explorer notepad hh write wordpad msiexec`
- System packages: `microsoftwindows.client.`, `microsoft.sechealthui`, `microsoft.windows.controlpanel`, `microsoft.windows.administrativetools`, `microsoft.windows.shell.rundialog`
- Game protocols: `steam://rungameid/ steam://run/ steam://launch/ battlenet:// com.epicgames.launcher://apps/ uplay://launch/ origin2://game/ origin://launchgame/ link2ea://launchgame/ goggalaxy://opengameview/ amazon-games://play/`
- Browsers: `chrome msedge firefox brave opera vivaldi iexplore`

Tests: class `EntryClassifierTests`, all ten; `Classifies` alone has 46 cases. Port them as they are.

### 5.6 ExeRules.cs (120): the main program of a folder

Thresholds: Program Files **6**, AppData **8** (and the name must match), folders the user added **0**.
- `IsNeverAnApp(file)`: uninstaller file, `InstallerFile`, `AuxiliaryFile` or `Interpreter`.
- `Score(exe, folders)` (47-59): null if not a windowed program, never an app, "doubtful" (`DoubtfulFile` matches and no folder has the same `Fold` as the file stem), or `AuxiliaryText` matches the description or the product. Else icon +2, no icon −3; product name +1; description +1; company +0.5 (each if not blank); plus `NameScore`.
- `NameScore` (68-78): max over folders of 5·sim(stem, folder), plus max over folders of (2·sim(product, folder) + 1.5·sim(description, folder)). The two maxima may come from different folders.
- `Similarity(a, b)` (81-93), on `Key().Base`: blank or empty → 0; equal → 1; acronym either way (on the raw texts) → 0.8; shorter ≥ 3 units and prefix of the longer → max(0.3, 0.8·short/long); shorter ≥ 4 and contained → 0.6·short/long; else 0.
- `PickBest(programs, read, threshold, needNameMatch)` (99-114): drop never-apps; limit = 8.0 + 5·max sim(stem, folder) (0 without folders); order by limit desc, size desc, normalised path ordinal. Walk: **stop** when limit < threshold, limit ≤ best score so far, or (needNameMatch and limit ≤ 8.0). Skip when unreadable, score null, score < threshold or score ≤ best; skip when needNameMatch and `NameScore` < 4. So on equal scores the earlier wins.
- `DisplayName(exe, folder)` (117-132), first that applies: description whose fold equals that of the stem; product likewise; description if the stem's fold has ≥ 4 units and is inside the description's but not inside the product's (product must exist); the folder if not structural and (stem is its acronym, or equal `Key().Base`); product; description; folder if the stem is a placeholder; stem. Description and product count only when `Presentable`: `Clean(allVersions)`, 2 to 60 units, not `PlaceholderText`.

Tests: class `ExeRulesTests`, all eight; `Picking_agrees_with_scoring_every_file` proves that stopping early changes nothing, `Opens_no_more_files_than_needed` how few files are read.

### 5.7 Publishers.cs (25), GameManifests.cs (48), SteamKeyValues.cs (76)

**Publishers.** `Clean`: blank → null; trim, trim `"`, trim; empty, over 100 units or `Unusable` → null. `Same(a, b)`: first word of each (split at blank `,` `.` `(` `/`, empties dropped, `the` and `www` skipped ignoring case), folded; equal and longer than 1 unit. Tests: `PublishersTests` `Cleans`, `Compares_by_company`.

**SteamKeyValues.** Tokens: `{`, `}`; `//` to the end of the line is skipped, but only where a token could begin; a quoted text, in which `\` makes the next unit literal (`\\`→`\`, `\n`→`n`) and which may end with the file; else a run up to white space, brace or quote (which may contain `//`). White space and U+FEFF between tokens are skipped. A text after a key is its value: **the first value of a key stays, the last child block of a key wins**. A block without a key is parsed and dropped. A surplus `}` is ignored. Keys ignore case; children keep file order. Never fails: damaged text yields what came before.

**GameManifests.Steam(acf)** (17-25): needs block `AppState` with non-empty `appid`, `name`, `installdir`; `StateFlags` parses and has bit 4; id is not `228980`; name does not match `NotAGame`. Result: launch `steam://rungameid/{id}`; kind App for ids 431960, 365670, 1905180, 993090, 629520, 388080, 227260, 250820, else Game.

**GameManifests.Epic(json)** (27-51), in this order, null when it fails: non-empty strings `AppName`, `DisplayName`, `InstallLocation`; `bIsIncompleteInstall` is not `true`; `MainGameAppName` missing or equal to AppName (ordinal); `LaunchExecutable` non-empty and name not `NotAGame`; `AppCategories` (lower-cased) contains neither `addons` nor `plugins`. Id = `{CatalogNamespace}%3A{CatalogItemId}%3A{AppName}` if both exist, else AppName. Kind Game if the categories contain `games` or are empty, else App. Launch `com.epicgames.launcher://apps/{id}?action=launch&silent=true`. `/`→`\` in folder and executable.
- Malformed JSON → null. **Quirk:** valid JSON whose root is not an object throws `InvalidOperationException` **(measured)**, which is not caught here nor in the caller (`src/Nexus.Windows/Discovery/GameLibrarySource.cs:134`), so one such file makes the whole Games source fail for that scan. Better behaviour would be null; see [12](#12-questions-for-the-owner).

**GameManifests.SteamLibraries(vdf)** (54-60): under `libraryfolders`: every child's non-empty `path` in file order, then the old layout: values of `"1"`, `"2"`, … until one is missing (these may be empty).

Tests: class `GameManifestTests`: `Reads_an_installed_steam_game`, `Skips_what_cannot_be_played`, `Updating_game_is_still_installed`, `Software_on_steam_is_an_app_not_a_game`, `Damaged_manifest_is_skipped`, `Reads_library_folders_of_both_layouts`, `Reads_an_installed_epic_game`, `Skips_epic_add_ons_and_unfinished_installs`.

### 5.8 MergeGroup.cs (117): one candidate, one group

`MergeItem` (8-36), computed once: keys; `Name` = `Key(candidate.Name)`; `Arguments` = meaningful arguments with the file name of the **raw** TargetPath; `IsHosted`; `File` = normalised `FilePath`; `Root`, `Product` = install root and product folder, but null for files in a Windows folder; `Location` = normalised install location, only for sources Games and ProgramFolders.
- `FromExtraFolder`: ProgramFolders, has a file, under one of the extra folders.
- `IsWeak`: (Registry or AppPaths or ProgramFolders) and not FromExtraFolder.
- `IsVendorListed`: StartMenu or AppsFolder.
- `IsLooseDesktopProgram`: Desktop, file ends with `.exe` and the origin is that very file.

| Source | LaunchRank | NameRank |
|---|---|---|
| Manual | 0 | 0, but 8 when the trimmed name equals the file name without extension of the launch target (ignoring case) |
| AppsFolder with package | 1 | 3 |
| Games | 2 | 1 |
| StartMenu | 3 | 2 |
| Desktop | 4 | 4 |
| AppsFolder without package | 5 | 3 |
| Registry | 6 | 5 |
| AppPaths | 7 | 7 |
| ProgramFolders | 8 | 6 from an extra folder, else 7 |

`Compare` (84-93): LaunchRank; length of the origin in units (null = 0); then ordinal, null first: origin, launch target, File, raw arguments, name.

`MergeGroup`: `Items` sorted by `Compare`; `NameItem` = first item with the lowest NameRank; `Launch` = `Items[0]`; `IsWeak` = all items weak; `IsVendorListed`, `IsPackaged` = any; `Kind` = that of the first Games item, else of the NameItem; `IsHelper` by that kind. `NameBases` (126): bases of the non-weak items (of all items if the group is weak), then the aliases, non-empty, distinct. `Absorb`: add, sort again, choose the NameItem again, unite aliases; `Registry` is not touched (it is attached later).

`SettleName` (137-147), when a registry record is attached: among items with the **same NameRank** as the NameItem, the first whose base equals the record's becomes the NameItem. If that item also has the LaunchRank of the first item, it moves to the front. From then on `Items` is no longer sorted, and later "first item that …" rules see the new order.

### 5.9 CatalogMerger

`Discovery/CatalogMerger.cs` (369). `Merge(candidates, previous, context)` (27-48). Input order does not matter (test `Input_order_does_not_matter`).

1. **MarkUninstallers** (62-72). Take all candidates with an UninstallKey: key → bases of their names. A candidate becomes Uninstaller (`Uninstaller`) if its kind is App, its source is neither Manual nor Registry, its **first** exe key is one of those keys, and neither the base of its name nor the fold of its file stem is among the names of that key.
2. Make items, sort them by `Compare`.
3. `registry` = items of source Registry. `living` = not EnrichOnly, has a launch, and **IsAlive** (74-81): target not `Missing`; for launch kind ShellItem the launch target not `Missing`; for Games the install location, if any, not `Missing`. `Away` counts as alive.
4. **JoinByKey** (85-114): union-find over items that share a key and for which `CanShare` (116-126): never an uninstaller with something else; every key kind except `aumid:` → yes; `aumid:` → yes if either has a package or either has no File, else only with the same File, the same non-null Root or the same name base. The root of a set is its lowest index; groups come in that order.
5. **AttachAliases** (128-135): for each item with a File and empty meaningful arguments, the name bases of registry records with the same File (not under `c:\windows\`, drive C only) become aliases.
6. **JoinByProduct** (138-178): repeat: list the groups that are no helpers under each of their NameBases; go through the names in ordinal order and through the pairs in group order; take the first pair with the highest score > 0; the group with the lower position absorbs the other. Until there is none.

   **Score** (181-210): 0 if either has a hosted item; if either is packaged; if both have an exact id (any `steam:` or `manual:` key); if the versions of the two NameItems conflict; if the architectures differ: when **both** groups are vendor-listed any difference counts (also null against x64), otherwise only two different non-null ones. Then the best over all pairs of items: same File → 4, but **0 for the whole pair of groups when their meaningful arguments differ**; same Product → 3; one's File under the other's Location → 3; same Root → 2; one is a loose desktop program and the publishers are the same company → 1.
7. **AttachRegistry** (217-262). `groupNames` counts NameBases of all groups of kind App or Game, `recordNames` the bases of all records. For each group that is not packaged and not a SystemTool, go through the records in sorted order; take a record with a higher score, or with an equal score > 0 and a **later** InstalledAt (false if either is null). Then `SettleName`. Score:
   - if the record has a web app id, or the group has one, or is hosted: 1000 when both ids exist and are equal, else 0;
   - bonus = 50 for the same name (record base in NameBases) + 5 if the record has a publisher;
   - items in order, skipping those without File or in a Windows folder: same File → **return** 500 + bonus; File under the record's usable folder → **return** 100 + min(length of folder, 200) + bonus. Quirk: the first item that hits decides, even if a later one would score 500;
   - else 10 if same name, group kind App or Game, and the name is unique among groups and among records.
   - Usable folder: normalised, and only if `InstallRootOfFolder` is not null (so `C:\Program Files` or a drive root does not count).
   - One record may be attached to several groups.
8. **DropCoveredGuesses** (270-284). Keep all groups that are not weak. Take the weak ones ordered by LaunchRank, then `Compare` of their first item; drop one if a known group `Covers` it or is the `SameListing`; otherwise keep it and count it as known. Known at the start: neither weak nor helper.
   - Covers (286-300), any pair of guess item g with File and known item k: g under k's Location; or, if k has a File: k's File under g's Product, g's File under k's Product, or g is from ProgramFolders with the same Root.
   - SameListing (303-310): a NameBase in common, no version conflict, and publishers (`PublisherOf`) of the same company or one unknown.
9. **AssignIds** (314-354). Keys of a group: all keys of its items, distinct, strength descending then ordinal. For each old entry with a common key: match value = Σ (10·strength + 1). Go through the matches by value desc, FirstSeen of the old entry, its id ordinal, first key of the group ordinal; a group without id takes the id and FirstSeen of an old entry that is not taken. An old entry is used up as soon as it is offered to such a group, even if its id was already used (possible only when the old catalog has duplicate ids).
   Groups left over, ordered by their keys joined with `\n` (ordinal): id = `ShortId` of the first key whose id is unused; if all are used, `ShortId(first key + "#" + n)` for n = 2, 3, …. FirstSeen = now.
10. **ChooseNames** (362-401). Full name: Manual NameItem → its trimmed name. Else `StripDecorations(name)`; with NameRank ≥ 5: `Clean(allVersions)` of the registry record's name, or of the own name if there is no record or the first item is from an extra folder. If the result has letters but no capital: the first of the item names (in order) and the record's name, each cleaned of all versions, that has a capital and the same fold.
    Display name: the full name as it is for helpers, SystemTools, Games and Manual, else `Clean(full)`. If several non-helpers then share a name (ignoring case) and their full names are not all equal (ignoring case), all of them get their full names back.
11. **Build** (405-451):
    - `packaged` = first item with a package; `library` = first Games item; `target` = packaged, else library, else first item with a File.
    - Launch from the first item; kind and reason from `library`, else the NameItem; TargetPath = `FilePath(target)`; Arguments and WorkingDirectory from `target`, raw.
    - Aumid: packaged's, else the first. PackageFamilyName: packaged's. Publisher: packaged → only its own, cleaned; else record's cleaned; else the first item with a usable one. Version: packaged, record, first item. InstalledAt: packaged, record, first item. InstallLocation: first item, then record.
    - Description: first item that has one that does not equal the display name (ignoring case).
    - Icon: from the launch item if it has a path; else from `target`; else from the first item with an icon path and **no** FilePath. Index from the same item.
    - Keys as in 9. OriginPaths: of the items in order, distinct ignoring case (first spelling stays). Sources: OR of the items, plus Registry if a record is attached.
    - AutoCategory: from the categorizer, which sees the finished entry; null categorizer or any exception → `other` (and a warning).
12. **Sort** (50-54): name ignoring case, then id ordinal.

Tests: all of `Discovery/CatalogMergerTests.cs`. The names say the rule; the ones that hold the finest points: `Two_shortcuts_with_different_names_meet_through_the_uninstall_entry` (5, 7), `Two_modes_of_one_game_are_two_entries` (arguments), `Two_editions_the_vendor_lists_next_to_each_other_keep_their_full_names` (6, 10), `Programs_of_one_suite_are_not_welded_together_by_a_shared_product_name` (NameBases), `Id_copied_from_a_sample_program_does_not_unite_strangers` (4), `Entry_left_behind_by_an_older_version_does_not_win` (7), `Ids_survive_everything_that_keeps_one_key`, `Ids_are_unique_when_one_old_entry_falls_into_two`, `Fresh_id_does_not_depend_on_time_or_machine_state` (9), `Merging_an_unchanged_pc_twice_changes_nothing`.

### 5.10 CatalogDiff.cs (33), PathProbe.cs (47), SourceRunner.cs (104)

**CatalogDiff.** `Compare(before, after)`: added and updated in the order of `after`, removed in the order of `before`; duplicate ids in `before` throw. `LooksSame` compares name, launch, kind, autoCategory, publisher, version, description, targetPath, arguments, workingDirectory, iconPath, iconIndex, packageFamilyName. **Not** compared: kindReason, installLocation, aumid, installedAt, sources, keys, originPaths, firstSeen. `Identical`: same order and every stored field equal, lists element by element, dates by instant. Tests: `CatalogDiffTests` `Reports_added_removed_and_updated`, `Bookkeeping_is_not_an_update_but_is_worth_saving`, `New_version_or_launch_route_is_an_update`.

**PathProbe.** One per scan; answers are remembered ignoring case.
- `IsOnServer`: ≥ 2 units, first is `\` or `/`, second is `\`, `/` or `?`. Quirk: `\\?\C:\x` counts as a server.
- `Check`: on a server → Away, **without asking** (asking would send the user's credentials there); shorter than 3 or second unit not `:` → Missing; network drive, drive not ready, or an error → Away; else Exists (file or folder) or Missing.
- `IsRemote`: on a server or a mapped network drive. `IsConnected`: asks for the root of the path, servers too, waits at most **4 s**; no answer → false. A path without a root (`""`) → false.

**SourceRunner** (21-130), one per source.
1. If the previous run has not ended, wait for it up to the timeout; still running → failure `still busy with an earlier scan`.
2. Run on a new background thread: STA, below-normal priority. It gets a token cancelled at the timeout. The caller waits timeout + 1 s: → failure `timed out after {seconds} s`. Any exception → failure with its message. Cancelled by the caller → cancelled.
3. **Failure**: the cached snapshot stays but its fingerprint becomes null; `IsBlind` when there was none; "changed" only if the cached one had a fingerprint.
4. **Run**: for ProgramFolders the extra folders that are not connected are left out (`Except`, which also removes duplicates). Fingerprint = build stamp + state, then `|` + each folder left out; null stays null. Not forced and equal to the cached one → cached result, not changed. Else scan.
5. A candidate that could not be read is replaced by the cached one with the same origin (exact), if any; the fingerprint becomes null either way.
6. **KeepDisconnected** (106-125), if there is a cache: old candidates whose origin is wanted, not connected and not found again (ignoring case) are added at the end. Wanted: Games all; ProgramFolders under an extra folder; Desktop under the shortcut archive; other sources nothing.
7. The build stamp is made of the module version ids of two assemblies: a new build never reuses old findings. Rust needs its own, for example a hash set at build time.

### 5.11 CatalogService

`Discovery/CatalogService.cs` (169). Owns the catalog; events come from background threads.
- Constructor: two sources of one kind → `ArgumentException`. Source timeout **30 s**.
- `LoadCache` (42-49): false unless schema 1, at least one entry and unique ids.
- `RescanAsync` (51-74): already cancelled → cancelled. Nothing running → start. Running and nothing queued → queue one. Queued → join it: **the newest options win, but Force stays on once asked**.
- Each caller can leave; the scan is cancelled when the last one leaves, and a queued one is then forgotten (77-88).
- After each scan (90-120): the next job is made current first; then `Scanned` (only on success); then `ScanStateChanged` if nothing follows; only then the callers get their answer. `ScanStateChanged` also comes once at the start of a chain, so a chain of scans gives exactly two. Exceptions of listeners are logged, one does not stop the others.
- **Scan** (122-160): read `scan-cache.json` (wrong schema → empty; the first of two equal sources counts); run all enabled sources at once; merge with `Now` = local time with offset; `KeepUnknown`; diff; then
  - if any snapshot changed, save the cache with **all** snapshots, also of disabled sources, ordered by source number;
  - if entries are identical to before, keep the old list object and **do not write `catalog.json`**, so `lastScan` on disk is older than in memory;
  - an I/O or access error when saving is logged, the result stays valid.
- `KeepUnknown` (163-169): for sources that failed without cache, old entries that had one of these sources and whose id is not in the new list are added, then sorted.

Tests: all 19 of `Discovery/CatalogServiceTests.cs`; for the points above `Requests_during_a_scan_share_one_more_scan`, `One_caller_leaving_does_not_spoil_it_for_the_other`, `Cancelling_leaves_the_catalog_as_it_was`, `Events_come_from_the_background_and_bad_handlers_are_contained`, `Nothing_is_written_when_nothing_changed`, `Failing_source_without_history_does_not_make_known_apps_vanish`, `Hanging_source_does_not_hold_up_the_scan`, `Shortcut_that_is_in_use_is_read_as_soon_as_possible`, `Folder_that_cannot_be_reached_keeps_its_apps`.

---

## 6 Categorization

### 6.1 CategoryRules.cs (263): the data

Text blocks, one per category, lines `kind: value, value`. **Copy the text verbatim into a data file** instead of retyping it. Values are split at `", "` (comma **and** blank), so a value may contain a comma without one. Check figures (values per kind):

| Category (in this order) | id | exe | is | has | in | by | about |
|---|---:|---:|---:|---:|---:|---:|---:|
| games | 18 | 74 | 30 | 196 | 21 | 90 | 8 |
| development | 16 | 110 | 23 | 137 | 15 | 34 | 23 |
| creative | 15 | 62 | 10 | 107 | 6 | 31 | 26 |
| media | 17 | 29 | 18 | 56 | 0 | 11 | 14 |
| communication | 16 | 28 | 18 | 40 | 0 | 10 | 11 |
| internet | 6 | 34 | 13 | 45 | 0 | 15 | 9 |
| productivity | 17 | 47 | 25 | 72 | 2 | 8 | 24 |
| hardware | 13 | 49 | 3 | 81 | 16 | 51 | 21 |
| utilities | 14 | 70 | 12 | 94 | 7 | 30 | 28 |
| system | 14 | 27 | 11 | 54 | 6 | 1 | 0 |
| **total 2239** | 146 | 530 | 163 | 882 | 73 | 281 | 164 |

A rule that repeats another of the same kind is ignored (first wins) and reported as a conflict; the test `The_rules_do_not_contradict_each_other` allows none. An unknown kind, an empty phrase or one of more than 6 words throws when the table is built.

### 6.2 RuleBasedCategorizer.cs (199)

`Categorize(entry)` (27-48), first answer wins:
0. Kind Game → `games`; SystemTool → `system`.
1. **id**: package family name, aumid, launch target: the longest rule that is a prefix of one of them, ignoring case; on equal length the earlier text.
2. **exe**: only if the program is the app's own.
3. **is**: whole name. 4. **has**: phrase in the name.
5. **in**: folders of the program (own program only). 6. **in**: folders of the install location.
7. **by**: phrase in the publisher (own program only).
8. **about**: phrase in the name. 9. **about**: phrase in the description. 10. `other`.

Names, publisher, description and the rules `is`, `has`, `by`, `about` are compared as `FoldedText.Of(x).ToWords()` ([7.1](#71-foldedtextcs-162)): folded, one blank between words. So `C++` keeps its signs and `Tom Clancy's` is `tom clancys`.

- **Program** (51-56): TargetPath if not blank; else the launch target if ShellItem and it ends with `.exe`; else the aumid if it contains `\`; else null.
- **Not its own program** (58-63): has non-blank arguments and the file (without folder, quotes, blanks and `.exe`) is a host, or a browser with `--app` in the arguments. Hosts: `cmd conhost powershell pwsh wt wscript cscript mshta rundll32 explorer msiexec control mmc notepad python pythonw py java javaw node update appvlp wsl bash`. Browsers: `chrome chrome_proxy brave brave_proxy msedge msedge_proxy vivaldi vivaldi_proxy comet comet_proxy opera`.
- **exe, in** (222-243): exact text first, then rules that end with `*`, longest prefix first; ignoring case. `id` values always act as if they ended with `*`.
- **is** (139-153): try the name; then without a leading `microsoft `; then cut the last word if it is a suffix or a version (`v` optional, then ASCII digits only) and try again. Suffixes: `x64 x86 64 32 bit 64bit 32bit version new classic user system preview beta app desktop for windows free portable shortcut`.
- **has, by, about** (196-219): runs of 1 to 6 words; most words win, then the longest text, then the leftmost.
- **in** (162-180): trim `"` and blanks, split at `\` and `/`. If the last part has an extension and the path does not end with a separator, it is a file and is left out; a file directly in `X:\Windows` → `system`. Then from the innermost folder outwards, skipping the folder after `Users`. **Quirk:** an install location such as `…\Tool\10.0` counts as a file, because `10.0` "has an extension", so its last folder is not looked at. The part `C:` is looked up like a folder.

Tests: all of `Core/CategorizerTests.cs`; `Well_known_apps_are_recognised_by_name_alone` has the most cases.

---

## 7 Search

The Rust port of this part exists already and was compared with recorded answers (see `docs/PROGRESS.md`). This section is the specification to check it against.

### 7.1 FoldedText.cs (162)

Text without blanks, punctuation and accents, plus for every unit: marks and the range in the original. Per unit `c` of the source (53-100):
1. **Joiner** → skipped, changes nothing: `'` U+2019 U+2018 U+02BC `` ` `` U+00B4 ™ ® ©.
2. **Attached** (tatweel U+0640, categories Mn, Me, Mc, Cf) → lengthens the range of the character before it, if no gap is open.
3. Not a letter or digit, and not `+` or `#` directly after a character → a gap: next character starts a **Word**; also a **Segment** if `c` is one of `: ( ) [ ] | – — /`, or `-` after a blank.
4. Else fold (148-190) to 0..24 units. The first gets the mark: the open gap (Word, perhaps with Segment; both at the very beginning), else **Part** if the shape changes. Zero units → skipped without closing the gap.

Shapes: Digit (Nd), Lower, Upper, Arabic (U+0600-06FF, FB50-FEFC), OtherLetter. A Part starts when the shape differs from the one before, except Upper→Lower; and at an Upper after an Upper when the next source unit is Lower (`OBS|Studio`). A sign takes the shape before it.

Fold: ASCII lower-cased. `ß ẞ`→`ss`, `æ`→`ae`, `œ`→`oe`, `ø`→`o`, `đ ð`→`d`, `þ`→`th`, `ł`→`l` (both cases), `ı`→`i`, `ς`→`σ`. Digits of any script → 0-9. Else NFKD of the single unit, only letters and digits kept, at most 24: `ى ی`→`ي`, `ة`→`ه`, `ک`→`ك`, `ٱ`→`ا`, Katakana U+30A1-30F6 → Hiragana, else lower-cased. (The longest NFKD of one unit is 18 **(measured)**, so 24 never cuts.)
`Mask`: bit `c-'a'`, `26+digit`, or `36 + c % 28`. `ToWords`: a blank before each unit marked Word except the first.

### 7.2 IndexedDocument.cs (102), SearchQuery.cs (43)

- Boost: not finite → 0, else clamped to 0..1. `NameStarts`: bit for each of the first **64** units that is a Word or Part.
- Fields: keywords, publisher, category, each folded and followed by `\0`. Weight by position: keyword **0.6**, publisher **0.45**, category **0.3**.
- Acronyms: one of Word starts and one of Word-or-Part starts; the second only if its text differs; none if fewer than 2 positions (if the parts version has fewer than 2, there are none at all). Digits after a taken digit are taken too. Segment starts: Segment marks and the first digit of each number. `Find(token)`: the first occurrence that starts at a segment start and ends at the end or at a segment start.
- Query: folded; tokens split at Word marks only, at most **10** (the rest is ignored in tokens but part of `Whole`). `IsOnlyLetters`: every token has 1 unit. `HasSigns`: U+3040-30FF, 3400-9FFF, F900-FAFF. Allowed typos: ≥ 8 units 2, ≥ 4 units 1, else 0.

### 7.3 Matcher.cs (286)

Levels: Typo 100, Scattered 200, InsideField 300, Field 400, InsideName 500, Initials 600, WordStart 700, Acronym 800, NamePrefix 900, ExactName 1000. **Convincing** from 400.

`Match(doc, token, allowGuesses)` (44-58):
1. If all mask bits of the token are in the name: `FindInName` (inside words only if ≥ 3 units, signs, or guesses allowed and exactly 2 units); below Acronym and ≥ 2 units: `FindAcronym`; below Initials and ≥ 2 units: `FindPath(scattered: false)` → Initials with quality 0.8 if it starts at 0, else 0.4.
2. Nothing yet, and ≥ 2 units or signs: fields. 3. Nothing yet, guesses allowed, ≥ 3 units: `Guess`.

- **FindInName/Judge** (84-117): at 0: whole name → ExactName 1; else NamePrefix 1 if it ends at a word or part end, else 0.6. At a Word or Part: WordStart (1 or 0.6) minus 0.3 if only a Part. Else InsideName 0.7/0.4, not across a Word mark. Best level, then quality, first wins; a hit at 0 ends the search.
- **FindAcronym**: first acronym that has it: 1 if complete, 0.8 at its start, else 0.6.
- **Fields** (138-154): at a start → Field, else InsideField (≥ 3 units or signs, not across a word); quality = weight + 0.4 if it ends at a word or part end.
- **FindPath** (184-243), tokens ≤ 32 units, first 64 units of the name: each next letter follows directly or starts a later word or part; scattered also skips up to 2 letters inside a word. Bit sets forward, then backwards the closest position. Not scattered: a run of ≥ 4 letters that is not the last must reach the end of its word (`IsCutOff`), and no skipped word may be longer than 3 (`SkipsWord`). Scattered: at most `1 + length/2` runs (integer division). Port this bit by bit.
- **Guess** (156-165): letters not in the name (counted by mask bits) ≤ allowed typos → `FindTypo`. If no foreign letters and a scattered path exists: fit = n / (n + gaps), gaps: 2 for a jump over a start, else letters skipped; fit ≥ 0.65 → Scattered with quality fit; else the typo if any; else Typo with fit/2.
- **FindTypo** (286-343): from each start; edit distance with swaps of neighbours. Skipped if neither of the first two letters of the name part equals one of the first two of the word. Quality = 1 − 0.3·distance − 0.2 if not at a word end − 0.02·|length difference|; a wrong first letter needs a word end; best quality, first wins, and it must be > 0.

### 7.4 SearchEngine.cs (163)

Score (100-124): 0 if any token is missing. Total = level + 45·(coverage + quality)/2 + 10·(average level)/1000 + 25·boost. Whole query as beginning of the name, with ≥ 2 tokens: ExactName or NamePrefix (1 or 0.6), coverage = whole/name length. Otherwise level = lowest of the tokens, capped at NamePrefix with ≥ 2 tokens; coverage = min(1, Σ token/name length for matches in the name); quality and average level are means. Units throughout.

`Search(query, limit=60)` (26-56): blank query, limit ≤ 0 or empty index → nothing. Cut to **200** units.
1. **Literal** reading. Each reading runs without guesses; if nothing is convincing, again with guesses, after which: any score in [200, 300) removes those below 200; of scores < 300 only the first **10** stay.
2. Query has Arabic letters (U+0621-064A, FEF5-FEFC): all Latin readings of the keys that contain none of `` , ; [ ] ` `` and find something. Else, if the literal one is not convincing: the Arabic layout reading if it finds something; and, only if convincing, the Russian, Ukrainian, Greek, Hebrew readings (to them if the query has an ASCII letter, from them otherwise). Readings of another layout whose tokens are all single letters are ignored.
3. If any reading is convincing, the others are dropped, also the literal one.
4. Merge: the literal hits first; then documents only others found, best score each, sorted, scores multiplied by (last literal score / 1100), or 1 without literal hits.
5. Order: score desc, name ignoring case, id ordinal. Highlights: matched again **with** guesses allowed; joined within a word across dropped characters; in units of the original name.

Rebuilding the index is atomic; a running search keeps the old one. `Rebuild(null)` throws; a null name is an empty name.

### 7.5 KeyboardLayout.cs (102), SearchAliases.cs (57)

- Tables of keys: lines 12-15 (Latin/Arabic 101, plain and shifted) and 23-26 (four other alphabets). Lam-alef is one key (B) but also G, H: up to **8** Latin readings, the B reading first. Shifted keys count as plain ones.
- Aliases: 39 entries (lines 9-51), first match wins: program stem, whole name or aumid equal, or package family name begins with `app_`; ignoring case. `--app` in the arguments switches off only the program stem.
- The documents are built by `src/Nexus.App/ViewModels/LibraryViewModel.cs:243-263`: keywords = target file stem; the found name if renamed; aliases; the English category name in Arabic; names of collections. Boost = min(1, usage/8)·0.8 + 0.2 for favourites. Also used by `StoreSearch.cs` and `PacksViewModel.cs`.

Tests: all of `Core/SearchEngineTests.cs`. Speed: `Search_is_fast_enough_for_every_key_press` (median < 15 ms with 500 documents, < 75 ms with 5000).

---

## 8 Library

### 8.1 ResolvedApp.cs (94)

- `Name` = user's name unless blank; `CategoryId` = user's unless empty.
- **EffectiveLaunch** (14-40): nothing custom → the entry's launch. Custom target → Uri if it looks like one, else ShellItem, with the custom arguments and folder or null. Only arguments or folder: start from the target `.exe` with the entry's own arguments and folder if the launch is no URI, the app is not packaged and there is such a target, else from the entry's launch; then replace what is custom.
- **LooksLikeUri** (43-50): first `:` at index ≥ 2 and before it only ASCII letters, digits, `+`, `-`, `.`.
- **UsageRank** (60-66): Σ 0.5^(max(0, age in days)/10) over RecentLaunches. `Math.Pow` and `powf` may differ in the last bit; that decides nothing unless two apps have equal histories.
- **IsNexus** (72-75): target is the running program itself, or `OwnName.IsProgram` and the publisher is NaMoha; ignoring case.
- **Resolve** (78-96): leaves out itself, removed, hidden (unless asked for), and, unless favourite, helpers and Windows tools according to the settings.
- **Sort** (98-105): first by name, then stable: MostUsed by rank desc; RecentlyUsed by LastLaunched desc (none last); RecentlyInstalled by InstalledAt, else FirstSeen, desc; Custom by position in the list, the others after them by name.

**Names are sorted with `CurrentCultureIgnoreCase`**: ICU collation of the Windows region, whatever language NaRa has. Measured order of a sample: en-US `_a` `.net` `(x)` `1` `10` `2` `Ä` `a b` `a-b` `ab` `b_1` `B1` `z` `أ`; ar-AE the same but `أ` before `Ä`. So punctuation sorts before digits before letters, `10` before `2`, and Arabic before Latin only in an Arabic region. Equal names keep the catalog order (ignoring case, then id). `src/Nexus.App` and the pack, store and uninstall code sort and search with the same comparer. Options in Rust: `icu_collator` with the region's locale, or `ucol_*` of the `icu.dll` in Windows. `CompareStringEx` uses other tables and gives another order for punctuation.

### 8.2 LibraryRules.cs (119)

- `Blank`: trim, then trim U+200B-200F and U+FEFF, then trim; empty → null. (Mixed ends such as `ZWSP blank ZWSP` are only partly cleaned.)
- `HexColor`: trimmed, `#` + 6 hex digits, upper-cased; else null. `KnownCategory`: a built-in or custom id (exact), else null.
- `IsShownFavorite`: favourite, not hidden, not removed. `IsPristine`: equal to the default except Keys and LastKnownName. `ReferencedIds`: CustomOrder and members of collections. `Unique`: not blank, distinct (ordinal), order kept.
- `Reorder(current, wanted)`: positions of mentioned ids are filled with `wanted` in order, others stay, the rest of `wanted` goes to the end.
- `ManualName`: given name unless blank; a URI target itself; else the file name without extension after cutting trailing separators; else the target.
- `Sanitize` (77-104): custom categories (id and name not blank, no built-in id, first of equal ids, glyph default E8EC); collections (id not blank, first of equal ids, name default `Collection`, glyph and colour default, members unique); CustomOrder unique; apps: null and blank ids dropped, texts blanked, unknown category → null, counts ≥ 0, RecentLaunches newest first and at most **60**, keys unique, and pristine ones without keys dropped; FavoriteOrder = the listed shown favourites, then all other shown favourites in file order; manual apps need id and target; archived shortcuts need both paths. Schema becomes 1.

### 8.3 LibraryReconciler.cs (71)

After each scan. **Moves**: leftovers = user data whose id is not in the catalog, ordered: with decisions first, then last launched desc; each key (ignoring case) belongs to the first. For each entry in catalog order that has no data or pristine data: its first key that belongs to a leftover that has not moved yet moves that data to the entry's id, and renames the id in FavoriteOrder, CustomOrder and collections (distinct). **Refresh**: entries with data or referenced get LastKnownName and Keys; pristine, unreferenced data is dropped, also of apps that are gone. Returns the same object when nothing changed, so nothing is saved or announced. Note that the entry of a manual app has a hash as its id like every other (from its key `manual:man_…`), not `man_…`.

### 8.4 LibraryService.cs (314)

- **Mutate** (281-294): under a lock swap the data, queue the save, queue the announcement; listeners run outside the lock, in order, one thread at a time, and may change data again. The same object returned means nothing happened. A failing listener is logged.
- **Edit** (322-356): user data that becomes pristine is removed, unless it has keys and its id is referenced. FavoriteOrder is kept equal to "shown favourites": new ones at the end; one that was only hidden or removed returns to its remembered place (358-375, in memory only: in front of the first remembered follower that is still there).
- SetEdits: a name equal to LastKnownName is stored as null. SetCategory: unknown id → ignored with a warning; blank → automatic. SetCustomOrder: empty clears it. SetFavoriteOrder, SetCollectionOrder: only members count, partial lists allowed. RecordLaunch: count stops at 2^31−1, LastLaunched = the later one, 60 kept.
- Ids: `col_`, `cat_`, `man_` + first 12 hex digits of a random GUID.
- CreateCategory returns an existing one with that name ignoring case: custom names, and built-in ones in **English, Arabic and the shown language**. RenameCategory refuses a name that is taken (keeps the old one). DeleteCategory sets its apps to automatic.
- RemoveManual removes data, order and membership under the `man_` id. **Quirk:** the catalog entry has another id (a hash), so what is stored under that one stays. AddManual/UpdateManual with a blank target throw. UpdateManual with an unknown id adds it (undo).
- `Categories`: built-in with translated names, then custom.

Tests: `Core/LibraryServiceTests.cs`, all; the names say the rule.

### 8.5 DocumentStore.cs

(306) One JSON document in memory; `library.json` and `settings.json` use it.
- **Save**: 400 ms after the last change, at most 2000 ms after the first unsaved one. After Dispose at once. `Flush` writes now.
- **Write**: up to 4 attempts on I/O and access errors, 25, 50, 75 ms apart; a failure is logged and the value stays pending for the next change. If the file could not be read at the start, it is copied to `.unread` first.
- **Load** (42-54): read the bytes, up to 5 attempts 40 ms apart, sharing allowed. Unusable main file → moved to `.damaged`; then `.bak`; then null (defaults).
- **Read** (163-185): skip a byte order mark; not JSON or root not an object → unusable. Schema missing or different → copy to `.v{number}` or `.vunknown`, and read on. All top-level properties present → read directly, else, or on an error, repair.
- **Repair** (198-228): fill missing top-level properties with the defaults, read; on an error drop the value named by the error's path (the deepest part of it that exists) and try again, at most **500** times; then keep the file as `.damaged` and log. An error at the root → unusable.
- What one bad value costs, seen by the path .NET reports: a wrong enum name or a text where a number belongs costs that value; a missing required property costs the whole object it is missing in. In Rust the behaviour is easier to reach by reading each value on its own from `serde_json::Value` than by imitating the paths.

Tests: `Odd_files_are_tolerated`, `One_unreadable_value_does_not_cost_the_library`, `A_truncated_library_comes_back_from_the_backup`, `Two_damaged_files_mean_an_empty_library_and_the_evidence_is_kept`, `A_newer_library_is_kept_aside`; in `SettingsServiceTests`: `Constant_changes_cannot_postpone_saving_forever`, `A_value_of_the_wrong_type_or_an_unknown_name_costs_only_itself`, `A_file_that_cannot_be_read_at_start_is_set_aside_before_it_is_replaced`, `A_failed_save_is_retried_with_the_next_change`, `A_change_after_dispose_is_still_saved`, `A_byte_order_mark_is_not_damage`, `A_file_without_a_schema_is_kept_too`.

---

## 9 Files on disk

`Storage/JsonFile.cs` (71), used for `catalog.json` and `scan-cache.json`: save to `.tmp`, flush to the disk, then `File.Replace` with the old file as `.bak` (or a move if there is none). Load: main file; if missing, unreadable, invalid or `null`, the `.bak`; an invalid main file is also copied to `.damaged`. An I/O or access error is logged and also leads to the `.bak`.
`ScanCache`: schema 1, `snapshots` of `source`, `fingerprint` (left out when null), `candidates`.

---

## 10 Probe: the seam

`Probe/Program.cs` (161), `Probe/ProbeCategorizer.cs` (12).

**Data folder:** `NEXUS_DATA` as it is, else `%TEMP%\nexus-probe`; a blank value ends in the user's real folder ([3](#3-files-directly-in-nexuscore)). The folder keeps the cache and the ids between runs.
**Arguments:** command = first argument, lower-cased. Flags = arguments that begin with `--`, ignoring case. `--extra=<folder>` (case-sensitive, repeatable). `--force` ignores the cache. Archive = the data folder's.
**Every command scans:** `LoadCache`, then one `RescanAsync` with all sources. Output is UTF-8 without a byte order mark, lines end with `\r\n`.
**The categorizer is a stand-in** (`ProbeCategorizer.cs`): Game → `games`, SystemTool → `system`, else `other`. So `autoCategory` in the output says **nothing** about the rules of section 6.

**`scan --json`** (66-70): the `Catalog` in the dialect of [4.2](#42-the-json-dialect-storagenexusjsoncs31-35), `entries` without helpers unless `--all`, in catalog order. Nothing else is printed. Exit code **0, also when a source failed**; without `--json` it is 2 then.

**`scan`** without `--json`: a table of sources (Source, Found, ms, Cached, Error), an empty line, a table of entries (Name cut to 46, Kind with reason, Category, Publisher cut to 26, Sources, Launch kind, Target with arguments cut to 50), an empty line, counts per kind over **all** entries, a total line, and `  updated: …` lines. Cut texts end with `…`. Columns are padded by units, separated by two blanks, the last is not padded.

**`dupes`** (86-103): all pairs i < j of the entries without helpers, in catalog order, with an equal `Key(name).Base` or the same target path. Per pair three lines, then `N pairs`; exit code 0:
```
same name, same file        (or: same name / same file)
    <name>  [AF+SM]  <target path, else launch target>  <arguments>
    <name>  [DT]  <…>  <…>
```
Codes joined with `+` in this order: AF AppsFolder, SM StartMenu, DT Desktop, RG Registry, AP AppPaths, PF ProgramFolders, GM Games, MN Manual. The two blanks before missing arguments stay.

**`why <text>`** (105-123): exit code 0.
```
Findings:
  [<source>] <name>  <kind> <reason>[  (details only)]
      found     <origin>
      …
      keys      <key>  <key>
Entries:
<the AppEntry as indented JSON>
```
Findings come from the saved `scan-cache.json` (sources in number order, candidates as found) if name, target, origin or aumid contain the text, ignoring case. Labels padded to 10: found, target, args, aumid, publisher, version, folder, icon, each only if present; then always keys. Without a reason a blank remains at the end of the first line. Entries (helpers included) if name, target, aumid or the keys joined with `|` contain it.

Other commands (`watch`, `store`, `installed`, `uninstall-plan`, `uninstall`) belong to other documents. Unknown or incomplete: usage text, exit code 1.

### How to compare

1. Two **fresh** data folders, set explicitly, one per program. Both scans with `--all`, one after the other.
2. Compare parsed JSON. Ignore `lastScan` and `firstSeen` (time of the scan). Everything else must be equal, including `id`, `keys` in order, `originPaths` in order, and the order of `entries`. Compare `installedAt` as instants.
3. A second scan of each with its old folder must give the same ids and an unchanged file.
4. Differences between two runs of the *C#* probe are noise of the PC (a file in use, an app that updates itself). Run it before and after the Rust one, and count only what both C# runs agree on.
5. Stronger and repeatable: give the candidates of a C# `scan-cache.json` to the Rust merger with every path taken as present, and the same to the C# merger through a small recorder as in `compare/csharp`. That also allows the real categorizer, extra folders, manual apps and an older catalog, none of which `scan --json` covers.
6. `scan-cache.json` compares the sources one by one, but fingerprints contain the build and can never be equal.

These outputs contain what is installed on somebody's PC. They must not be committed.

---

## 11 Behaviour that no test proves

Searched by name in `tests/Nexus.Tests`; nothing calls these directly:
- `ResolvedApp.EffectiveLaunch`, `UsageRank`, `LibraryQuery.Sort`, `InOrder`, and `Resolve` with its filters (the only test there is `Core/LibraryQueryTests.cs` `Only_NEXUS_itself_is_left_out`).
- `ByteSize`; the value of `Digest.ShortId`; `SteamKeyValues` on its own (only through manifests); `PathProbe.IsOnServer`, `IsRemote`.
- The JSON text (escapes, order, dates): tests read it back but do not look at it. All output of the probe.
- A blank `NEXUS_DATA`; an Epic file whose root is no object; the `HasExtension` quirk of 6.2; the "first item decides" quirk of 5.9 step 7.
- `MachineTests` reads the real PC, so it proves that the sources work, not what they find.

For these, record answers of the C# version before porting, as was done for the search.

## 12 Questions for the owner

1. **Itself:** both versions are called NaRa by the same publisher and exist side by side. `IsNexus` hides every `NaRa.exe`/`NEXUS.exe` of NaMoha. Should each version show the other one? And the Rust version must not take the folder of the C# one, which `OwnFolder` would choose.
2. **Ids after an import:** ids are equal only while keys are. Does the import take the catalog too, so that ids survive, or only `library.json`? (Keys in the library re-attach the data then.)
3. **Epic file with a wrong root, `10.0` as a file, region format in ByteSize:** keep these quirks or fix them in both versions?
4. **Names with half a character** from a damaged shortcut: the C# scan of that source fails, or the merge throws. Is replacing it with U+FFFD accepted as a difference?
5. **Collation:** is a different order of names with punctuation acceptable? If not, `icu.dll` of Windows is the way to get the same one.

---

## Appendix: all patterns

Taken from the sources by a script. `[i]` = ignore case; all are culture-invariant. The two patterns written in verbose mode (`UninstallName`, `AuxiliaryFile`) are shown without their layout; blanks that count are inside `[ ]`. Constants are filled in.

### AppNames.cs

```text
Whitespace  :100
    \s+
ShortcutSuffix  :103  [i]
    \s+[-–—]\s+(?:shortcut|اختصار|verknüpfung|raccourci|acceso directo|collegamento|atalho|snelkoppeling|genväg|skrót|ярлык|kısayol|ярлик|пряк път|快捷方式|捷徑|ショートカット|바로 가기|zástupce|odkaz|parancsikon|genvej|snarvei|pikakuvake|συντόμευση|comandă rapidă|prečac|קיצור דרך|میانبر|ทางลัด|lối tắt)(?:\s*\(\d+\))?$
ShortcutPrefix  :106  [i]
    ^shortcut to\s+
ExecutableSuffix  :109  [i]
    \.(?:exe|lnk|url|bat|cmd|appref-ms)$
ArchitectureSuffix  :114  [i]
    (?<=\S)(?:\s*[\(\[]\s*(?:(?:x86_64|x86-64|amd64|arm64|x64|x86|win64|win32|(?:64|32)[\s-]?(?:bits?|бит|разрядная|位元?|ビット|비트))(?:\s+[a-z]{2}(?:-[a-z]{2,4})?)?|(?:current\s+)?user|machine)\s*[\)\]]|[\s\-_]+(?:x86_64|x86-64|amd64|arm64|x64|x86|win64|win32|(?:64|32)[\s-]?(?:bits?|бит|разрядная|位元?|ビット|비트)))$
ArchitectureTag  :117  [i]
    \b(?:x86_64|x86-64|amd64|arm64|x64|x86|win64|win32|(?:64|32)[\s-]?(?:bits?|бит|разрядная|位元?|ビット|비트))\b
LanguageSuffix  :120  [i]
    \s+-\s+[a-z]{2}-[a-z]{2}$
AnyVersionSuffix  :127  [i]
    (?<=\S)[\s\-_]+\(?(?:(?:version|ver\.?|versión|versão|versione|versie|versio|versió|versjon|verzió:?|verze|verzia|wersja|različica|versiunea|версия|версія|έκδοση|الإصدار|نسخه|גרסה|גירסה|版本|バージョン|버전|เวอร์ชั่?น|phiên bản|v\.?)?\s*\d+(?:\.\d+)+[a-z]?|(?:version|ver\.?|versión|versão|versione|versie|versio|versió|versjon|verzió:?|verze|verzia|wersja|različica|versiunea|версия|версія|έκδοση|الإصدار|نسخه|גרסה|גירסה|版本|バージョン|버전|เวอร์ชั่?น|phiên bản)\s*\d+)(?:[\s\-]*(?:alpha|beta|rc|preview|build)[\s\-.]*\d*)?(?: sürümü)?\)?$
LongVersionSuffix  :130  [i]
    (?<=\S)[\s\-_]+\(?(?:version|ver\.?|versión|versão|versione|versie|versio|versió|versjon|verzió:?|verze|verzia|wersja|različica|versiunea|версия|версія|έκδοση|الإصدار|نسخه|גרסה|גירסה|版本|バージョン|버전|เวอร์ชั่?น|phiên bản|v\.?)?\s*\d+(?:\.\d+){2,}[a-z]?(?: sürümü)?\)?$
VersionNumber  :133
    \d+(?:\.\d+)*
```

### PathRules.cs

```text
VersionSegment  :150
    ^(?:(?:app-|v|version[ -]?)?\d+(?:\.\d+)+(?:[-+_].*)?|[0-9a-f]{16,}|\{[0-9a-f-]{36}\})$
```

### IdentityKeys.cs

```text
Token  :110
    (?:[^\s"]|"[^"]*"?)+
NoiseArgument  :113
    ^(?:--source-shortcut-location=.*|--app-launch-source=.*|--app-url=.*|--launch-source=.*|--profile-directory=default|--from-start-?menu|/prefetch:\d+|--start-?menu)$
ProcessStart  :116  [i]
    --processStart(?:AndWait)?[ =]"?([^\s"]+\.exe)
HostedApp  :119  [i]
    (?:^|\s)--(?:app-id|app|artifact-app)=
BrowserHost  :122  [i]
    _(?:proxy|pwa_launcher)\.exe$
WebApp  :125  [i]
    --(?:uninstall-)?app-id=([a-p]{32})
SteamUri  :128  [i]
    ^steam://(?:rungameid|run|launch)/(\d+)
SteamGame  :131  [i]
    -applaunch\s+(\d+)
```

### EntryClassifier.cs

```text
UninstallerFile  :168  [i]
    ^(?:unins\d{0,3}|uninst|uninstall(?:er)?|uninstal|uninstall[ _\-].*|.+[ _\-]uninstall|uninstall\w+|.+uninst|unwise(?:32)?|au_|(?:deinstal|desinstal|désinstal|disinstal|dezinstal|odinstal|avinstal|afinstal|деинстал|удалить|卸载|卸載|アンインストール|제거).*)\.exe$
UninstallArgument  :171  [i]
    (?:^|\s)(?:--?|/)(?:uninst(?:all)?|removeonly)(?:\s|=|$)
MsiRemoval  :174  [i]
    (?:^|\s)[/-](?:x|uninstall)\s*"?\{
UninstallName  :186  [i]
    ^(?:un-?install(?:ation)?|deinstall(?:ieren|ation)?|désinstall(?:er|ation)|desinstal(?:ar|ación|ação|·la|·lar|lar)|disinstall(?:a|à|are|azione)|de[zs]instal(?:are|ează|acja|uj)|odinstal(?:uj|ować|ovat|ace)|odinštal(?:ovať|ácia)|deinstaliraj|afinstall(?:er|ation)|avinstall(?:er|era|ation|ering)|деинсталл(?:ировать|яция)|деинсталиране|удалить|видалити|деінсталювати|απεγκατάσταση|gỡ[ ]cài[ ]đặt|copot[ ]pemasangan|hapus[ ]instalan|अनइंस्टॉल|(?:إلغاء|إزالة)[ ](?:ال)?تثبيت|(?:حذف|لغو)[ ]نصب|הסר(?:ת)?[ ]ה?התקנ\w*|언인스톨|(?:프로그램|설치)[ ]?제거|un-?installer|deinstaller|désinstalleur|desinstalador|disinstallatore)(?:[\s\-]|$)|[\s\-](?:un-?install(?:ation)?|deinstall(?:ieren|ation)?|désinstall(?:er|ation)|desinstal(?:ar|ación|ação|·la|·lar|lar)|disinstall(?:a|à|are|azione)|de[zs]instal(?:are|ează|acja|uj)|odinstal(?:uj|ować|ovat|ace)|odinštal(?:ovať|ácia)|deinstaliraj|afinstall(?:er|ation)|avinstall(?:er|era|ation|ering)|деинсталл(?:ировать|яция)|деинсталиране|удалить|видалити|деінсталювати|απεγκατάσταση|gỡ[ ]cài[ ]đặt|copot[ ]pemasangan|hapus[ ]instalan|अनइंस्टॉल|(?:إلغاء|إزالة)[ ](?:ال)?تثبيت|(?:حذف|لغو)[ ]نصب|הסר(?:ת)?[ ]ה?התקנ\w*|언인스톨|(?:프로그램|설치)[ ]?제거|卸载|卸載|(?:uygulamasını|programını|yazılımını)[ ]kaldır)$|^(?:卸载|卸載|解除安裝)(?!工具|大师|软件|軟體|助手|程序管理)|^アンインストール|アンインストール(?:する)?$|ถอนการติดตั้ง
RemoveName  :195  [i]
    ^(?:remove|verwijder|verwijderen|poista|odstrani|odstranit|odstrániť|usuń|ukloni|fjern|ta bort|supprimer|eliminar|remover|rimuovi|إزالة|حذف|הסר|הסרת|eltávolítás|eltávolítása|移除|gỡ bỏ)(?:\s|$)|\s(?:entfernen|kaldır|제거|삭제|eltávolítása)$
RemoveFile  :198  [i]
    ^(?:remove(?!r)|delete|unin)|(?:remove|unin)\.exe$
InstallerStore  :201  [i]
    \\(?:installshield installation information|package cache)\\
WebArgument  :205  [i]
    (?:^|\s)"?https?://
QuotedOrPlainPath  :208  [i]
    "[a-z]:\\[^"]+"|(?<![\w"])[a-z]:\\[^\s"]+
CrashReporter  :211  [i]
    \b(?:crash|error|bug|dump)[ -]?(?:report(?:s|er|ing)?|handler|sender|collector)\b
CrashFile  :214  [i]
    crashpad|crash[ _\-]?(?:report|handler|sender)
UpdateCheck  :217  [i]
    \b(?:check|look|search) for (?:\w+ )?updates?\b|^updates?$|^updater$|^(?:auto|software) ?updater$|\bnach (?:\w+ )?(?:updates?|aktualisierungen) suchen$|^(?:rechercher|vérifier) (?:les |des )?mises à jour|^(?:buscar|comprobar) (?:si hay )?actualizaciones|^(?:procurar|verificar) (?:se há )?atualizações|^(?:cerca|controlla|verifica) (?:gli )?aggiornamenti|^(?:zoeken naar|controleren op) updates|^sprawdź (?:dostępność )?aktualizacj|^(?:проверить|проверка) (?:наличи[ея] )?обновлени|^перевірити (?:наявність )?оновлен|^güncel(?:leme|leştirme)leri (?:denetle|kontrol et)|^التحقق من (?:وجود )?(?:ال)?تحديثات|^(?:检查|檢查)更新|^(?:更新|アップデート)[をの]確認|^업데이트 확인
Diagnostics  :223  [i]
    ^telemetry (?:log|dashboard)\b|\bdiagnostic (?:report|log)s?\b|^collect logs?\b|\blog collector$
ResetOrRepair  :226  [i]
    \breset (?:all )?(?:\w+ )?(?:settings|preferences|configuration)\b|^(?:repair|modify)(?:\s|$)|^change or remove\b|\brepair tool$|^restore defaults?\b|\bsafe mode\)?$
DriverHelper  :229  [i]
    \bkernel module\b|^(?:un)?load .*\bdriver$|^(?:un)?register\s
ExtraInstall  :232  [i]
    ^install (?:additional|optional|extra|missing)\b|^install\b.*\b(?:drivers?|tools|service|plug-?ins?|runtimes?|redistributables?|components?)\b
AboutBox  :235  [i]
    ^about\s
SetupWord  :238  [i]
    (?:^|[\W_])(?:setup|installer)(?:$|[\W_])
DocumentName  :241  [i]
    ^read ?me\b|^release notes\b|^licen[cs]e(?: agreement)?$|\b(?:documentation|manual|user'?s? guide|reference guide|release notes)$|^what'?s new\b|^what is new\b
WebName  :244  [i]
    \b(?:website|web site|home ?page|on the web|online (?:help|support|documentation))$|^visit\s
GameArgument  :247  [i]
    (?:^|\s)(?:--productcode=|--launch-product=|-applaunch\s+\d|/command=runGame\b)
```

### ExeRules.cs

```text
InstallerFile  :141  [i]
    ^(?:setup|install|installer|.*[ _\-.]setup(?:[ _\-.].*)?|setup[ _\-.].*|.*installer.*|.*install|install[ _\-].*|\w+setup(?:[ _\-]?x?(?:64|86|32))?|autorun|(?:.*[ _\-])?bootstrap(?:per)?)\.(?:exe|msi)$
AuxiliaryFile  :144  [i]
    update(?:r|s|32|64)?(?:[ _\-.\d]|\.exe$)|updater|^up(?:grade|date)|patcher|crash|bugreport|bug_report|errorreport|sendrpt|senddmp|dumper|helper|service|svc\d*\.exe$|daemon|broker|watchdog|monitorhost|handler|elevat|adminproxy|redist|dxsetup|dxwebsetup|directx|dotnet|oalinst|physx|ndp\d|telemetry|feedback|diagnos|unregister|licens|sysinfo|prereq|compat(?:ibility)?[ _\-]?(?:tool|check)|notif(?:y|ier|ication)|tray(?:icon|menu)?\.exe$|splash|injector|native[ _\-]?messag|webview|subprocess|renderer|anti-?cheat|battleye|beservice|vanguard|denuvo|^7z[ar]?\.exe$|^git(?:k|-gui|-cmd)\.exe$|^(?:ffmpeg|ffprobe|ffplay|curl|wget|aria2c?|yt-dlp|openssl|adb|fastboot|protoc|sqlite3|devcon|dpinst.*|certutil|makensis|nssm|srvany|gswin.*|qt.*designer|assistant|linguist|qml.*)\.exe$|(?:^|[ _\-.])(?:cli|cmd|console|tests?|debug|unittest|server|host|worker|engine)\.exe$
DoubtfulFile  :157  [i]
    agent|proxy|container|repair|cleanup|register|activat|migrat|overlay|hook|(?<!down|up)loader|stub|shim|wrapper
Interpreter  :160  [i]
    ^(?:python|pythonw|py|pyw|pip|node|npm|java|javaw|javaws|ruby|rubyw|perl|wperl|php|php-win|lua|luajit|bash|sh|git|dotnet|chrome_proxy|chrome_pwa_launcher|chromedriver|msedgedriver|geckodriver)[\d.\-]*\.exe$
AuxiliaryText  :163  [i]
    \b(?:uninstall(?:er)?|setup|installer|installation|install manager|updater|update service|redistributable|crash ?(?:pad|report\w*|handler)|helper|service|redist|anti-?cheat|self-extract\w*|command[ -]line|splash ?screen)\b
PlaceholderText  :166  [i]
    ^(?:application|app|program|product ?name|todo.*|<.*>|electron|setup|launcher|main|default|unknown|microsoft® windows® operating system|.*[\\/].*|.*\.(?:dll|tmp))$
```

### Publishers.cs

```text
Unusable  :30  [i]
    ^(?:CN|O|OU)=|ms-resource|^@\{|^todo|[\\]|^<.*>$|^(?:unknown|n/?a|none|default company(?: name)?|my company.*|your company.*|company(?: ?name)?|publisher)$|^\{?[0-9a-f]{8}-[0-9a-f\-]{27}\}?$
```

### GameManifests.cs

```text
NotAGame  :62  [i]
    ^steamworks\b|^proton(?: |$)(?:\d|experimental|hotfix|next|easyanticheat|battleye)|^steam linux runtime\b|\bredistributables?$|\bsoundtrack\b|\bdedicated server$|\bost$|\bsdk$|\bartbook$|\bauthoring tools$
```
