# Behaviour: files, diary, packs, store, updates, uninstalling, fire, language

What the C# version does in `src/Nexus.Core/{Storage,Diary,Packs,Store,Updates,Uninstalling,Fire,Localization}`, so that a port can be checked against it.

- Source: commit `60b12d9`, branch `icons-uninstall` (version 1.3.0). Read only; nothing was built, run or tested for this document. Statements about what .NET itself does (marked **.NET**) come from knowledge of .NET, not from a measurement here; record them from the C# version before relying on an edge.
- `path:line` is relative to `src/Nexus.Core/`, unless it begins with `src/`, `tests/` or `tools/`. Tests are relative to `tests/Nexus.Tests/`, as `file:line name`.
- Tables between `BEGIN verbatim` and `END verbatim` were copied by a script, not retyped. Where such a table and the prose disagree, the table is right.
- Examples use invented names only.

Contents: 1 Rules for everything · 2 Files on disk · 3 Storage · 4 Diary · 5 Packs · 6 Store · 7 Updates · 8 Uninstalling · 9 Fire · 10 Localization · 11 Dependencies, leaves, order · 12 Open questions

---

## 1 Rules for everything

### 1.1 Text

| C# | Means | In Rust |
|---|---|---|
| `string.Length`, `text[..n]`, `Take` on characters | UTF-16 units. Limits here: 40, 60, 100, 128, 160, 200, 300, 4,000, 40,000 | `chars::length`; cut at a character boundary. C# can cut a pair in half, and the JSON writer then turns the half into U+FFFD. Rust text cannot hold a half; already accepted for the search in PARITY-CONTRACT.md |
| `StringComparison.Ordinal`, `==`, `Dictionary<string,…>` | Unit by unit, case matters | `==`; for **sorting** `chars::compare` |
| `OrdinalIgnoreCase` | Simple upper-casing one to one, no culture | `chars::same_ignoring_case` and relatives. Never `eq_ignore_ascii_case`: names are Arabic, German, Turkish |
| `ToLowerInvariant` | One character for one; "İ" stays, "Σ" is always "σ" | `chars::lower`, not `str::to_lowercase` |
| `CurrentCultureIgnoreCase` | **Culture-aware** (ICU, language of Windows): ignores zero-width characters, treats composed and decomposed letters as equal, sorts punctuation before digits before letters | See 1.3 |
| `string.IsNullOrWhiteSpace`, `Trim()` | Unicode white space | `chars::is_blank`, `str::trim` (same set) |
| `char.IsControl` | Category Cc only (U+0000–001F, 007F–009F) | `char::is_control` |
| `char.IsLetter(c)` on `string` | One unit; halves of a pair are no letters | `chars::is_letter` |

### 1.2 Regular expressions

`core/src/pattern.rs` (fancy-regex) has what is needed: look-around and back-references, which the plain `regex` crate refuses. Differences that remain:

- `$` in .NET also matches before a last `\n`; `\z` does not. The patterns below use `\z` where it matters (versions, digests, file names) and `$` on single lines or on trimmed text without control characters. In Rust use `\z` for all of them.
- `\d` is every Unicode decimal digit in both. Patterns that must be ASCII say `[0-9]`.
- `\w` in .NET is L, Mn, Nd, Pc; Rust adds Mc, Me, Nl and joiners. Only `Emphasis` in ReleaseNotes uses it.
- `IgnoreCase | CultureInvariant`: in Rust "ſ" also equals "s". All affected patterns are about ASCII texts.

### 1.3 Places where the culture of Windows decides

| Where | What | Consequence for a port |
|---|---|---|
| Store/StoreRanking.cs:14-18 | equals, starts with, contains | Ranks could differ for names with accents, joiners or `ß`. Ordinal without case agrees for all plain names |
| Packs/PackCollector.cs:27 | which collection has the name of the pack | as above |
| Uninstalling/UninstallPlanner.cs:438 | distinct and sorted names of companions | the order is visible |
| src/Nexus.Windows/Store/WingetStore.cs:126 | order of installed apps | outside these modules |
| ByteSize.cs:8-9 | `$"{x:0.0}"` uses `CurrentCulture`: "1,2 GB" on a German Windows, even in English | a quirk; see 12 |
| Localization/L.cs:28 | `CurrentUICulture` decides the language | needs the display language of Windows, not the region |

Dates people read use `L.Culture` (10.2). Dates in file names and logs use the invariant culture (Gregorian, ASCII digits); a port must not use the calendar of the region.

### 1.4 Time

`DateTimeOffset` is an instant plus an offset, in steps of 100 ns. `==`, `<` and record equality compare **the instant only**; `Day`, `TimeOfDay` and the JSON text use the offset. `core/src/model/moment.rs` covers this. Two gaps to know:

- **.NET** also reads times without an offset (taken as local), without seconds, and plain dates ("2026-01-02", midnight local). `Moment::parse` refuses them. NaRa never writes such a text, so this only matters for files edited by hand.
- `AddYears`/`AddMonths` clamp to the end of the month (29 February − 2 years = 28 February).

`LocalDateTime` uses the time zone of Windows **with the rules for that date**, so summer time matters in `DayOf` (4.3).

### 1.5 JSON as .NET writes and reads it

One context for all files: Storage/NexusJson.cs:31-44.

Writing:

1. Indented by 2 spaces, `": "` after names, line ends CRLF on Windows (`Environment.NewLine`), no line end after the last brace, UTF-8 without byte order mark. Empty lists `[]`, empty objects `{}`.
2. Property names in camelCase, in the order of declaration. Keys of dictionaries stay as they are.
3. A property that is null is left out. `false`, `0` and `[]` are written, except the five marked in 2.7 with "only when true".
4. Enums as their C# name (`"Dark"`). Flags as names joined with `", "` in ascending order (`"AppsFolder, StartMenu"`), all as `"All"`, nothing as `"None"`. A value with unknown bits is written as a number.
5. Escaped: everything outside printable ASCII as `\uXXXX` (upper-case hex, a pair as two), and `"` `&` `'` `+` `<` `>` `` ` `` as `\u0022` `\u0026` `\u0027` `\u002B` `\u003C` `\u003E` `\u0060`; `\\`, `\b`, `\t`, `\n`, `\f`, `\r` short. `/` is not escaped. Applies to dictionary keys as well (`exe:c:\\…`).
6. Times: `2026-01-02T03:04:05.67+03:00`; fraction only if there is one, without zeros at its end; `+00:00`, never `Z`.

The contract compares files after reading and allows another order of keys, so (1), (2), (5) are not required byte for byte. serde_json writes LF, no escapes for Arabic, and that is readable by C# as well.

Reading:

1. Names are compared **with** case. Unknown ones are ignored. No comments, no comma before `}`. Nesting up to 64. The same name twice: the last wins, but the repair path of DocumentStore and `ReadExport` use a node tree that refuses duplicates in the objects it touches (→ damaged).
2. Enum names are read without regard to case; numbers are accepted too, also undefined ones (the rules then replace them).
3. Integers must be integers: `3.0`, `"3"` and numbers out of range are errors.
4. A missing `required` property is an error. **A missing optional property becomes false, 0 or null, not the default of the record**, because the generated reader assigns every property (Library/DocumentStore.cs:259-262). So a list can be null after reading. Fields with another default are filled in before reading, but only at the top level of a document (3.2). Everything below needs a cleaning rule or tolerates null.
5. `null` for a list, text or object is accepted without complaint, `null` for a number or bool is an error.

In Rust: model the "as read" shape with `Option` for every optional field, then clean into the real type. `#[serde(default)]` alone is **more** forgiving than C# (nested defaults), which is allowed.

### 1.6 What ignores failures

`Log` never throws. A listener of `SettingsService.Changed` that fails is logged and skipped (Storage/SettingsService.cs:40-44); listeners of `PcDiary`, `PackLibrary`, `StoreQueue` and `UpdateMonitor` are called bare, so an exception reaches the caller.

---

## 2 Files on disk

### 2.1 Where

NexusPaths.cs:6-64, OwnName.cs. `Root` is, in this order: the constructor argument, else the environment variable `NEXUS_DATA`; if that is not blank, `ShortcutArchive` = `Root\Desktop shortcuts`. Otherwise:

- `Root` = `%LocalAppData%\NaRa`, or `…\NEXUS` when *NaRa* is not ours and *NEXUS* is. A folder is ours with at least **2** of `library.json`, `catalog.json`, `scan-cache.json`, `logs\nexus.log` in it.
- `ShortcutArchive` = `Documents\NaRa\Desktop shortcuts`, with the same choice, needing **1** of `Desktop shortcuts`, `Removed apps`.
- Neither folder ours → the new name.

| File | Kind | Written by |
|---|---|---|
| `settings.json` `library.json` `packs.json` `diary.json` | DocumentStore (3.2) | their services |
| `catalog.json` `scan-cache.json` | JsonFile (3.1) | CatalogService |
| `X.json.tmp` | being written | 3.1 |
| `X.json.bak` | the version before | 3.1 |
| `X.json.damaged` `.unread` `.v{n}` `.vunknown` | evidence, 3.2 | DocumentStore, JsonFile |
| `backups\nexus-yyyy-MM-dd.json` | export format, 14 kept | 3.4 |
| `backups\nexus-before-import-yyyy-MM-dd-HHmmss-fff.json` | export format, 5 kept | 3.4 |
| `updates\release.json`, `updates\NaRa-Setup-x.y.z.exe` (`.part`) | 7 | UpdateService |
| `logs\nexus.log`, `logs\nexus.old.log` | text | Log |
| `icons\` | another document | icons |
| `Documents\NaRa\Removed apps\{app} yyyy-MM-dd HHmm[ (n)]\NN name.reg` | 2.12 | Nexus.Windows |
| `*.narapack`, `NaRa yyyy-MM-dd.json` | where the user says | 5.3, 3.4 |

`EnsureCreated` makes Root, icons, logs, backups; `updates` is made when needed.

The contract forbids sharing: the Rust version needs its **own** folder name, and must neither fall back to `NaRa`/`NEXUS` nor write there.

Tests: Core/OwnNameTests.cs:18 `Both_names_are_its_own`, :21 `A_foreign_Nexus_exe_is_not_its_own`, :32 `A_new_user_gets_a_folder_with_the_new_name`, :35 `Whoever_used_NEXUS_keeps_that_folder`, :45 `The_new_folder_wins_once_it_is_in_use`, :53 `Another_program_called_Nexus_is_left_alone`.

### 2.2 Log

Log.cs. Before each line: file larger than 512 KiB → moved over `nexus.old.log`; if that fails the line is dropped. Line: `yyyy-MM-dd HH:mm:ss.fff LVL [thread] message`, then ` | ` and the exception if there is one. `LVL` is `INF`, `WRN`, `ERR`. Test: Core/LogTests.cs:11.

### 2.3 settings.json, schema 1

<!-- BEGIN verbatim -->
`Model/Settings.cs:3-84`

```csharp
/// <summary>System is the language Windows has, if NaRa speaks it.</summary>
public enum UiLanguage { System, English, Arabic }
public enum ThemeMode { Dark, Light, System }
public enum BackdropMode { Mica, Acrylic, Solid }
public enum IconScale { Small, Medium, Large }
public enum LibraryLayout { Grid, List }
public enum ClickMode { Single, Double }
public enum SortMode { Custom, Name, MostUsed, RecentlyUsed, RecentlyInstalled }
public enum HotkeyAction { QuickSearch, Dashboard }
public enum DesktopMode { Supplement, Replace }

/// <summary>Physical pixels, virtual-screen coordinates.</summary>
public sealed record WindowPlacement(int X, int Y, int Width, int Height, bool Maximized, string? Monitor, int Dpi);

/// <summary>settings.json. Immutable; change it through ISettingsService.Update(s => s with { … }).</summary>
public sealed record NexusSettings
{
    public const int CurrentSchema = 1;
    public int Schema { get; init; } = CurrentSchema;

    // Appearance
    public UiLanguage Language { get; init; } = UiLanguage.System;
    public ThemeMode Theme { get; init; } = ThemeMode.Dark;
    /// <summary>"system" or #RRGGBB.</summary>
    public string Accent { get; init; } = "#5B8CFF";
    /// <summary>#RRGGBB, or null for the colour of the theme.</summary>
    public string? SidebarColor { get; init; }
    public string? HeadingColor { get; init; }
    public BackdropMode Backdrop { get; init; } = BackdropMode.Mica;
    public bool Animations { get; init; } = true;
    public IconScale IconScale { get; init; } = IconScale.Medium;
    public LibraryLayout Layout { get; init; } = LibraryLayout.Grid;
    public SortMode Sort { get; init; } = SortMode.Name;
    /// <summary>Parts of the window that the user doesn't want to see, see <see cref="ShownParts"/>. Everything else is shown, also what later versions add.</summary>
    public IReadOnlyList<string> HiddenParts { get; init; } = [];
    /// <summary>The flame in the window follows how hard the PC works.</summary>
    public bool FlameFollowsPc { get; init; } = true;
    /// <summary>A small flame on the desktop as well.</summary>
    public bool FlameOnDesktop { get; init; }

    // Behaviour
    public ClickMode GridClick { get; init; } = ClickMode.Double;
    public bool HotkeyEnabled { get; init; } = true;
    public string Hotkey { get; init; } = "Alt+Space";
    public HotkeyAction HotkeyAction { get; init; } = HotkeyAction.QuickSearch;
    public bool StartWithWindows { get; init; }
    public bool StartMinimized { get; init; } = true;
    public bool CloseToTray { get; init; } = true;
    public bool MinimizeToTray { get; init; } = true;
    public bool HideAfterLaunch { get; init; }
    public DesktopMode DesktopMode { get; init; } = DesktopMode.Supplement;

    // Discovery
    public bool WatchForChanges { get; init; } = true;
    /// <summary>0 turns the periodic safety-net rescan off.</summary>
    public int RescanMinutes { get; init; } = 60;
    public AppSources Sources { get; init; } = AppSources.All;
    public IReadOnlyList<string> ExtraFolders { get; init; } = [];
    public bool ShowHelpers { get; init; }
    public bool ShowSystemTools { get; init; } = true;
    public bool NotifyNewApps { get; init; } = true;

    // Updates
    public bool UpdateCheck { get; init; } = true;

    // State
    /// <summary>Where the flame on the desktop was put, in pixels of the whole desktop.</summary>
    public FlameSpot? FlameSpot { get; init; }
    public WindowPlacement? Placement { get; init; }
    public bool FirstRunDone { get; init; }
    /// <summary>The last time GitHub answered.</summary>
    public DateTimeOffset? LastUpdateCheck { get; init; }
    /// <summary>The version the tray told about, so that it does so once.</summary>
    public string? AnnouncedUpdate { get; init; }

    public bool Shows(string part) => !HiddenParts.Contains(part, StringComparer.OrdinalIgnoreCase);

    /// <summary>For comparing: what NaRa notes down for itself changes nothing the user sees.</summary>
    public NexusSettings WithoutNotes() => this with { Placement = null, FlameSpot = null, LastUpdateCheck = null, AnnouncedUpdate = null };
}

public sealed record FlameSpot(int X, int Y);
```
<!-- END verbatim -->

Cleaning: 3.3. `HiddenParts` holds codes such as `section:…`, `home:…`, `row:…`, `collection:…`, `category:…`; unknown ones are kept. `WithoutNotes` tells listeners whether anything visible changed.

### 2.4 library.json, schema 1

<!-- BEGIN verbatim -->
`Model/UserData.cs:3-70`

```csharp
/// <summary>What the user decided about one app. Survives uninstall/reinstall of the app.</summary>
public sealed record AppUserData
{
    public static readonly AppUserData Default = new();

    public bool Favorite { get; init; }
    public bool Hidden { get; init; }
    /// <summary>"Remove from launcher": gone everywhere until restored from Settings.</summary>
    public bool Removed { get; init; }
    public string? Name { get; init; }
    public string? CategoryId { get; init; }
    public string? IconPath { get; init; }
    /// <summary>#RRGGBB for its name; null for the colour of the theme.</summary>
    public string? NameColor { get; init; }
    public string? Target { get; init; }
    public string? Arguments { get; init; }
    public string? WorkingDirectory { get; init; }
    public bool AlwaysAdmin { get; init; }
    public int LaunchCount { get; init; }
    public DateTimeOffset? LastLaunched { get; init; }
    /// <summary>Newest first, capped; feeds the "frequently used" ranking.</summary>
    public IReadOnlyList<DateTimeOffset> RecentLaunches { get; init; } = [];
    /// <summary>Copy of the entry's identity keys, so data re-attaches if the catalog is rebuilt with other ids.</summary>
    public IReadOnlyList<string> Keys { get; init; } = [];
    /// <summary>Last known name, for lists that mention apps that are no longer installed.</summary>
    public string? LastKnownName { get; init; }
}

/// <summary>The fields the "Edit details" dialog can change. Null or empty means "use the discovered value".</summary>
public sealed record AppEdits(string? Name, string? CategoryId, string? IconPath, string? Target, string? Arguments, string? WorkingDirectory, bool AlwaysAdmin);

public sealed record AppCollection
{
    public required string Id { get; init; }
    public required string Name { get; init; }
    public string Glyph { get; init; } = "\uE8B7";
    /// <summary>#RRGGBB</summary>
    public string Color { get; init; } = "#7C8CFF";
    public IReadOnlyList<string> AppIds { get; init; } = [];
}

public sealed record ManualApp
{
    public required string Id { get; init; }
    public required string Name { get; init; }
    /// <summary>Path of an .exe/.lnk/.bat/any file, or a URI.</summary>
    public required string Target { get; init; }
    public string? Arguments { get; init; }
    public string? WorkingDirectory { get; init; }
    public DateTimeOffset AddedAt { get; init; }
}

/// <summary>A desktop shortcut that "Tidy desktop" moved away, with what is needed to put it back.</summary>
public sealed record ArchivedShortcut(string OriginalPath, string ArchivedPath, DateTimeOffset MovedAt);

/// <summary>library.json: the only file whose loss would hurt. Immutable; replaced as a whole on each change.</summary>
public sealed record LibraryData
{
    public const int CurrentSchema = 1;
    public int Schema { get; init; } = CurrentSchema;
    public IReadOnlyDictionary<string, AppUserData> Apps { get; init; } = new Dictionary<string, AppUserData>();
    public IReadOnlyList<string> FavoriteOrder { get; init; } = [];
    public IReadOnlyList<string> CustomOrder { get; init; } = [];
    public IReadOnlyList<AppCollection> Collections { get; init; } = [];
    public IReadOnlyList<CategoryInfo> CustomCategories { get; init; } = [];
    public IReadOnlyList<ManualApp> ManualApps { get; init; } = [];
    public IReadOnlyList<ArchivedShortcut> ArchivedShortcuts { get; init; } = [];
}
```
<!-- END verbatim -->

`categoryInfo` = `{ id, name, glyph, builtIn }`. Ids: `col_`, `cat_`, `man_` + 12 hex characters. Read by DocumentStore with one-value repair, then cleaned by Library/LibraryRules.cs:77-151 (described with the library; needed here because import runs through it). Its two small helpers are used all over these modules:

- `Blank` (:12-18): trim, trim U+200B U+200C U+200D U+200E U+200F U+FEFF, trim; empty → null.
- `HexColor` (:21-28): trim; `#` and exactly 6 ASCII hex digits → upper case; else null.

### 2.5 catalog.json, schema 1

`{ schema, lastScan, entries: [AppEntry] }`, a cache that can be made again. JsonFile. Used only if schema is 1, there is at least one entry and no id twice (Discovery/CatalogService.cs:42-49); otherwise the program starts without one. Written after a scan only when the entries changed (:154-157), so `lastScan` in the file can be old. Failure to write is logged.

<!-- BEGIN verbatim -->
`Model/Apps.cs:5-116`

```csharp
[Flags]
public enum AppSources
{
    None = 0,
    AppsFolder = 1,       // shell:AppsFolder: Store/UWP apps and every registered Start entry
    StartMenu = 2,        // .lnk/.url files of both Start Menu folders
    Desktop = 4,          // .lnk/.url/.exe/.bat of both desktops, plus the NaRa shortcut archive
    Registry = 8,         // Uninstall keys (HKLM 64/32-bit, HKCU)
    AppPaths = 16,        // App Paths keys
    ProgramFolders = 32,  // shallow look at Program Files, Program Files (x86), AppData, extra folders
    Games = 64,           // Steam / Epic library manifests
    Manual = 128,         // added by the user
    All = AppsFolder | StartMenu | Desktop | Registry | AppPaths | ProgramFolders | Games | Manual,
}

public enum EntryKind
{
    App,
    Game,
    SystemTool,
    // Kinds below are "helpers": kept in the catalog but not shown unless the user asks for them.
    WebLink,
    Document,
    Uninstaller,
    Helper,
}

/// <summary>One raw finding of one source, before merging.</summary>
public sealed record AppCandidate
{
    /// <summary>Exactly one flag.</summary>
    public required AppSources Source { get; init; }
    public required string Name { get; init; }
    /// <summary>Null only when <see cref="EnrichOnly"/> is true.</summary>
    public LaunchSpec? Launch { get; init; }
    public EntryKind Kind { get; init; } = EntryKind.App;
    /// <summary>Short human reason when Kind is a helper, e.g. "Uninstaller", "Web link".</summary>
    public string? KindReason { get; init; }

    /// <summary>Where it was found: .lnk path, registry key path, manifest path.</summary>
    public string? OriginPath { get; init; }
    /// <summary>Resolved full path of the program that ends up running, when there is one.</summary>
    public string? TargetPath { get; init; }
    public string? Arguments { get; init; }
    public string? WorkingDirectory { get; init; }
    public string? Aumid { get; init; }
    public string? PackageFamilyName { get; init; }
    public string? Publisher { get; init; }
    public string? Version { get; init; }
    public string? Description { get; init; }
    public string? InstallLocation { get; init; }
    public string? IconPath { get; init; }
    public int IconIndex { get; init; }
    public DateTimeOffset? InstalledAt { get; init; }

    /// <summary>Registry only: the program and arguments that remove this app, in the form of an "exe:" identity key.</summary>
    public string? UninstallKey { get; init; }

    /// <summary>Only adds metadata to an entry another source found; never creates an entry by itself.</summary>
    public bool EnrichOnly { get; init; }

    /// <summary>The file was in use or only in the cloud, so this is just its name. An earlier result for it is better.</summary>
    [JsonIgnore]
    public bool IsUnread { get; init; }
}

/// <summary>One application after merging all candidates that describe it.</summary>
public sealed record AppEntry
{
    /// <summary>Stable across rescans, app updates and reinstalls. User data hangs off it.</summary>
    public required string Id { get; init; }
    public required string Name { get; init; }
    public required LaunchSpec Launch { get; init; }
    public EntryKind Kind { get; init; } = EntryKind.App;
    public string? KindReason { get; init; }
    public string? TargetPath { get; init; }
    public string? Arguments { get; init; }
    public string? WorkingDirectory { get; init; }
    public string? Aumid { get; init; }
    public string? PackageFamilyName { get; init; }
    public string? Publisher { get; init; }
    public string? Version { get; init; }
    public string? Description { get; init; }
    public string? InstallLocation { get; init; }
    public string? IconPath { get; init; }
    public int IconIndex { get; init; }
    /// <summary>A built-in category id, see <see cref="BuiltInCategories"/>.</summary>
    public string AutoCategory { get; init; } = BuiltInCategories.Other;
    /// <summary>Identity keys ("aumid:…", "exe:…", "lnk:…"); any overlap means "same app" on the next scan.</summary>
    public IReadOnlyList<string> Keys { get; init; } = [];
    public IReadOnlyList<string> OriginPaths { get; init; } = [];
    public AppSources Sources { get; init; }
    public DateTimeOffset FirstSeen { get; init; }
    public DateTimeOffset? InstalledAt { get; init; }

    [JsonIgnore]
    public bool IsPackaged => PackageFamilyName is not null;

    [JsonIgnore]
    public bool IsHelper => Kind >= EntryKind.WebLink;
}

/// <summary>Rebuildable cache of everything discovered. Never holds user choices.</summary>
public sealed record Catalog
{
    public const int CurrentSchema = 1;
    public int Schema { get; init; } = CurrentSchema;
    public DateTimeOffset LastScan { get; init; }
    public IReadOnlyList<AppEntry> Entries { get; init; } = [];

    public static readonly Catalog Empty = new();
}
```
<!-- END verbatim -->

`launch` = `{ kind: "ShellItem" | "AppsFolder" | "Uri", target, arguments?, workingDirectory? }`. `isPackaged`, `isHelper`, `isUnread` are not in the file. `kind` below `WebLink` is shown, from `WebLink` on it is a helper.

### 2.6 scan-cache.json, schema 1

`{ schema, snapshots: [ { source, fingerprint?, candidates: [AppCandidate] } ] }`, ordered by the number of the source (Storage/NexusJson.cs:9-17). JsonFile. Another schema → ignored. First snapshot of a source wins. Written when a snapshot changed, for all sources known, also those switched off (CatalogService.cs:147-151). `fingerprint` begins with a stamp of the build, so a new build trusts no old result (Discovery/SourceRunner.cs:127-129); after a failure it is missing and the source is read again.

Quirk: schema 1 without `snapshots` gives a null list and the scan throws, every time, until the file is gone. Only a file edited by hand can be like that. A port should treat it as "no cache".

### 2.7 diary.json, schema 1

```
schema        1
since?        from here on NaRa watched itself; missing until the first scan
lastScan      time of the last scan (0001-01-01T00:00:00+00:00 before)
sources       flags the known apps come from
folders       extra folders of the last scan
reader        version of NaRa that did the last scan, ""
entries[]     newest first
  when, dayOnly (only when true), after?, kind, appId?, name, publisher?, fromVersion?, toVersion?, byNaRa (only when true)
apps[]        what the next scan is compared with
  id, name, publisher?, version?, packageFamily?, sources, proof?, disk?, new?, came?, missing?, after?, unlisted?, isRemoved (only when true)
startup[]?    missing until read once
  key, name, appId?, path?, isOn (only when true), changed?, after?
```

`kind`: `Added` `Updated` `Removed` `StartsWithWindows` `NoLongerStarts`. "Only when true": Diary/DiaryData.cs:14, 29, 57, 69. Required: when, kind, name; id, name; key, name. An entry lacking one is dropped alone by the repair (3.2). Cleaning after reading: 4.4.

### 2.8 packs.json, schema 1

`{ schema, packs: [ { id, name, description, glyph, color, apps: [ { id, name } ] } ] }`. `id` of an app is `StoreId` in C# (Packs/Pack.cs:6). Every field may be missing; cleaning 5.1, 5.2.

### 2.9 .narapack

`{ format: "nara-pack", version: 1, name, description, glyph, color, apps: [ { id, name } ] }`, no id of the pack. Written with `JsonFile.Export`. Reading: 5.3.

### 2.10 Export and backup

`{ format: "nexus-export", schema: 1, exportedAt, settings: {…2.3}, library: {…2.4}, packs: […]? }`. The name of the format stays "nexus". Reading: 3.4.

### 2.11 nara.fire

| Bytes | |
|---|---|
| 0 | version, 1 |
| 1 | strengths, 1–8 (real file: 2) |
| 2 | frames per strength, 1–120 (48) |
| 3 | side in points, 4–256 (80) |
| 4… | one zlib stream (RFC 1950): 256 × R,G,B, then strengths × frames × side × side bytes, rows from top to bottom |

Each heat byte is the difference (wrapping, mod 256) to `(left + above) / 2` of the **decoded** neighbours in the same frame, integer division, 0 outside. What follows is ignored. The real file is `src/Nexus.App/Assets/nara.fire`: 192,086 bytes, 615,168 unpacked (= 768 + 2·48·80·80), SHA-256 of the unpacked bytes `1318630ad90725c4f4387e4816005eb7e033a7248dad9f89a43a5fabd7121f3a`. Made by `tools/make-fire.cs:126-145`; the asset can be copied as it is.

### 2.12 .reg files

UTF-16 LE with byte order mark, CRLF. Text from Uninstalling/RegFile.cs, written by `src/Nexus.Windows/Uninstalling/RegistryRemover.cs`:

- One value (:61-66): `RegFile.Value`; a value that is no text → not saved, so not removed.
- A whole key (:69-73): `reg.exe export <key> <file> /y /reg:64`, 30 s, exit code 0.
- Then the file is read again and has to contain `[key path]`, else it does not count as saved (:75-77). Nothing is removed that was not saved.
- Name: `{NN} {FileName(last part of the key, or name of the value)}.reg`, counted from 01. `FileName` (:142-146): characters below space and `\/:*?"<>|` → `_`, trim spaces and dots, empty → `app`, longer than 60 → cut and trimmed.
- Keys of the whole PC go together through `removal.tmp.reg` (`RegFile.Removal`), which is kept open against writing, read once more and compared, imported by an elevated `reg.exe import "…" /reg:64` (60 s), and deleted (:103-140). Error 1223 = the user said no.

---

## 3 Storage

### 3.1 JsonFile — crash-safe files (Storage/JsonFile.cs, 82 lines)

`Load(path, type) → value | null` · `Save(path, value)` throws · `Export(path, value)` throws.

**Load** (:12-24, 60-81). Read main; if there is a value, done. Else read `path.bak`. If main was *damaged*: warn, copy main over `path.damaged` (failure ignored). Return the backup or null.

| Reading gives | damaged |
|---|---|
| no file | no |
| JsonException, NotSupportedException, the literal `null` | yes |
| IOException, UnauthorizedAccessException | no; warned |

Opened for others to read, write and delete. A byte order mark is accepted. One bad value costs the whole file: only for caches.

**Save** (:26-37). Make the folder; write `path.tmp` (created anew, nobody else may open it); flush **to disk**; if `path` exists `File.Replace(tmp, path, path.bak, ignoreMetadataErrors)`, else move. Rust: `ReplaceFileW` with `REPLACEFILE_IGNORE_MERGE_ERRORS`; `std::fs::rename` alone makes no `.bak` and loses the attributes of the old file. `File::sync_all` for the flush.

**Export** (:40-58). Folder of the full path made; `path.{32 hex}.tmp` with "must not exist"; write, flush to disk, move over. On any failure delete the temp (failure warned) and pass the error on. No `.bak`.

Tests: through Core/SettingsServiceTests.cs, Core/BackupServiceTests.cs:75 `Exporting_leaves_only_the_file_and_can_overwrite`, Discovery/CatalogServiceTests.cs:249 `Damaged_caches_are_ignored`.

### 3.2 DocumentStore — a document in memory, saved shortly after it changes (Library/DocumentStore.cs, 354 lines; outside the eight folders, but settings, library, packs and diary stand on it)

`new(path, type, defaults, schema)` · `Load() → T?` · `Save(value)` never throws · `Flush()` · `Dispose()`.

**Saving**

1. `Save` keeps the newest value and (re)starts a timer: due after `clamp(2000 − ms since the first unsaved change, 0, 400)`. So 400 ms after the last change, at most 2 s after the first.
2. `Flush` and `Dispose` write now, on the calling thread. `Save` after `Dispose` writes at once.
3. Writers run one after the other; the value is taken under a second lock that is never held during disk access. Nothing pending → nothing is written.
4. If main could not be read because it was locked, it is first **copied** to `path.unread`, once.
5. `JsonFile.Save`, up to 4 attempts, waiting 25, 50, 75 ms after IOException or UnauthorizedAccessException.
6. Failed: warn, and keep the value pending unless a newer one came. No new timer; but the start of the 2 s stays, so the next `Save` is due at once. `Flush` tries again too.

**Loading** (:42-54)

1. Read the bytes of main: up to 5 attempts 40 ms apart on IOException/UnauthorizedAccessException; then "locked", warn, treated as missing.
2. `Read(bytes)`; usable → done. Not usable → main is **moved** to `path.damaged` (so that the next save does not push it into `.bak`).
3. `path.bak` the same way (a locked one is just missing). Usable → warned, returned. Else null, and the service uses its defaults.
4. A missing main with a `.bak` present is restored from it as well.

**Read** (:163-196)

1. Drop a UTF-8 byte order mark. Parse; error → unusable. Root not an object → unusable.
2. `schema` as a 64-bit integer, or "unknown" when missing, no number or no integer. Differs from the expected → copy the file to `path.v{n}` / `path.vunknown` (path of **main**, also when the backup is read), warn, go on.
3. Every property whose default is not null is present **and** it can be read as a whole → done.
4. Else repair.

**Repair** (:198-228): on a tree of nodes, at most 500 rounds: fill in missing top-level properties with their defaults; read; on an error with a path remove the node there and go round again. If something was dropped: copy the file to `path.damaged` (copy, not move), warn with the paths. No path, path is the root, or 500 reached → unusable.

**Path** (:280-354): `$.name`, `['any name']`, `[3]`. A name in quotes ends at the first `']` that is followed by the end, `.` or `[`, because quotes inside are not escaped. If the exact node does not exist, the closest existing one above it is removed: a missing required property removes its object; a bad number removes just the number, and then it is missing.

There are no migrations: only schema 1 was ever written. "Fill with defaults" is the way new settings arrive.

*Rust*: `serde_path_to_error` gives a path as segments, so the quoting problem disappears; `serde_json::Value` + a loop. Beware: serde reports a **missing field** at the object, .NET as well (`$.collections[0]`), so removing it matches. Unknown enum names are errors at the value in both.

Tests: Core/SettingsServiceTests.cs :34 `Saves_on_its_own_a_moment_after_the_last_change`, :45 `Constant_changes_cannot_postpone_saving_forever`, :156 `A_value_of_the_wrong_type_or_an_unknown_name_costs_only_itself`, :208 `A_truncated_file_is_restored_from_the_backup`, :223 `A_file_of_a_newer_version_is_kept_and_understood_as_far_as_possible`, :239 `Settings_added_since_the_file_was_written_get_their_default`, :252 `A_file_without_a_schema_is_kept_too`, :261 `A_byte_order_mark_is_not_damage`, :270 `A_failed_save_is_retried_with_the_next_change`, :288 `A_file_that_cannot_be_read_at_start_is_set_aside_before_it_is_replaced`, :300 `A_change_after_dispose_is_still_saved`. Core/LibraryServiceTests.cs: `One_unreadable_value_does_not_cost_the_library`, `A_truncated_library_comes_back_from_the_backup`, `Two_damaged_files_mean_an_empty_library_and_the_evidence_is_kept`, `A_newer_library_is_kept_aside`, `Saving_while_changing_never_leaves_a_broken_file`.

### 3.3 SettingsService (Storage/SettingsService.cs, 117 lines)

`Current` · `Update(change)` · `Changed(sender, settings)` · `Flush` · `Dispose`. Nothing is written until something changes.

**Update** (:25-45): under a lock `after = Sanitize(change(before), before)`; equal to before → no save, no event; else kept and given to the store. Then, outside the lock and on the calling thread, each listener gets **the newest settings at that moment**, not those of this call. A failing listener is logged.

**Sanitize(s, fallback)** (:57-79). `fallback` is the defaults when loading, the settings before when updating. All values are cleaned each time:

| Property | Rule |
|---|---|
| schema | 1 |
| language, theme, backdrop, iconScale, layout, sort, gridClick, hotkeyAction, desktopMode | defined value, else fallback |
| accent | trimmed; "system" in any case → `system`; else HexColor; else fallback |
| sidebarColor, headingColor | HexColor, else null |
| hotkey | `HotkeyGesture.TryParse` → canonical text, else fallback |
| rescanMinutes | < 0 → fallback; at most 10,080 |
| sources | `None` stays; else `& All` if a known bit is left; else fallback |
| extraFolders | null → empty; the same list object as in fallback → as it is; else blank ones dropped, trimmed, distinct ignoring case (first wins), copied |
| hiddenParts | as extraFolders, but also drops texts longer than 200 (measured **before** trimming), and only the first 1000 |
| placement | null if width or height ≤ 0 or > 100,000, or \|x\| or \|y\| > 100,000; dpi ≤ 0 → 96 |
| announcedUpdate | `ReleaseFeed.ParseVersion` → `x.y.z`, else null |
| all others | as they are |

Quirk: `placement` that is unusable becomes null and does not fall back.

**Equal** (:82-83): lists by content **with** case and order, everything else by value (times by instant).

**HotkeyGesture** (Model/HotkeyGesture.cs, needed here): split at `+`, trimmed, empty parts dropped; `alt`, `ctrl`/`control`, `shift`, `win`/`windows` in any case; exactly one key: a name of the table (:9-16), one ASCII letter or digit, or F1–F24. Valid with at least one of Ctrl, Alt, Win, or a bare F key (Shift may be added). Text: `Win+Ctrl+Alt+Shift+Key` in that order. `+` cannot be a key.

Tests: Core/SettingsServiceTests.cs :15 `Starts_with_defaults_and_writes_nothing_by_itself`, :22 `Changes_survive_a_restart`, :58 `Hidden_parts_are_kept_and_a_broken_list_does_no_harm`, :78 `Changed_is_raised_once_on_the_calling_thread_and_not_for_equal_settings`, :94 `A_listener_may_update_again_and_nobody_ends_up_with_old_settings`, :105 `A_failing_listener_does_not_stop_the_others_or_the_caller`, :116 `Parallel_updates_lose_nothing`, :131 `Unusable_values_become_defaults_and_the_rest_is_kept`, :174 `Accent_is_normalised`, :186 `Label_colors_are_a_color_or_left_to_the_theme`, :194 `A_bad_update_keeps_the_previous_value_rather_than_the_default`; HotkeyGestureTests.cs; Updates/UpdateMonitorTests.cs:215 `Notes_are_told_apart_from_settings_and_cleaned`, :229 `Settings_of_an_older_version_or_with_odd_notes_are_read`.

### 3.4 BackupService — export, import, daily backups (Storage/BackupService.cs, 262 lines)

`Export(path)` throws · `Review(path) → [ImportedCommand(appId?, name, command, asAdmin)]` · `Import(path)` · `BackupIfDue()` never throws · `ListBackups() → [(path, when)]`. Constants: 14 daily and 5 safety backups kept, import up to 64 MiB, texts of the review up to 300.

**Export** writes everything, also placement, flame spot and update notes; they are left out on import instead. A blank path → ArgumentException.

**Reading an export** (:148-228), before anything changes. In this order:

1. Larger than 64 MiB → *not an export*. Missing file → FileNotFoundException, other IO errors pass through.
2. Byte order mark dropped, parse. Error → *damaged* if the first 256 bytes contain `"nexus-export"` with its quotes, else *not an export*.
3. Root an object with text `format` = `nexus-export` (case matters), else *not an export*.
4. `schema` of the root: a 32-bit integer ≥ 1, else *damaged*; > 1 → *too new*.
5. `settings` and `library` are objects and `library.apps` is an object, else *damaged* (an export that lost its contents must not mean "delete everything").
6. `schema` of settings, then of library, as in 4.
7. Missing top-level properties of settings and library filled with defaults; then read strictly: any wrong type anywhere → *damaged*. No repair here.
8. Complete: extraFolders not null; every app has an id that is not blank, a value, launchCount ≥ 0, keys not blank (missing list allowed); favoriteOrder and customOrder present without blanks; collections: id, name, appIds not blank (missing list allowed); customCategories: id, name; manualApps: id, name, target; archivedShortcuts: both paths. Else *damaged*.

All three are `InvalidDataException` with a text for the user: "This file is not a NaRa export." · "This NaRa export is damaged and cannot be imported. Nothing was changed." · "This export was made by a newer version of NaRa. Update NaRa and try again."

**Import** (:38-67), under the lock:

1. Safety backup of now (local time). Fails → the import fails, nothing changed.
2. Keep the 5 newest safety backups.
3. Library first, replaced as a whole (its cleaning applies), with the archived shortcuts of **this** PC followed by those of the file that are not known here (archivedPath ignoring case), end in `.lnk`, `.url` or `.appref-ms`, are not on a server, and exist. The order of those tests matters: the server is never asked.
4. Settings of the file, except: placement, flameSpot, lastUpdateCheck, announcedUpdate of here; firstRunDone = here **or** file; updateCheck = here **and** file.
5. Packs replaced only if the file has any `packs`.
6. Flush all three.

**Review** (:69-109): what the import would start or contact that is not already so here. In this order:

1. For each app of the file, in the order of the file: name = lastKnownName, else name, else id. If target, arguments or workingDirectory is set or alwaysAdmin: listed when the four differ from those here. Then, if iconPath differs from here and is on a server: listed as well (showing it would sign in there).
2. Manual apps whose (target, arguments, workingDirectory) is not here, compared exactly.
3. Extra folders not here (ignoring case), as "Folder to search".

Text of a command: parts joined by one space: target or "(its own program)", arguments, "(in {0})" with the folder. Made one line: characters of category Format removed (per UTF-16 unit), any white space → one space, trimmed, over 300 → cut + "…". In Arabic U+200E is put in front.

*On a server* (Discovery/PathProbe.cs:33): longer than 1, first character `\` or `/`, second `\`, `/` or `?`.

**BackupIfDue** (:111-127): `nexus-{today}.json` exists → nothing. Else write, keep 14. Every exception is logged only. Called by the app 30 s after the start and then every 6 h.

**ListBackups** (:129-142): both kinds; `When` is the time in the name; if that has no time of day and the file was last written on that same day, the time it was written. Newest first, then by path ordinally descending.

**Names** (:252-261): only files whose whole name without the extension parses as prefix + exact format in the invariant culture; so nothing else in the folder is listed or deleted. Deleting old ones: failure warned.

Tests: Core/BackupServiceTests.cs :45 `Everything_travels_except_the_window_position`, :85 `Shortcuts_archived_on_this_pc_stay_known`, :100 `An_import_shows_what_it_would_start_before_it_changes_anything`, :128 `An_import_cannot_name_a_document_as_an_archived_shortcut`, :139 `An_export_from_before_a_setting_existed_leaves_that_setting_at_its_default`, :171 `A_bad_file_changes_nothing` (17 files, :150-168), :189 `A_missing_file_is_reported_as_missing`, :193 `One_backup_per_day_and_fourteen_in_total`, :217 `Todays_backup_is_not_overwritten`, :228 `A_backup_that_cannot_be_written_is_not_the_callers_problem`, :240 `Safety_backups_do_not_pile_up`; Core/PackTests.cs:124 `Packs_travel_with_an_export_and_older_exports_leave_them_alone`; Updates/UpdateMonitorTests.cs:243 `Import_keeps_the_notes_of_this_pc`.

---

## 4 Diary

What was added, updated and removed on the PC, and what starts with Windows. Guiding rule: rather nothing than something untrue.

### 4.1 AppVersions (Diary/AppVersions.cs, 33 lines) — a leaf

`Main(v)`: the text before the first `+`, `""` for null.

- **Differ(a, b)**: all runs of `[0-9]+` in `Main`, zeros at the front of each cut off, then empty ones at the end dropped while more than one is left ("2.1.0.0" → 2, 1). True only if both have at least one run and the lists differ. Everything else is "the same", also "beta" against "2.1". `1.3-beta1` and `1.3-beta2` differ.
- **Show(v)**: `Main`, trimmed of space, `"` and `'` (only those); a leading `v`/`V` before an ASCII digit cut off; null if nothing but `0` and `.` is left (also for an empty text); over 40 units cut + "…".

Runs of digits are kept as text, so there is no overflow. "0" alone gives one empty run, which still counts as a number.

Tests: Core/DiaryTests.cs:562 `Versions_are_compared_by_their_numbers`, :570 `Versions_are_shown_without_ornaments`.

### 4.2 DiaryData (Diary/DiaryData.cs, 126 lines)

The records of 2.7 and the input of one comparison, `DiaryScan`:

| Field | Meaning, and what the app puts in (src/Nexus.App/Services/DiaryKeeper.cs:14-44) |
|---|---|
| Now | time |
| Apps | all catalog entries |
| Enabled | sources of the settings + Manual |
| Sources | those that answered: no error, and for AppsFolder at least one app (there are always Store apps) |
| Folders, Reader | extra folders; version of NaRa |
| Startup | `StartupProgram(key, name, path?, arguments?, isAllowed)`, null if unreadable |
| Paths.Check | `Exists`, `Missing` (drive is there, file is not), `Away` (no drive, network) |
| CreatedAt(path) | creation time of file or folder, null if unknown or not after the year 1990 |
| DiskOf(path) | what tells disks apart; null for the one with Windows and when unknown |
| WatchingSince | told about every change since then, or null |
| Describe(path) | what a program calls itself |
| IsOwnWork(name, kind) | NaRa did it within the last hour (4.4) |

`DiaryEntry.Day`: for `dayOnly` the date in the offset of `when` (a day stays that day in another time zone), else the local date.

### 4.3 DiaryRules (Diary/DiaryRules.cs, 405 lines)

`Compare(before, scan) → after`, pure. `IsWaiting(data) → bool`. Constants: Settle 50 s, Return 1 h, LongPause 12 h, Pause 3 h, 2 years and 3000 entries kept.

**Words**

- *Listed* (:34-36): kind App or Game; a source other than Manual; not NaRa itself (`LibraryQuery.IsNexus`: target is the running program, or named NaRa.exe/NEXUS.exe with publisher "NaMoha"); and packaged, or its place (target, else install folder, else listing) is known and not in the Windows folder.
- *Listing* (:53): the first origin path with extension `.acf`, `.item` or `.appref-ms`.
- *Proof* (:42-51), the thing that disappears with the app; first that applies: packaged → none; listing; no target → install folder (or none); file name `update.exe` (any case) → none; has arguments and an install folder that the target is **not** under → that folder; the target.
- *DayOf(t)* (:55): midnight of the local date of t.
- *since* = before.since or now. *lastScan* = before.lastScan if `since` was set and it is earlier than now, else now.
- *New reader*: before.reader ≠ scan.reader.
- *Was away(t)* (:73): now − lastScan > t, unless watchingSince ≤ lastScan.
- *Before* (:71) = lastScan if away for more than 3 h, else null. Goes into `after`: "some time after this".

**Order of a comparison**

0. *Clock was ahead* (:76-85): any `new`, `missing`, `unlisted` of an app or `changed` of a start later than now is set to now.
1. *Known apps* (:112-118), in their order: a removed one whose `missing` is more than 1 h ago, or whose newest Removed entry is by NaRa, is forgotten here. Same id (exact) in the scan → **Seen**; else → *gone*.
2. *Other entries of the scan* (:121-142), those without arguments first, then those with the Registry source, otherwise in the order of the scan (stable). Skipped unless not matched yet and *listed*. First that applies:
   1. a *gone* one with the same file, else one with the same name → taken from *gone*, **Seen**. Same file: package family equal and not null, or both null and proofs the same path. Same name: both not packaged, `AppNames.Key(name).Base` equal, and a publisher missing or `Publishers.Same`.
   2. its proof is that of an app already in the new list → added silently (another way to start a known program);
   3. **WasHere** → added silently, plus **History**;
   4. else added with `new` = now, `came` = CameEarlier(Arrived), and `after` = *Before* if `came` is null.
3. *Still gone* (:144-145) → **NotSeen**.
4. *Startup*, if it was read; else the old list stays.
5. Result: `sources` = (before ∩ enabled) ∪ answered. Entries, if any changed: not older than 2 years, newest first (stable), 3000. Folders, apps and startup keep the old list object when equal; 4.4 relies on that.

**Seen** (:160-191). Not *listed* any more: kept with `missing` and `after` cleared, but forgotten if it was still `new`. Listed:

1. Was removed → its newest Removed entry is taken back.
2. Described anew (id, name, publisher, version, family, sources, proof, disk), keeping `new`, `came`, and `after` only while `new`. `missing`, `unlisted`, `isRemoved` are gone.
3. No version to show → the old version stays.
4. Was in the Registry source and is not now, for up to 1 h: old version, Registry flag kept, `unlisted` = its first time.
5. Still `new`: before 50 s have passed, unchanged. After: entry **Added**, when = `came` (day only) or the time first seen, with `after`; the three marks cleared.
6. Else **HasNewVersion** (:194-197) → entry **Updated** from the shown old version to the new. Needs all: not a new reader; versions differ; same family; both or neither in the Registry; file names of the proofs equal ignoring case (both none is equal). Time: the *Windows date* if its day is after the day of the last scan and CameEarlier accepts it (day only); else now with `after` = *Before*.

**NotSeen** (:202-218):

1. Removed: kept for 1 h after `missing`, then forgotten.
2. Has a proof: if it is not `Missing` (so: there, or its drive is away), or a disk was noted and the letter now has another → the app stays with `missing` and `after` cleared; forgotten if it was still `new`.
3. No proof: if one of its sources did not answer → unchanged.
4. Still `new` → forgotten (came and went during a setup).
5. No `missing` yet → `missing` = now, `after` = *Before*.
6. Less than 50 s → unchanged. Else entry **Removed** with when = `missing`, and `isRemoved`.

**WasHere** (:229-243), first that applies:

1. New reader, or one of its sources was not in before.sources; ProgramFolders counts as such when the folders changed (order matters) → yes. This covers the very first scan.
2. The first Added or Removed entry in the list with its id is a Removed → no.
3. `firstSeen` earlier than lastScan − 1 h → yes.
4. Source Games → no.
5. Arrived, and its day is before the day of lastScan − 1 day → yes. Else no.

**Arrived** (:245-251): the *Windows date* for packaged ones, without a proof, or if the proof does not exist. Else the latest of Windows date, creation of the proof, creation of its folder; missing ones ignored.

**Windows date** (:254-255): `installedAt` if packaged, or if from the Registry with a time of exactly 00:00 (setups write a day).

**CameEarlier(t)** (:258-259): DayOf(t), only if away more than 12 h and its day lies between the day of lastScan and today, both included. Else null.

**History** (:265-272): entry **Added**, day only, on DayOf(installedAt). Not if: no date, at or after `since`, older than 2 years; found only on the desktop (or Manual), unless the target itself is one of its origins; an entry of any kind with that id on that day exists.

**Entry for an app** (:274-291): nothing if the same kind was already noted in this comparison for the same proof (lower case). toVersion only if not Removed. byNaRa: not for Updated, `when` ≥ since, and IsOwnWork.

**Startup** (:309-403). Programs distinct by key ignoring case.

1. For each known start, in order: described again if present; **Step**; kept if present, or if it was on (so that its end gets written).
2. New ones, in order: at the first reading ever or with a new reader taken over as they are; else described and stepped, beginning as off.
3. *Runs*: allowed, and no path or the path not `Missing`.
4. *Step* (:330-338): same as before → `changed`, `after` cleared. Off, while its app is missing and not yet removed → unchanged (an update). No `changed` → set to now, `after` = *Before*. Younger than 50 s → unchanged. Else switched.
5. *Notes* (:341-362), not at the first reading: for each switched one, once per program. A program is the same with the same key, same app id, or same path. Nothing if some start of that program was on before and one is on now, or none and none. Nothing if it went off and its app is removed or no longer known (precisely: it has an app id but the app is not in the list, or the app is removed). When = `changed` or now.
6. *Describe* (:372-388): with an unchanged path and a known app → as it was. Name: the app, else the known name, else what the program calls itself (only if there is a path), else the name of the registration.
7. *FindApp* (:390-403), helpers excluded. Without a path: first entry with the same name base. In the Windows folder: none. Else the first entry sharing an identity key with path + arguments, or path alone; else among entries whose install folder is a product's own (`InstallRootOfFolder`) and holds the path: longest folder, then shortest name.

Quirk: if the scan lists the same key twice, a start that is new gets into the list twice until the file is read again (only what is looked up is distinct, :311 and :320-322). Harmless; a port may keep one.

**IsWaiting** (:27-31): some `new`, some `missing` of an app not removed, or some `changed` of a start in the 50 s up to lastScan. The app then plans another scan.

*Rust*: record equality compares times by instant; `Moment` does too. Reference equality → compare values or keep `Arc`s; the results are the same. "First in the list" in WasHere 2 and in *newest Removed* depends on old entries being newest first and new ones of this run being appended at the end: keep one `Vec` with that order.

Tests, Core/DiaryTests.cs: :81 `The_first_scan_adds_nothing_but_what_Windows_has_dated`, :99 `What_is_not_an_app_on_this_PC_is_never_listed`, :115 `A_new_app_is_written_down_once_a_second_scan_confirms_it`, :135 `What_only_shows_up_during_a_setup_is_not_written_down`, :147 `What_NaRa_finds_by_looking_in_more_places_is_not_new`, :166 `A_source_that_fails_for_a_while_changes_nothing`, :191 `An_old_program_does_not_become_new_by_a_shortcut`, :207 `After_a_long_pause_the_day_is_the_one_Windows_knows`, :220 `What_happened_while_NaRa_was_closed_has_no_time_of_its_own`, :238 `A_clock_that_was_ahead_holds_nothing_up`, :256 `NaRas_own_work_is_marked`, :270 `A_program_that_kept_the_day_it_was_built_is_new_with_its_folder`, :281 `A_second_shortcut_of_a_new_app_is_no_history`, :292 `The_plain_entry_speaks_for_a_program_with_several`, :314 `A_game_that_took_days_to_download_is_new`, :326 `An_app_that_begins_as_a_mere_link_is_new`, :339 `While_NaRa_watches_the_time_is_the_right_one`, :353 `What_NaRa_removed_and_somebody_installs_again_are_two_lines`, :365 `Installed_again_after_days_without_NaRa_is_a_removal_and_an_addition`, :377 `Another_disk_with_the_same_letter_removes_nothing`, :398 `A_removed_app_is_written_down_after_a_second_scan_with_the_time_it_was_missed`, :419 `An_app_whose_program_is_still_there_was_not_removed`, :442 `Switching_a_source_off_removes_no_Store_apps`, :462 `A_game_is_gone_with_its_manifest_even_if_its_folder_stays`, :474 `Squirrel_and_shared_launchers_do_not_vouch_for_an_app`, :487 `An_update_that_takes_the_app_away_for_a_moment_is_an_update`, :502 `A_version_in_the_name_is_an_update_unless_both_stay`, :524 `Only_another_version_from_the_same_place_is_an_update`, :547 `An_update_that_is_not_in_Windows_list_for_a_moment_is_still_one`, :577 `Programs_that_begin_or_stop_to_start_with_Windows`, :605 `Another_entry_of_the_same_program_is_no_news`, :624 `Updates_and_removals_say_nothing_about_startup`, :647 `A_new_app_that_starts_with_Windows_is_two_lines`, :662 `Old_entries_go`.

### 4.4 PcDiary — diary.json in memory (Diary/PcDiary.cs, 98 lines)

`Data` · `Record(scan) → is waiting` · `NoteOwnWork(name, kind)` · `Clear()` · `Flush()` · `Changed`.

- Read when first needed. Cleaning (:80-94): folders and reader null → empty; entries: those with a name, the first 3000 **of the file**, texts cut (names and publishers 200, versions 100), then newest first; apps: id and name not blank, distinct by id (exact), 5000; startup: key and name not blank, distinct by key ignoring case, 5000.
- **Record**: compare; save if anything but lastScan changed, or lastScan is more than 6 h after the saved one, or before it. `Changed` only if the entries changed.
- **NoteOwnWork**: remembers (`AppNames.Key(name).Base`, kind) with the time of the PC. Counts as own work while scan.Now − that < 1 h. Not saved. Called when a job of the store begins to write files or is done (Added), and when an uninstaller begins (Removed).
- **Clear**: entries empty, since = now, the known apps stay (they would look new). Always saves and raises.
- **Flush**: also saves an unsaved lastScan, if a scan ever ran: the next session must know until when this one looked.

Tests: Core/DiaryTests.cs:677 `Survives_a_restart_and_clearing`, :709 `The_last_look_is_kept_when_NaRa_ends`, :724 `A_damaged_file_does_not_get_in_the_way`.

### 4.5 DiaryQuery (Diary/DiaryQuery.cs, 39 lines) — a leaf (needs FoldedText of the search)

`Select(entries, topic, span, text, today)`: topic All, Added, Updated, Removed, Startup (both kinds); first day: Today, −3 days, −7 days, −1 month, or none; name folded as in the search contains the folded text. Order: day descending, within a day those with a time before those with only the day, then time descending; stable. Test: Core/DiaryTests.cs:742 `Shows_what_was_asked_for_newest_day_first`.

---

## 5 Packs

### 5.1 PackRules (Packs/PackRules.cs, 60 lines)

Constants: 200 apps, name 60, description 160, id 128; glyph U+E7B8, color `#7C8CFF`.

- **IsRuntime(id)**: begins with one of these, ignoring case:

<!-- BEGIN verbatim -->
`Packs/PackRules.cs:16-21`

```csharp
private static readonly string[] Runtimes =
[
    "Microsoft.VCRedist.", "Microsoft.VCLibs.", "Microsoft.DotNet.Runtime.", "Microsoft.DotNet.DesktopRuntime.", "Microsoft.DotNet.AspNetCore.", "Microsoft.DotNet.HostingBundle.", "Microsoft.DotNet.Native.",
    "Microsoft.DotNet.Framework.", "Microsoft.UI.Xaml.", "Microsoft.WindowsAppRuntime.", "Microsoft.EdgeWebView2Runtime", "Microsoft.AppInstaller", "Microsoft.GameInput",
    "Microsoft.XNARedist", "Microsoft.DirectX", "Apple.Bonjour", "Apple.AppleMobileDeviceSupport", "Nvidia.PhysX", "OpenAL.OpenAL",
];
```
<!-- END verbatim -->

- **IsStoreId(id)**: 1–128 long, and either on the shelf (any case) or: a `.` not at the front, last character not `.`, all ASCII letters, digits, `.` `_` `+` `-`.
- **App(app)**: null or no valid id → null. On the shelf → id **and name** of the shelf. Else the id as given and `Line(name, 60)`, or the id when that is empty.
- **Line(text, longest)** (:46-59), by Unicode characters: white space → one space, none at the front or doubled; categories Control, Format, PrivateUse, Unassigned dropped; stops before the character that would pass `longest` UTF-16 units; end trimmed; empty → null. White space is tested first, so a line break becomes a space. Categories depend on the Unicode version of the runtime (Unassigned).
- **Sanitize(pack)**: id as it is; name `Line` or L.T("New pack"); description `Line` or ""; glyph only if exactly one unit U+E700–U+F8FF, else the default; color HexColor or default; apps through `App`, distinct ignoring case (first wins), at most 200.

Tests, Core/PackTests.cs: :63 `Only_names_and_ids_are_taken_over`, :83 `Names_are_cut_between_letters`, :201 `Parts_that_other_programs_bring_along_are_not_apps`.

### 5.2 PackLibrary (Packs/PackLibrary.cs, 46 lines)

`Packs` · `Save(pack) → kept` · `Delete(id)` · `Replace(packs)` · `Changed` · `Flush` · `Dispose`. Read when first asked for. Load and Replace: null and blank ids dropped, distinct by id (exact), 200, each sanitized. Save: an empty id becomes `pack_` + 32 hex; same id replaces in place, else appended. Every change saves and raises, also one that changes nothing. Quirk: `Save` does not enforce the 200; the next load cuts.

Tests: :96 `Packs_are_kept_changed_and_deleted`, :116 `A_file_with_nonsense_in_it_still_opens`.

### 5.3 PackFile (Packs/PackFile.cs, 69 lines)

`IsPack(path)`: extension `.narapack`, any case. `Write(path, pack)`. `Read(path) → pack without id`.

Reading, first that applies:

1. IO errors pass through. More than 256 KiB (it reads one byte more than that, and does not trust the length of the file) → "This pack is too big. NaRa takes up to {0} apps." with 200.
2. Byte order mark dropped. Not JSON, not an object, `format` not the text `nara-pack`, `version` not a 32-bit integer ≥ 1 → "This file is not a NaRa pack."
3. version > 1 → "This pack was made by a newer version of NaRa. Update NaRa and try again.", whatever the rest looks like.
4. Any wrong type in the rest → "This file is not a NaRa pack."
5. More than 200 items in `apps`, counted before cleaning → too big.
6. Sanitize. No app left → "There is no app in this pack that NaRa can install."

All as `InvalidDataException`. Nothing in the file is ever started; name, description and app names of a stranger are shown.

Tests: :22 `A_pack_survives_the_way_through_a_file`, :44 `Anything_else_is_refused`, :47 `A_newer_version_is_refused_with_advice_whatever_it_looks_like`, :51 `Too_much_is_refused`, :79 `A_pack_without_a_usable_app_is_refused`.

### 5.4 PackTemplates (Packs/PackTemplates.cs, 29 lines)

Made anew at each call, in the language of now; ids `ready_…`; apps not on the shelf are skipped (none today).

<!-- BEGIN verbatim -->
`Packs/PackTemplates.cs:8-20`

```csharp
public static IReadOnlyList<Pack> Create() =>
[
    New("everyday", L.T("Everyday"), L.T("What most people want on a new PC"), "\uE80F", "#22B8DB",
        "Google.Chrome", "9NKSQGP7F2NH", "VideoLAN.VLC", "Spotify.Spotify", "7zip.7zip", "Bitwarden.Bitwarden"),
    New("gaming", L.T("Gaming"), L.T("The big game stores, voice chat and streaming"), "\uE7FC", "#9A7BF5",
        "Valve.Steam", "EpicGames.EpicGamesLauncher", "ElectronicArts.EADesktop", "Discord.Discord", "OBSProject.OBSStudio"),
    New("school", L.T("School"), L.T("Write, learn and join your classes"), "\uE7BE", "#2FBF93",
        "TheDocumentFoundation.LibreOffice", "Adobe.Acrobat.Reader.64-bit", "Microsoft.Teams", "Zoom.Zoom", "Anki.Anki", "GeoGebra.Classic", "Notion.Notion"),
    New("creator", L.T("Creator"), L.T("Pictures, drawings, video and sound"), "\uE790", "#E86AA6",
        "Canva.Canva", "GIMP.GIMP.3", "KDE.Krita", "ByteDance.CapCut", "Audacity.Audacity", "BlenderFoundation.Blender", "OBSProject.OBSStudio"),
    New("developer", L.T("Developer"), L.T("Write code, keep its history and try it out"), "\uE943", "#5B8CFF",
        "Microsoft.VisualStudioCode", "Git.Git", "GitHub.GitHubDesktop", "Python.Python.3.15", "OpenJS.NodeJS.LTS", "Notepad++.Notepad++"),
];
```
<!-- END verbatim -->

Test: :147 `Ready_made_packs_are_complete`.

### 5.5 PackCollector (Packs/PackCollector.cs, 32 lines)

`new(library, pack, apps, idOf)` · `Collect() → nothing left` · `CollectionId`. Each call asks `idOf` for the apps still open. If some are found: at the **first** time the collection is the first one whose name equals that of the pack (culture-aware, ignoring case), or a new one with name, glyph and color of the pack; its id is kept, and the apps are added to that id. If the user deletes that collection meanwhile, it is not made again. The page asks again after every scan, for up to 5 minutes (src/Nexus.App/ViewModels/PacksViewModel.cs:74).

Tests: :161 `A_collection_fills_up_as_the_library_finds_the_apps`, :186 `A_collection_the_user_deleted_meanwhile_does_not_come_back`.

---

## 6 Store

NaRa downloads no app itself; WinGet does. The part that talks to WinGet is `src/Nexus.Windows/Store/WingetStore.cs`, not described here.

### 6.1 IAppStore (Store/AppStore.cs, 76 lines) — the contract

| Member | Promise |
|---|---|
| `OpenAsync → StoreState` | Ready, Missing, Outdated, Blocked, Offline. Goes online, so only when somebody opens the page. Can be repeated |
| `FindAsync(ids)` | known ones in the order of the ids, with the installed version; unknown ones left out |
| `SearchAsync(text)`, `InstalledAsync()` | best first; by name |
| `GetDetailsAsync(id)` | null if gone or nothing for this PC |
| `InstallAsync(id, accepted, progress, ct) → StoreResult` | never throws; refuses unless exactly the shown terms were accepted |
| `TrySetUpAsync()` | asks Windows to register WinGet |

Questions throw when there is no answer, so that nobody takes it for "no such app". `StoreResult.Ok` = no error and not cancelled. `StoreProgress(phase, share?)`: Waiting, Downloading, Installing, Finishing; share 0–1 while downloading, null when unknown.

### 6.2 StoreShelf (Store/StoreShelf.cs, 106 lines) — a leaf

8 sections with 53 offers (5, 8, 6, 5, 7, 8, 7, 7). `Find(id)` ignores case. An offer with `StorePage` exists only in the Microsoft Store: NaRa opens its page and installs nothing. Names of sections and texts are English keys for `L.T`.

<!-- BEGIN verbatim -->
`Store/StoreShelf.cs:19-101`

```csharp
public static IReadOnlyList<StoreSection> Sections { get; } =
[
    new("The first things",
    [
        new("Google.Chrome", "Google Chrome", "Browser that syncs with your Google account", "#4285F4"),
        new("Mozilla.Firefox", "Firefox", "Independent browser that blocks trackers", "#E3560B"),
        new("Vivaldi.Vivaldi", "Vivaldi", "Browser you can arrange your own way", "#EF3939"),
        new("Bitwarden.Bitwarden", "Bitwarden", "Keeps all your passwords in one safe place", "#175DDC"),
        new("Google.GoogleDrive", "Google Drive", "Your Google Drive files in File Explorer", "#188038"),
    ]),
    new("Talk",
    [
        new("Discord.Discord", "Discord", "Talk, chat and share your screen", "#5865F2"),
        // Searching for it in WinGet only finds other makers' apps with its name.
        new("9NKSQGP7F2NH", "WhatsApp", "Your chats and calls, linked to your phone", "#128C7E") { StorePage = "ms-windows-store://pdp/?ProductId=9NKSQGP7F2NH" },
        new("Telegram.TelegramDesktop", "Telegram", "Messages, groups and channels", "#1E88C7"),
        new("Zoom.Zoom", "Zoom", "Video meetings and online classes", "#0B5CFF"),
        new("Microsoft.Teams", "Microsoft Teams", "Meetings and chat for school and work", "#5B5FC7"),
        new("OpenWhisperSystems.Signal", "Signal", "Private messages and calls", "#3A76F0"),
        new("SlackTechnologies.Slack", "Slack", "Chat for teams, sorted by topic", "#611F69"),
        new("Mozilla.Thunderbird", "Thunderbird", "All your email accounts in one place", "#0A73D9"),
    ]),
    new("Games",
    [
        new("Valve.Steam", "Steam", "The biggest store for PC games", "#1B4F72"),
        // WinGet calls it "Legacy": Epic's new launcher is still a preview and is not in WinGet.
        new("EpicGames.EpicGamesLauncher", "Epic Games Launcher", "Fortnite, and free games to collect", "#3A3A3A"),
        new("Mojang.MinecraftLauncher", "Minecraft Launcher", "Build and explore worlds made of blocks", "#4A8B2C"),
        new("ElectronicArts.EADesktop", "EA app", "EA games such as EA SPORTS FC and The Sims", "#E8383D"),
        new("Ubisoft.Connect", "Ubisoft Connect", "Ubisoft games such as Assassin's Creed", "#0070D1"),
        new("GOG.Galaxy", "GOG GALAXY", "New games and classics without copy locks", "#86328A"),
    ]),
    new("Music and video",
    [
        new("Spotify.Spotify", "Spotify", "Music and podcasts to stream", "#169C46"),
        new("VideoLAN.VLC", "VLC media player", "Plays almost any video or audio file", "#D96A00"),
        new("Apple.iTunes", "iTunes", "Your music, and backups of your iPhone", "#D83B7D"),
        new("OBSProject.OBSStudio", "OBS Studio", "Record your screen or stream live", "#464A54"),
        new("HandBrake.HandBrake", "HandBrake", "Makes videos smaller or converts them", "#C2410C"),
    ]),
    new("Work and study",
    [
        new("TheDocumentFoundation.LibreOffice", "LibreOffice", "Free documents, sheets and presentations", "#18A303"),
        new("Adobe.Acrobat.Reader.64-bit", "Adobe Acrobat Reader", "Read, sign and comment on PDF files", "#D7261E"),
        new("Notion.Notion", "Notion", "Notes, plans and tasks, alone or together", "#37352F"),
        new("Obsidian.Obsidian", "Obsidian", "Linked notes that stay on your PC", "#7C3AED"),
        new("Anki.Anki", "Anki", "Flashcards that help you remember", "#2F7FB8"),
        new("GeoGebra.Classic", "GeoGebra Classic", "Graphs, geometry and algebra for school", "#6557D2"),
        new("DigitalScholar.Zotero", "Zotero", "Collects your sources and cites them", "#CC2936"),
    ]),
    // Not "Create": that is the text of a button already, and Arabic has another word for it.
    new("Make and design",
    [
        new("Canva.Canva", "Canva", "Posters, posts and slides from templates", "#7D2AE8"),
        new("dotPDN.PaintDotNet", "paint.net", "Quick and simple photo editing", "#2B6CB0"),
        new("GIMP.GIMP.3", "GIMP", "Photo editing with every tool you need", "#6B5B4B"),
        new("KDE.Krita", "Krita", "Digital painting, comics and animation", "#C026A3"),
        new("Inkscape.Inkscape", "Inkscape", "Logos and drawings that scale to any size", "#404854"),
        new("BlenderFoundation.Blender", "Blender", "3D models, animation and effects", "#D9650B"),
        new("Audacity.Audacity", "Audacity", "Record and edit sound", "#3B4BC8"),
        new("ByteDance.CapCut", "CapCut", "Edit short videos with captions and effects", "#1F2430"),
    ]),
    new("Handy tools",
    [
        new("7zip.7zip", "7-Zip", "Opens ZIP, RAR and other compressed files", "#4B5563"),
        new("Microsoft.PowerToys", "PowerToys", "Extra tools for Windows, by Microsoft", "#0F6CBD"),
        new("voidtools.Everything", "Everything", "Finds any file by name as you type", "#E06A00"),
        new("ShareX.ShareX", "ShareX", "Screenshots and screen recordings", "#2A7DE1"),
        new("QL-Win.QuickLook", "QuickLook", "Preview a file by pressing the space bar", "#3F7CAC"),
        new("LocalSend.LocalSend", "LocalSend", "Send files to your phone over Wi-Fi", "#0D8A7F"),
        new("WinDirStat.WinDirStat", "WinDirStat", "Shows what fills up your drive", "#A16207"),
    ]),
    new("Build",
    [
        new("Microsoft.VisualStudioCode", "Visual Studio Code", "Write code in any language", "#0078D4"),
        new("Git.Git", "Git", "Keeps every version of your code", "#E04E2F"),
        new("GitHub.GitHubDesktop", "GitHub Desktop", "Use GitHub without typing commands", "#6E40C9"),
        new("Python.Python.3.15", "Python 3", "A good first programming language", "#3776AB"),
        new("OpenJS.NodeJS.LTS", "Node.js LTS", "Runs JavaScript outside the browser", "#3C873A"),
        new("Notepad++.Notepad++", "Notepad++", "Light editor for text and code", "#5A8F29"),
        new("ArduinoSA.IDE.stable", "Arduino IDE", "Program Arduino and ESP32 boards", "#00878F"),
    ]),
];
```
<!-- END verbatim -->

Tests, Core/StoreShelfTests.cs: :21 `Every_section_has_a_name_of_its_own_and_offers`, :30 `Ids_are_well_formed_and_nothing_is_offered_twice`, :39 `Every_offer_has_an_icon_and_every_icon_an_offer`, :47 `Texts_are_one_short_line`, :55 `A_white_letter_is_readable_on_every_color`, :63 `Everything_is_translated`.

### 6.3 StoreSearch (Store/StoreSearch.cs, 46 lines)

`OnShelf(text) → ids`, at most 12: the ported search engine over one document per offer: id, name, no publisher, category = English section name, aliases = [text, Arabic text, Arabic section name, words of the table split at `|`], no launches (0). The Arabic texts are used whatever the language is.

`ForWinget(text)`: if the text has Arabic letters and the keyboard-layout reading gives something, its first Latin reading; else the text itself (`KeyboardLayout` is ported: core/src/search/keyboard.rs).

<!-- BEGIN verbatim -->
`Store/StoreSearch.cs:13-29`

```csharp
public static IReadOnlyDictionary<string, string> Words { get; } = new Dictionary<string, string>
{
    ["Google.Chrome"] = "كروم|قوقل|جوجل|متصفح", ["Mozilla.Firefox"] = "فايرفوكس|فيرفوكس|متصفح", ["Vivaldi.Vivaldi"] = "فيفالدي|متصفح",
    ["Bitwarden.Bitwarden"] = "password manager|كلمات المرور|كلمة السر", ["Google.GoogleDrive"] = "cloud|قوقل درايف|جوجل درايف",
    ["Discord.Discord"] = "دسكورد|ديسكورد", ["9NKSQGP7F2NH"] = "واتساب|واتس اب|وتساب", ["Telegram.TelegramDesktop"] = "تيليجرام|تلجرام|تليقرام|تيليغرام",
    ["Zoom.Zoom"] = "زوم", ["Microsoft.Teams"] = "ms teams|تيمز", ["OpenWhisperSystems.Signal"] = "سيجنال|سيغنال", ["SlackTechnologies.Slack"] = "سلاك",
    ["Mozilla.Thunderbird"] = "mail|بريد|ايميل", ["Valve.Steam"] = "ستيم|العاب", ["EpicGames.EpicGamesLauncher"] = "فورتنايت|ايبك|ابيك|العاب",
    ["Mojang.MinecraftLauncher"] = "ماينكرافت|ماين كرافت", ["ElectronicArts.EADesktop"] = "fifa|فيفا", ["Ubisoft.Connect"] = "uplay|يوبيسوفت",
    ["Spotify.Spotify"] = "سبوتيفاي|موسيقى|اغاني", ["VideoLAN.VLC"] = "video player|مشغل فيديو", ["Apple.iTunes"] = "ايتونز|ايفون",
    ["OBSProject.OBSStudio"] = "screen recorder|streaming|تصوير الشاشة|بث", ["HandBrake.HandBrake"] = "video converter|تحويل فيديو",
    ["TheDocumentFoundation.LibreOffice"] = "office|word|excel|powerpoint|وورد|اكسل|بوربوينت|اوفيس", ["Adobe.Acrobat.Reader.64-bit"] = "pdf reader|ادوبي|بي دي اف",
    ["Notion.Notion"] = "نوشن|ملاحظات", ["Obsidian.Obsidian"] = "notes|ملاحظات", ["Canva.Canva"] = "كانفا|تصميم", ["dotPDN.PaintDotNet"] = "رسام|تعديل صور",
    ["GIMP.GIMP.3"] = "photoshop|فوتوشوب|تعديل صور", ["KDE.Krita"] = "drawing|رسم", ["Inkscape.Inkscape"] = "illustrator|vector|شعار",
    ["BlenderFoundation.Blender"] = "بلندر", ["Audacity.Audacity"] = "audio editor|تسجيل صوت", ["ByteDance.CapCut"] = "video editor|كاب كات|كابكات|مونتاج",
    ["7zip.7zip"] = "winrar|unzip|extract|وينرار|فك الضغط", ["ShareX.ShareX"] = "screenshot|لقطة شاشة|تصوير الشاشة", ["Microsoft.VisualStudioCode"] = "vscode|برمجة",
    ["Python.Python.3.15"] = "بايثون|برمجة", ["ArduinoSA.IDE.stable"] = "اردوينو",
};
```
<!-- END verbatim -->

Tests, Core/StoreTests.cs: :40 `Words_belong_to_apps_that_are_offered`, :52 `The_shelf_is_found_by_what_its_apps_do`, :55 `Letters_from_the_wrong_layout_become_a_name`.

### 6.4 StoreRanking (Store/StoreRanking.cs, 20 lines)

`Order(apps, text, most)`: distinct by id ignoring case (first wins); rank 0 name equals, 1 begins with, 2 contains `" " + text`, 3 contains, 4 rest; sort by rank, then length of the name (UTF-16) for ranks 0–3 only, then original place; take `most`. Comparison culture-aware ignoring case (1.3). An empty text gives rank 1 to everything. Test: Core/StoreTests.cs:8 `The_name_that_was_typed_comes_first`.

### 6.5 StoreErrors (Store/StoreErrors.cs, 36 lines) — a leaf besides L

`IsRestart(error, installer)`: HRESULT 0x8A15010B, or exit code 3010 or 1641: it worked, Windows must restart. `Explain(status, error, installer)`: the first line that fits, top to bottom:

<!-- BEGIN verbatim -->
`Store/StoreErrors.cs:6-35`

```csharp
public static string Unreachable => L.T("NaRa can't reach the list of apps. Check your internet connection and try again.");
public static string Gone => L.T("This app is no longer offered for this PC.");
public static string Terms => L.T("This app has terms that have to be accepted first. Try again.");

/// <summary>The setup did its work, and only a restart of Windows is missing. WinGet has a field for that, but never fills it in.</summary>
public static bool IsRestart(int error, uint installer) => (uint)error == 0x8A15010B || installer is 3010 or 1641;

/// <param name="status">Name of WinGet's InstallResultStatus, or empty.</param>
/// <param name="error">Its HRESULT, or 0.</param>
/// <param name="installer">The exit code of the app's own setup, or 0.</param>
public static string Explain(string status, int error, uint installer) => ((uint)error, installer, status) switch
{
    // Declined at the question of Windows: as such, from the setup, or as the message of msiexec.
    (0x800704C7, _, _) or (_, 1223 or 1602, _) or (0x8A15010C, _, _) => L.T("It was cancelled."),
    (0x8A150011, _, _) => L.T("The downloaded file is not the one the maker announced, so it was not opened. Try again in a day or two."),
    (0x800700E1 or 0x800700E2 or 0x8A15002D, _, _) => L.T("Windows or your virus scanner blocked the downloaded file, so it was not opened."),
    (0x8A150056, _, _) => L.T("This app can't be installed while NaRa runs as administrator. Start NaRa normally and try again."),
    (0x8A150101 or 0x8A150102, _, _) or (_, 1618, _) => L.T("The app is open, or another installation is running. Close it and try again."),
    (0x8A150103 or 0x8A150111, _, _) => L.T("A file of the app is in use. Close the app and try again."),
    (0x8A150105 or 0x80070070, _, _) => L.T("There is not enough space on the drive."),
    (0x8A15010A or 0x8A150109, _, _) => L.T("Restart Windows and try again."),
    (0x8A15010F or 0x8A15003A, _, _) or (_, _, "BlockedByPolicy") => L.T("An administrator has blocked this on this PC."),
    (0x8A15010D, _, _) or (_, _, "NoApplicableUpgrade") => L.T("It is already installed."),
    (_, _, "NoApplicableInstallers") => Gone,
    (_, _, "DownloadError") or (0x8A150107, _, _) => L.T("The download didn't finish. Check your internet connection and try again."),
    (_, _, "PackageAgreementsNotAccepted") => Terms,
    (_, not 0, _) => L.T("The app's own setup stopped with error {0}.", installer),
    (not 0, _, _) => L.T("Windows reports error {0}.", $"0x{error:X8}"),
    _ => L.T("The installation didn't finish."),
};
```
<!-- END verbatim -->

`{error:X8}` is the 32-bit two's complement in upper-case hex. Tests, Core/StoreTests.cs: :26 `Errors_say_what_happened`, :34 `A_missing_restart_is_no_failure`.

### 6.6 StoreQueue (Store/StoreQueue.cs, 121 lines)

`Add(id, name, accepted) → job` · `Cancel(job)` · `Find(id)` · `IsBusy` · `Changed(job)` · `Finished(jobs)`. From any thread; events on the thread that caused them, outside the lock.

1. **Add**: the latest job with that id (ignoring case) is waiting or running → that job, no event. Else a new one; `Changed`; the worker starts if none runs.
2. **Worker**: one job at a time, oldest waiting first. Running → `Changed` → `InstallAsync` → result → `Changed`. Ok → Done, else cancelled → Cancelled, else Failed. An exception is logged and becomes "That didn't work.".
3. Nothing waiting: not busy any more, then `Finished` with **all** jobs since the queue was last empty, in the order they were added, also those cancelled while waiting.
4. **Cancel**: nothing if the job is over, or its phase is Installing or Finishing (half an app is worse than one too many). Waiting → Cancelled at once with a result. Running → the token is cancelled, the state changes only when the store returns. Then `Changed`.
5. Progress counts only while running and if it differs from the last one.
6. `Find`: latest job of that id since the start. `HasJustInstalled(now)`: Done less than 10 minutes ago by the monotonic clock in ms.

Tests, Core/StoreQueueTests.cs: :20 `Apps_are_installed_one_at_a_time_in_the_order_they_were_added`, :40 `The_same_app_twice_is_one_job`, :54 `The_terms_that_were_shown_reach_the_store`, :69 `An_app_that_waits_can_be_cancelled_and_is_never_started`, :85 `Cancelling_a_download_goes_on_with_the_next`, :104 `A_setup_that_writes_files_is_left_to_finish`, :121 `A_failure_or_an_exception_does_not_stop_the_rest`, :136 `What_is_added_meanwhile_belongs_to_the_same_round`, :155 `After_a_failure_the_app_can_be_added_again`, :171 `Every_step_is_announced_and_nothing_after_the_end`, :204 `A_finished_job_is_believed_for_a_few_minutes_only`.

---

## 7 Updates

The only part that goes online by itself. The addresses belong to the C# version; the contract asks for a separate updater, so the Rust version needs its own repository, file name and User-Agent, but the same rules.

### 7.1 ReleaseFeed (Updates/ReleaseFeed.cs, 80 lines)

Repository `NaMohaaa/NEXUS`; asked: `https://api.github.com/repos/{repo}/releases/latest`; page `https://github.com/{repo}/releases/latest`; files below `https://github.com/{repo}/releases/download/`; largest setup 500 MiB.

<!-- BEGIN verbatim -->
`Updates/ReleaseFeed.cs:18-25`

```csharp
[GeneratedRegex(@"^v?([0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5})\z", RegexOptions.CultureInvariant)]
private static partial Regex VersionTag();

[GeneratedRegex(@"^sha256:([0-9a-fA-F]{64})\z", RegexOptions.CultureInvariant)]
private static partial Regex Digest();

[GeneratedRegex(@"^(?:NaRa|NEXUS)-Setup-(.+)\.exe\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex SetupName();
```
<!-- END verbatim -->

- **ParseVersion(tag)**: `v` optional and lower case; three numbers of 1–5 ASCII digits; nothing else. "01.2.3" is 1.2.3.
- **FileNameOf** `NaRa-Setup-x.y.z.exe`; **VersionOfFile** reads both names, any case.
- **Parse(json, current)** (:38-62):
  1. Not JSON, not an object, or no text `tag_name` → JsonException (the caller says "didn't come from GitHub"). A text with half a character pair counts as not JSON.
  2. `draft` or `prerelease` is `true` → null. Other types are not true.
  3. Tag no version, or not higher than current → null.
  4. The first asset named exactly `NaRa-Setup-x.y.z.exe` is checked: `browser_download_url` = `{downloads}{tag}/{name}` ignoring case; `digest` fits; `size` a 64-bit integer in 1…500 MiB. One of them wrong → stop, later assets are not looked at.
  5. → `UpdateInfo(version, notes as text, name, the address made here (not the one of the answer), size, digest in lower case)`. Otherwise warn and null.
- **IsAllowedRedirect(uri)**: absolute, `https`, default port, no user info, host `github.com` or `githubusercontent.com` or below one of them, ignoring case. The `url` crate: `port().is_none()`, `username().is_empty() && password().is_none()`. A dot at the end of the host is refused in C#; make sure it is in Rust.

Tests, Updates/ReleaseFeedTests.cs: :12 `A_newer_release_is_an_update`, :30 `Only_a_higher_version_counts`, :46 `Version_tags`, :68 `Releases_that_cannot_be_trusted_or_used_are_ignored`, :80 `Downloads_come_from_this_repository_only`, :90 `What_is_no_release_at_all_is_an_error`, :106 `Redirects_stay_with_github`.

### 7.2 ReleaseNotes (Updates/ReleaseNotes.cs, 91 lines) — a leaf

`ToText(markdown) → plain text`.

<!-- BEGIN verbatim -->
`Updates/ReleaseNotes.cs:13-40`

```csharp
private const int LongestSource = 40_000;
private const int LongestText = 4_000;

private static readonly HashSet<string> LeftOut = new(StringComparer.OrdinalIgnoreCase) { "Install", "Is it the real file?", "SHA-256" };

[GeneratedRegex(@"^ {0,3}(#{1,6})\s+(.*)$")]
private static partial Regex Heading();

[GeneratedRegex(@"^(\s*)[-*+]\s+(?:\[[ xX]\]\s+)?(.*)$")]
private static partial Regex ListItem();

[GeneratedRegex(@"^\s*([-*_])(\s*\1){2,}\s*$")]
private static partial Regex Line();

[GeneratedRegex(@"<!--.*?(-->|\z)", RegexOptions.Singleline)]
private static partial Regex Comment();

[GeneratedRegex(@"</?[a-zA-Z][^<>]*>")]
private static partial Regex Tag();

[GeneratedRegex(@"!\[[^\[\]]*\]\([^()]*\)")]
private static partial Regex Image();

[GeneratedRegex(@"\[([^\[\]]+)\]\([^()]*\)")]
private static partial Regex Link();

[GeneratedRegex(@"(?<![\w*])(\*{1,3}|_{1,3})(?=[^\s*_])(.+?)(?<=\S)\1(?![\w*])")]
private static partial Regex Emphasis();
```
<!-- END verbatim -->

1. Null or blank → "". Cut at 40,000 units.
2. Line ends CRLF, CR, LF, FF (U+000C), NEL (U+0085), U+2028, U+2029 → `\n` (**.NET** `ReplaceLineEndings`; VT is not among them). Then comments out; an open one reaches to the end.
3. Per line:
   1. Begins with ` ``` ` after white space → switches *code* on or off; the line itself is dropped.
   2. Cut at 4,000, end trimmed.
   3. Not code and a heading: text without `#` and spaces at its end, through *Inline*. Inside a part left out: a deeper heading is skipped; otherwise the part ends. A heading in the list (ignoring case) begins a new part left out with its level. *gap* on.
   4. Not code, no heading: a rule (`---`) → empty line. A list item → its indentation + `• ` + Inline(rest, a `[ ]`/`[x]` dropped). Else Inline(line).
   5. Left out → next line. Code fences are still followed there.
   6. Empty → *gap* on, next. Otherwise, if there is text already, append `\n\n` with a gap, else `\n`. If text + line would pass 4,000: append what fits and `…`, done.
4. **Inline**: split at `` ` ``; the odd parts are literal and lose only their backticks. Even parts: images removed, links → their text, emphasis → its content (**one** pass, so `**a _b_ c**` keeps the inner marks), tags removed, HTML entities decoded. Then control characters except tab dropped, end trimmed.

*Rust*: `Line` has a back-reference, `Emphasis` look-around and a back-reference: `core/src/pattern.rs`, with a replace that takes a group. fancy-regex gives up after a number of steps (error, not a hang): such a line should stay as it is. **.NET** `WebUtility.HtmlDecode` knows the 252 names of HTML 4 plus `&apos;`, with case and with `;`, and numbers `&#…;`, `&#x…;`; crates for HTML 5 know more and accept a missing `;`.

Tests, Updates/ReleaseNotesTests.cs: :8 `A_whole_release_text_becomes_readable`, :55 `Pieces` (15 cases), :58 `Long_texts_end_somewhere`, :76 `Strange_texts_do_not_keep_it_busy` (9 patterns × 50,000, under 5 s).

### 7.3 UpdateService (Updates/UpdateService.cs, 314 lines)

`Current` (three parts, a missing third is 0) · `LoadKnown` · `ForgetKnown` · `CheckAsync` · `DownloadAsync(update, progress)` · `OpenSetupAsync(update) → open file` · `HasNewerSetup` · `RemoveOldFiles`. Errors are `UpdateException(text for the user)` with `IsOutdated`: asking the same again is pointless.

| Name | Text |
|---|---|
| NoConnection | NaRa can't reach GitHub. Check your internet connection, then try again. |
| NotGitHub | The answer didn't come from GitHub. If this network has a sign-in page, sign in there first, then try again. |
| Refused | GitHub isn't answering this network right now. Try again in an hour. |
| OutOfOrder | GitHub has a problem right now. Try again later. |
| Interrupted | The download stopped before it was complete. Check your internet connection, then try again. |
| Changed | The file on GitHub is not the one that was announced, so NaRa didn't use it. Check for updates again in Settings. |
| Replaced | This update was changed or replaced on GitHub in the meantime. Check for updates again in Settings. |
| Gone | This version is no longer on GitHub. Check for updates again in Settings. |

**HTTP**: made on first use; no redirects of its own, no cookies, proxy of Windows; `User-Agent: NaRa/x.y.z`, for the question also `Accept: application/vnd.github+json`. No other header says anything about the PC. Silence of 30 s (`Patience`): for the whole question, for the headers of each step of a download, and for each read of its body.

**CheckAsync** (:61-82), on another thread because looking for a proxy can block:

1. 404 → forget what was known, null (no release, or not public).
2. Other status: 200 good; 403, 429 Refused; 410 Gone; ≥ 500 OutOfOrder; everything else, also 3xx and 204, NotGitHub.
3. Body up to 2 MiB, else NotGitHub. `Parse`; JsonException → NotGitHub.
4. The result is *confirmed* for this session, also null. Null → `release.json` deleted. Else the **raw bytes** are written there (failure only warned).
5. Refusals and network errors leave `release.json` as it is.

Mapping of errors (:289-297): timeout → NoConnection (Interrupted during a download); TLS failure or body too long → NotGitHub; other HTTP errors → NoConnection; cancellation by the caller passes through.

**LoadKnown**: `release.json` up to 2 MiB, through `Parse` again with the current version; errors warned → null. Any program can write there, so it is good for the hint only.

**DownloadAsync** (:114-138):

1. The update must equal the confirmed one in everything but the notes; if not, GitHub is asked again; still not → Replaced, outdated.
2. One download at a time, waiting for the clean-up.
3. A file of that name with the right size and SHA-256 → done, no progress reported.
4. All own setups and parts in the folder deleted.
5. Request, at most 5 redirects (301, 302, 303, 307, 308; relative ones resolved; each checked by IsAllowedRedirect). No Location, a host not allowed, too many → NotGitHub. 404, 410 → Gone, outdated.
6. Content-Length present and not the size → Changed, outdated, before anything is written.
7. `name.part` at full length at once, so a full drive shows at the start. Read in 128 KiB. More bytes than announced → Changed. Progress whole percent / 100, only when it changes, from 0 on. Fewer bytes → Interrupted. Flush to disk. Another SHA-256 → Changed.
8. Move over the final name. `.part` is deleted in every case.
9. A failing disk (:299-306): HRESULT 0x80070070 or 0x80070027 → "There isn't enough space for the update. Free about {0} MB, then try again." with `(size * 6 >> 20) + 1`; else "The update couldn't be saved. Restart your PC, then try again.". An IO error while reading the network is Interrupted, not this.

**OpenSetupAsync** (:140-157): opened so that others may only read, size and hash checked again, and returned **open**: until it is closed nobody can change, rename or delete it, but it can be started. Wrong → "The downloaded file was changed on this PC, so NaRa didn't open it. Try again to download it anew."; cannot be opened → "The downloaded file can't be opened. A virus scanner may have taken it. Try again to download it anew.". In Rust `OpenOptionsExt::share_mode(FILE_SHARE_READ)`; the default of std shares everything.

**HasNewerSetup**: some file in the folder is named like a setup with a higher version. **RemoveOldFiles**: not while a download holds the folder; deletes `NaRa-Setup-*` and `NEXUS-Setup-*` ending in `.exe` or `.part`, except setups with a higher version (a `.part` never counts as one).

Tests, Updates/UpdateServiceTests.cs: :42 `Asks_once_and_says_only_its_name_and_version`, :52 `What_was_found_is_known_after_a_restart_without_asking`, :72 `Nothing_newer_forgets_what_was_known`, :81 `No_release_is_no_update`, :94 `Refusals_are_explained_and_keep_what_was_known`, :103 `A_sign_in_page_instead_of_an_answer`, :110 `An_answer_without_end_is_dropped`, :117 `No_network`, :124 `A_silent_server_is_given_up`, :134 `Downloads_checks_and_reuses_the_setup`, :157 `What_a_crash_left_behind_is_replaced`, :169 `A_release_and_setup_that_were_planted_are_not_used`, :179 `What_an_earlier_session_found_is_confirmed_once`, :197 `The_caller_is_not_held_up`, :218 `Another_file_than_the_announced_one_is_never_kept`, :226 `Never_reads_more_than_announced`, :241 `A_download_that_ends_early_can_be_tried_again`, :259 `A_download_that_stalls_is_given_up`, :268 `Cancelling_leaves_nothing_behind`, :280 `Redirects_elsewhere_are_not_followed`, :288 `Later_redirects_are_checked_too_and_do_not_go_on_for_ever`, :301 `A_place_that_cannot_be_written_to`, :311 `The_checked_file_cannot_be_exchanged_while_it_is_open`, :326 `A_file_that_was_changed_or_taken_is_not_opened`, :338 `Old_files_go_and_everything_else_stays`. They answer through Updates/FakeGitHub.cs.

### 7.4 UpdateMonitor (Updates/UpdateMonitor.cs, 114 lines)

`Found` · `IsChecking` · `Error` · `Restore` · `Forget` · `CheckIfDueAsync` · `CheckNowAsync` · `TakeAnnouncement` · `Status` · `Changed`. The app looks 3 min after the start and then every 30 min (short, because a timer of a day loses count while the PC sleeps).

- **Due** (:73-79): switched on; `|now − lastUpdateCheck| ≥ 24 h` or never; `|now − last failure| ≥ pause`. Both directions, so a wrong clock blocks nothing.
- **Check** (:81-113): only one at a time, a second returns false. By the user: Error cleared first. `Changed` at the beginning and at the end. Success: if it was automatic and has been switched off meanwhile → forgotten, false. Else Found = result (also null), Error null, pause 0, lastUpdateCheck = now. Failure: pause 1 h, 2 h, 4 h, 4 h…; Found stays; Error only when the user asked (text of UpdateException, else "The check didn't work. Try again later."). Cancelled: nothing.
- **Forget**: known, Error, Found and lastUpdateCheck gone (used when switched off).
- **TakeAnnouncement**: Found once per version, remembered in `announcedUpdate`.
- **Status**: first that applies: "Asking GitHub…"; Error; "Version {0} is ready."; never checked → "This is version {0}."; today → "Version {0} is the newest. Checked today, {1}."; yesterday → "… Checked yesterday, {1}."; else "Version {0} is the newest. Checked {1}, {2}." with `d MMMM`. Time `HH:mm`. Both in `L.Culture`; digits are always ASCII, the month is that of ar-AE in Arabic.

Tests, Updates/UpdateMonitorTests.cs: :58 `Asks_once_a_day`, :78 `Never_asks_by_itself_when_switched_off`, :87 `Switched_off_while_github_answers`, :96 `Failures_are_silent_and_retried_with_growing_pauses`, :113 `A_wrong_clock_does_not_stop_the_checks`, :128 `A_check_by_the_user_says_what_went_wrong`, :142 `A_failed_check_keeps_the_update_that_was_found`, :153 `Each_version_is_announced_once`, :172 `After_the_switch_was_off_the_next_check_does_not_wait_a_day`, :183 `An_automatic_check_is_visible_while_it_runs`, :192 `Texts_for_the_settings_page`.

---

## 8 Uninstalling

Decides what belongs to an app and to nothing else. **The most dangerous part of the port**: a rule that is too strict costs disk space, one that is too loose costs somebody's files. The contract names it: nothing may be removed that the C# version would not have touched. Everything here is pure; the disk and the registry are asked through `IPcView`. What acts on it (`src/Nexus.Windows/Uninstalling/ForceUninstaller.cs`, `PcReader`, `PcView`, `RegistryRemover`, `UninstallPlaces`) belongs to another document.

### 8.1 Records (Uninstalling/Model.cs, 118 lines) — a leaf

<!-- BEGIN verbatim -->
`Uninstalling/Model.cs:5-118`

```csharp
/// <summary>What an installer wrote about an app under "Uninstall" in the registry. Text from strangers: nothing in it is trusted.</summary>
public sealed record UninstallRecord
{
    /// <summary>Full path of the key, starting with HKEY_.</summary>
    public required string Key { get; init; }
    public string? Name { get; init; }
    public string? Publisher { get; init; }
    public string? InstallLocation { get; init; }
    /// <summary>The file of DisplayIcon, without the icon index.</summary>
    public string? Icon { get; init; }
    public string? UninstallString { get; init; }
    public string? QuietUninstallString { get; init; }
    /// <summary>SystemComponent=1: a part of something else that Windows does not list.</summary>
    public bool IsHidden { get; init; }
    public bool NoRemove { get; init; }

    public string KeyName => Key[(Key.LastIndexOf('\\') + 1)..];
}

/// <summary>An App Paths key or a Run value, and the program it starts.</summary>
public sealed record RegisteredProgram(string Key, string? ValueName, string Program);

/// <param name="Target">The program or address it opens; null when only Windows knows.</param>
/// <param name="ProductCode">For shortcuts made by Windows Installer: the product they belong to.</param>
public sealed record ShortcutFact(string Path, string? Target, string? Arguments = null, string? ProductCode = null);

/// <summary>What this PC says about its programs at one moment.</summary>
public sealed record PcFacts
{
    public IReadOnlyList<AppEntry> Entries { get; init; } = [];
    public IReadOnlyList<UninstallRecord> Records { get; init; } = [];
    public IReadOnlyList<RegisteredProgram> AppPaths { get; init; } = [];
    public IReadOnlyList<RegisteredProgram> RunEntries { get; init; } = [];
    public IReadOnlyList<ShortcutFact> Shortcuts { get; init; } = [];
}

/// <summary>The few questions the rules ask the disk and the registry. Read only.</summary>
public interface IPcView
{
    bool Exists(string path);
    bool IsOnFixedDrive(string path);
    /// <summary>The path with 8.3 names such as "PROGRA~1" written out; the same text when there is nothing to write out.</summary>
    string LongPath(string path);
    /// <summary>Where Windows really ends up after following junctions, links and substituted drives; null when that cannot be told.</summary>
    string? RealPath(string path);
    /// <summary>Whether the path or a folder above it is a link of any kind or exists only in the cloud.</summary>
    bool HasLink(string path);
    /// <summary>Full paths of the folders directly inside.</summary>
    IReadOnlyList<string> Folders(string path);
    /// <summary>Full paths of the keys directly inside.</summary>
    IReadOnlyList<string> SubKeys(string key);
}

/// <summary>Another app on this PC, reduced to what tells whether it uses a folder too.</summary>
public sealed record OtherApp(string Name, IReadOnlyList<string> Paths, IReadOnlyList<string> Names, IReadOnlyList<string> Vendors, IReadOnlyList<string> Origins);

/// <summary>
/// Everything known about one app before its uninstaller runs, because that destroys the evidence. It names things;
/// what of them may be offered is decided by <see cref="UninstallPlanner.Leftovers"/>, each time anew.
/// </summary>
public sealed record UninstallPlan
{
    public required string Name { get; init; }
    public required AppEntry Entry { get; init; }
    /// <summary>Why this app is not NaRa's to remove. Everything else is empty then.</summary>
    public string? Refusal { get; init; }
    public string? Program { get; init; }
    /// <summary>Its uninstall records. Several only when they all run the same command.</summary>
    public IReadOnlyList<UninstallRecord> Records { get; init; } = [];
    /// <summary>Null when there is no uninstaller, or its program is gone.</summary>
    public UninstallCommand? Command { get; init; }
    /// <summary>Set for Store apps, which Windows itself removes.</summary>
    public string? PackageFamily { get; init; }
    public string? Folder { get; init; }
    /// <summary>The app's own record points into the folder, so it is not a guess.</summary>
    public bool FolderConfirmed { get; init; }
    /// <summary>Why no folder is named although the app has one.</summary>
    public string? FolderNote { get; init; }
    /// <summary>A single file someone put somewhere. What lies beside it is none of our business.</summary>
    public bool IsLoose { get; init; }
    /// <summary>A web page, script or game that another program starts: that program must stay.</summary>
    public bool IsHosted { get; init; }

    /// <summary>A web page that a browser shows as an app. It is nothing but its shortcuts and its entry in Windows.</summary>
    public bool IsWebApp { get; init; }
    public bool IsGame { get; init; }
    /// <summary>What a folder of this app may be called, reduced to letters and digits.</summary>
    public IReadOnlyList<string> Names { get; init; } = [];
    public IReadOnlyList<string> Vendors { get; init; } = [];
    public IReadOnlyList<OtherApp> Others { get; init; } = [];
    /// <summary>Other entries of the same program, which go with it: Excel with Word.</summary>
    public IReadOnlyList<string> Together { get; init; } = [];
    /// <summary>Windows lists an app of this name, but nothing proves that it is this one.</summary>
    public string? Namesake { get; init; }
}

public enum LeftoverKind { InstallFolder, ProgramFile, Shortcut, UninstallRecord, AppPath, RunEntry, DataFolder, SoftwareKey }

/// <summary>One thing that can be removed.</summary>
/// <param name="Path">A file, a folder, or a registry key starting with HKEY_.</param>
/// <param name="ValueName">Set when only this value of the key is meant.</param>
/// <param name="Ticked">It certainly belongs to the program alone.</param>
/// <param name="MayHoldUserData">Settings, saves or documents may be in it.</param>
public sealed record Leftover(LeftoverKind Kind, string Path, string? ValueName = null, bool Ticked = false, bool MayHoldUserData = false)
{
    public bool IsRegistry => Kind is LeftoverKind.UninstallRecord or LeftoverKind.AppPath or LeftoverKind.RunEntry or LeftoverKind.SoftwareKey;
    public bool IsFolder => Kind is LeftoverKind.InstallFolder or LeftoverKind.DataFolder;

    public bool SameThing(Leftover other) =>
        Kind == other.Kind && string.Equals(Path, other.Path, StringComparison.OrdinalIgnoreCase) && string.Equals(ValueName, other.ValueName, StringComparison.OrdinalIgnoreCase);
}

/// <param name="Notes">What was left alone on purpose, and why, as sentences for the user.</param>
public sealed record LeftoverList(IReadOnlyList<Leftover> Items, IReadOnlyList<string> Notes);
```
<!-- END verbatim -->

### 8.2 PathGuard (Uninstalling/PathGuard.cs, 148 lines)

"May this path ever be offered?" Every method returns the reason for a no (English, translated where shown), null for a yes. Every answer that is not a clear yes is a no.

`ProtectedPlaces`: ProgramRoots, DataRoots, Shared, Sealed, Personal, Users, Profile, AppData; `All` in that order. The real ones: `src/Nexus.Windows/Uninstalling/UninstallPlaces.cs:23-64`.

<!-- BEGIN verbatim -->
`Uninstalling/PathGuard.cs:32-55`

```csharp
public const string Unclear = "its location is not clear";
public const string Windows = "it belongs to Windows";
public const string SharedFolder = "other programs use that folder too";
public const string Yours = "it is among your own files";
public const string Drive = "it is on a removable or network drive, or on one that is not connected";
public const string Link = "it is a link to another place, or in the cloud";
public const string TooHigh = "the folder is directly on the drive, where anything could be in it";

private static readonly HashSet<string> WindowsFolders = new(StringComparer.Ordinal)
{
    "windowsapps", "modifiablewindowsapps", "windowspowershell", "internet explorer", "reference assemblies", "msbuild", "dotnet", "microsoft.net",
    "uninstall information", "installshield installation information", "microsoft update health tools", "common files",
};

private static readonly HashSet<string> NeverInside = new(StringComparer.Ordinal)
{
    "windowsapps", "$recycle.bin", "system volume information", "package cache", "windows.old", "$windows.~bt", "$windows.~ws", "winsxs",
};

private static readonly HashSet<string> Devices = new(StringComparer.OrdinalIgnoreCase)
{
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
};
```
<!-- END verbatim -->

**Canonical(path)** (:61-75) — the one plain spelling, or null:

1. Blank → null. `/` → `\`. A leading `\\?\` cut off (once, exact).
2. Must begin with ASCII letter, `:`, `\`. After those first two characters: no character below space, none of `:*?"<>|`.
3. Two `%` anywhere → null (a variable). One is fine ("100% real").
4. Parts between `\`, empty ones dropped. Each: last character not `.` or space, first not a space, and the text before its first `.`, end trimmed, not a device name (any case; `nul.txt` too).
5. `X:\` with an upper-case drive + the parts joined. No `\` at the end; a drive alone is `X:\`.

**RefuseText(path, places, personal)** (:119-138), first that applies:

| # | Test | Reason |
|---|---|---|
| 1 | null, or Canonical(path) is not exactly the path | Unclear |
| 2 | 3 characters or fewer | TooHigh |
| 3 | IsWindows; or the first folder is `windows`, `recovery`, `perflogs`, `boot`; or any part in *NeverInside* | Windows |
| 4 | last part `steamapps`, or `common` below `steamapps` | SharedFolder |
| 5 | the path **is or contains** any protected place (all of them, also the personal ones) | SharedFolder |
| 6 | inside a Sealed place | Windows |
| 7 | inside a place of `personal` | Yours |
| 8 | inside Users: not inside Profile (or no Profile) | Yours |
| 9 | inside Users, `personal` given, and not inside AppData (or none) | Yours |

Parts are compared lower-case, after `PathRules.Normalize`.

**IsWindows(path, places)** (:78-84): in the Windows folder of any drive; or under a program root, below a first folder that begins with `windows ` (with the space) or is in *WindowsFolders*; or any part `windowsapps`.

**RefuseOnDisk(path)** (:140-145): not on a fixed drive → Drive; LongPath is another path → Unclear; HasLink, no RealPath, or RealPath elsewhere → Link.

| Method | Rules |
|---|---|
| `Refuse` | RefuseText with Personal, then OnDisk |
| `RefuseProgramFile` | RefuseText **without** Personal (a file on the desktop is allowed; 5 still protects the folders themselves), then OnDisk |
| `RefuseInstallFolder` | RefuseText with Personal; fewer than 3 parts → TooHigh ("D:\Games\App" yes, "D:\App" no); OnDisk |
| `RefuseGoneFolder` | the same by name; then only the fixed drive |
| `RefuseDataFolder(names, vendors)` | `Refuse`; the folded folder name must be in names, else Unclear; parent is a data root → yes; parent's folded name in vendors and **its** parent a data root → yes; else Unclear |

Tests, Core/UninstallRuleTests.cs: :63 `Unclear_paths_are_never_accepted`, :74 `One_folder_has_one_spelling`, :89 `Protected_folders_are_never_offered` (about 60 paths, :77-88), :98 `Folders_of_apps_are_fine`, :101 `Links_and_other_drives_in_disguise_are_refused`, :114 `Data_folders_need_the_app_s_own_name_right_below_a_data_root`, :128 `A_program_file_may_be_personal_but_not_part_of_windows`.

### 8.3 RegistryGuard (Uninstalling/RegistryGuard.cs, 46 lines)

`Allows(item, places)`. A path is *plain* without control characters, `[` and `]` (they would become lines of a .reg file).

- UninstallRecord, AppPath: no value name; plain; exactly one key below one of the places (ignoring case), its name not blank.
- RunEntry: value name not blank, without control characters; the key **is** one of the Run places.
- SoftwareKey: no value name; plain; below `Software`, one or two parts, none empty and none (any case) of:

<!-- BEGIN verbatim -->
`Uninstalling/RegistryGuard.cs:17-20`

```csharp
private static readonly HashSet<string> NeverSoftware = new(StringComparer.OrdinalIgnoreCase)
{
    "Microsoft", "Classes", "Policies", "Wow6432Node", "RegisteredApplications", "Clients", "ODBC", "Windows", "WindowsRuntime", "AppDataLow", "Netscape", "Khronos", "OpenSSH", OwnName.Now, OwnName.Before,
};
```
<!-- END verbatim -->

  (`OwnName.Now` = NaRa, `OwnName.Before` = NEXUS; add the name of the Rust version.)
- Other kinds: no.

Tests: Core/UninstallRuleTests.cs:145 `Keys_of_one_app_are_fine`, :157 `Everything_else_is_not`.

### 8.4 RegFile (Uninstalling/RegFile.cs, 29 lines) — a leaf

Header `Windows Registry Editor Version 5.00` + CRLF. `\` → `\\`, then `"` → `\"` in names and texts; key paths are written as they are.

- `Value(key, name, text, expandable)`: header, empty line, `[key]`, `"name"=data`, each with CRLF. Not expandable and no control character → `"text"`. Else `hex(2):` for expandable, `hex(1):` otherwise: the UTF-16 LE bytes of text + NUL, lower-case hex, comma between, **no line breaks**.
- `Removal(items)`: header, then per item an empty line and `[-key]`, or `[key]` and `"value"=-`.

Test: Core/UninstallRuleTests.cs:160 `Reg_files_cannot_be_led_astray_by_names`.

### 8.5 UninstallCommand (Uninstalling/UninstallCommand.cs, 92 lines)

`(target, arguments?, isAddress)`, compared by value, with case.

<!-- BEGIN verbatim -->
`Uninstalling/UninstallCommand.cs:81-91`

```csharp
[GeneratedRegex(@"^[a-z][a-z0-9+.\-]+://\S", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex Address();

[GeneratedRegex(@"\.(?:exe|com|bat|cmd)(?=\s|$)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex ProgramEnd();

[GeneratedRegex(@"\{[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\}", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex Guid();

[GeneratedRegex(@"[/-]i(?=\s*\{)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex InstallSwitch();
```
<!-- END verbatim -->

**Parse(text, systemFolder, fileExists)** (:10-25):

1. Trim. Empty or with a control character → null.
2. An address (`word://x`) → itself, or null with a space or a `"` in it.
3. *Split*: begins with `"` → up to the next `"` (not directly after), must be found; the rest trimmed. Else every place where `.exe`, `.com`, `.bat`, `.cmd` is followed by white space or the end, from left to right: the first text up to there that is a file. Else the first word (up to a space), if it has no `\`.
4. *Locate*: without `\` and `/` the name is taken **only from the system folder**, with `.exe` if it has no extension. Then Canonical, and the file must exist. So "C:\Program Files\…" is never tried as "C:\Program".
5. Program called `msiexec`: no product code in the arguments → null. First `/i` or `-i` before `{` → `/X`. Target always `systemFolder\msiexec.exe`.
6. Blank arguments: null in the end (but not for msiexec, which has some).

**ProductCode(text)**: the first `{guid}` in upper case. **ProgramOf(text)** (:31-37): without asking the disk: in quotes the inside, else up to the first *program end*, else the whole text; Canonical; null for addresses and bare names.

**Quiet(record, visible, …)** (:43-51): visible is Windows Installer → its arguments + ` /passive /norestart`. Else parse the quiet command; nothing or an address → visible. That is Windows Installer → `/X{code} /passive /norestart`. Key name ends in `_is1` (Inno Setup, any case) and no `/NORESTART` in it (any case) → added. Never `/qn`: it could not ask for permission.

Tests: Core/UninstallRuleTests.cs:180 `Commands_are_split_into_program_and_arguments`, :185 `What_cannot_be_started_safely_is_no_uninstaller`, :188 `Addresses_stay_as_they_are`, :191 `Unattended_runs_use_the_quiet_command`, :204 `Without_a_quiet_command_the_visible_one_runs`, :211 `Inno_Setup_is_told_not_to_restart_the_PC`.

### 8.6 OwnNames (Uninstalling/OwnNames.cs, 38 lines)

<!-- BEGIN verbatim -->
`Uninstalling/OwnNames.cs:9-37`

```csharp
private const int ShortestName = 4;

// Names that many programs give to their files and folders, and names of companies with more than one product.
private static readonly HashSet<string> Generic = new(StringComparer.Ordinal)
{
    "application", "applications", "programs", "program", "launcher", "setup", "install", "installer", "uninstall", "uninstaller", "update", "updater", "client", "player", "studio",
    "games", "game", "common", "data", "appdata", "cache", "temp", "logs", "config", "settings", "backup", "backups", "user", "users", "public", "system", "tools", "tool", "utility",
    "utilities", "test", "desktop", "service", "services", "server", "manager", "helper", "main", "start", "home", "code", "editor", "browser", "viewer", "agent", "assistant", "music",
    "video", "photos", "pictures", "documents", "downloads", "projects", "files", "file", "help", "info", "monitor", "control", "remote", "driver", "drivers", "runtime", "engine",
    "portable", "portableapps", "software", "freeware", "misc", "stuff", "utils", "shared", "suite", "chocolatey",
    "python", "pythonw", "java", "javaw", "node", "nodejs", "electron", "perl", "ruby", "unity", "unrealengine", "packages", "programdata", "desktopapp", "default", "local", "roaming",
    "microsoft", "windows", "google", "apple", "adobe", "nvidia", "nvidiacorporation", "intel", "autodesk", "corsair", "logitech", "logi", "razer", "asus", "gigabyte", "realtek",
    "mozilla", "oracle", "jetbrains", "github", "valve", "electronicarts", "ubisoft", "epic", "epicgames", "riotgames", "rockstargames", "blizzard", "blizzardentertainment", "samsung", "sony",
    "lenovo", "dell", "amazon", "meta", "facebook", "tencent", "netease", "bytedance", "openai", "anthropic", "programfiles", "onedrive", "startmenu", "fonts", "history", "identities", "connecteddevicesplatform",
};

/// <summary>The names worth looking for, out of an app's name, its folder and its program file.</summary>
public static IReadOnlyList<string> For(params IEnumerable<string?> names) =>
    [.. names.OfType<string>().SelectMany(n => new[] { AppNames.Fold(n), AppNames.Key(n).Base }).Where(IsTelling).Distinct(StringComparer.Ordinal)];

public static bool IsTelling(string folded) =>
    folded.Length >= ShortestName && !Generic.Contains(folded) && !folded.All(char.IsDigit) && !PathRules.IsStructuralFolder(folded);

/// <summary>"Discord Inc." and "Discord": a company with and without its legal form.</summary>
public static IReadOnlyList<string> VendorNames(params IEnumerable<string?> vendors) =>
    [.. vendors.OfType<string>().SelectMany(v => new[] { AppNames.Fold(v), AppNames.Fold(LegalForm().Replace(v, "")) }).Where(v => v.Length > 1).Distinct(StringComparer.Ordinal)];

[GeneratedRegex(@"[\s,]+(?:inc|llc|ltd|limited|gmbh|ag|corp|corporation|company|co|s\.?r\.?o|s\.?a|b\.?v|pty|foundation|software|technologies|technology|the)\b\.?(?=[\s,.]|$)|\(.*\)|\.$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex LegalForm();
```
<!-- END verbatim -->

*Telling*: at least 4 units, not generic, not only digits (Unicode decimal), not a structural folder name (`PathRules.IsStructuralFolder`). `For` keeps the order of first appearance. In `LegalForm` all matches are replaced, in one pass.

Tests: Core/UninstallRuleTests.cs:220 `Common_words_are_not_an_app_s_own_name`, :223 `Own_names_and_makers_are_compared_without_ornament`.

### 8.7 UninstallPlanner (Uninstalling/UninstallPlanner.cs, 452 lines)

`new(places, registry, pc, systemFolder)` · `Offers(entry)` · `IsWindowsPackage(family)` · `Plan(entry, name, facts) → UninstallPlan` · `Leftovers(plan, now) → items, notes` · `RefuseNow(item, plan)` · `IsStillInstalled(plan, records)`.

<!-- BEGIN verbatim -->
`Uninstalling/UninstallPlanner.cs:16-28`

```csharp
private static readonly HashSet<string> ScriptHosts = new(StringComparer.OrdinalIgnoreCase)
{
    "python", "pythonw", "py", "pyw", "java", "javaw", "node", "ruby", "perl", "electron", "wscript", "cscript", "powershell", "pwsh", "cmd", "conhost", "mshta", "rundll32", "autohotkey", "dosbox", "scummvm", "retroarch",
};

// Found in program folders of apps that keep the user's work next to the program.
private static readonly HashSet<string> UserDataFolders = new(StringComparer.Ordinal)
{
    "userdata", "users", "saves", "save", "savegames", "savedgames", "saved", "profiles", "profile", "projects", "memcards", "sstates", "documents", "mydocuments", "backups", "backup", "worlds",
    "roms", "screenshots", "recordings", "videos", "mods", "portableconfig",
    // Databases ("PostgreSQL\16\data"), portable editions, launchers that install games into their own folder, virtual machines.
    "data", "database", "databases", "games", "virtualmachines", "vms", "workspace", "workspaces", "myprojects", "myfiles", "captures", "capture", "output", "downloads", "library", "www", "htdocs",
};
```
`Uninstalling/UninstallPlanner.cs:444-451`

```csharp
private static string? SteamId(AppEntry entry) =>
    entry.Keys.FirstOrDefault(k => k.StartsWith("steam:", StringComparison.Ordinal)) is { } key && key.Length > 6 && key.AsSpan(6).IndexOfAnyExceptInRange('0', '9') < 0 ? key[6..] : null;

[GeneratedRegex(@"[a-z]:[\\/][^""*?<>|]*", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex AbsolutePath();

[GeneratedRegex(@"^(?:windows\.|MicrosoftWindows\.|Microsoft\.Windows\.(?!Photos_|DevHome_)|Microsoft\.(?:WindowsStore|StorePurchaseApp|DesktopAppInstaller|SecHealthUI|UI\.|VCLibs|NET\.|WindowsAppRuntime|WinAppRuntime|LanguageExperiencePack|AAD\.|AccountsControl|LockApp|CredDialogHost|Win32WebViewHost|ECApp|AsyncTextService|BioEnrollment|WebpImageExtension|HEIFImageExtension|HEVCVideoExtension|VP9VideoExtensions|WebMediaExtensions|RawImageExtension|XboxIdentityProvider|GamingServices)|NcsiUwpApp|E2A4F912)", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
private static partial Regex WindowsPackage();
```
<!-- END verbatim -->

**Helpers**

- *Plain(path)* (:375): trim, trim `"`, Canonical; with a `~` in it: LongPath, Canonical again. (Trim happens before the quotes, not after.)
- *Product(program)* (:379): `PathRules.ProductFolder` in the spelling of the program's path; null for loose files.
- *Folder names(folder)* (:382): its name, and if that is structural ("Application", "bin") also that of its parent, unless the parent is a drive.
- *Vendor folder(product)* (:392): the first folder below the first program or data root that holds it, if there is one more below.
- *Named like(folder, names)* (:404): folded folder name begins with a folded name or name base of 3+ units.
- *Hand-placed* (:412): sources only Manual and Desktop, and no origin beginning `HKEY_`.
- *Hosted* (:414-420): `IdentityKeys.IsHostedApp` (web app of a browser); or program is a script host with arguments in which an absolute path (pattern above) lies outside the product folder of the host, or its own folder if there is none.
- *Guest* (:426-433): hosted; or, not a Steam game, with meaningful arguments left, a name of its own, and no record of the same name whose install folder holds the program. "Name of its own" fails if a folder name of the product or the stem of the program, folded, equals the folded name of the app, or is telling and contained in it, or contains it while that is telling.
- *Namesake* (:435): same name base. *Steam id* (:444): from the first key `steam:` + ASCII digits.

**Offers** (:31-39): not NaRa, no helper, no system tool; target is not a copy of NaRa (`OwnName.IsOwnProgram`: named like it, and company NaMoha, none given, or unreadable; the only question to the disk that does not go through `IPcView`); packaged → not a Windows package; Steam → yes; else the target has a plain path that is not in the Windows folder and without `\WindowsApps\`.

**Plan** (:46-92), first refusal wins:

1. Not offered → "It is a part of Windows or of another program, so NaRa can't uninstall it."
2. Packaged → only family and *together* = names of the other entries of that family (ignoring case).
3. Program part of Windows → as 1. No program and no Steam id → "Its location is not clear, so NaRa can't uninstall it."
4. *Matches* (below). Any with NoRemove, or some but all hidden → "Its maker does not allow it to be uninstalled."
5. Records: the visible matches, if all have the **same command** (trimmed, ignoring case, not blank) as the first; else none. Two different uninstallers are one too many.
6. *Loose*: not guest, not Steam, no matches at all, and hand-placed or outside all program and data roots.
7. Command: the first record whose command parses; else for Steam `steam://uninstall/{id}`.
8. Folder, unless guest or loose: *Own folder*.
9. *Companions* among the other entries; `product` = folder or product of the program.
10. Names (none for guests): `OwnNames.For`(record names, app name, folder names of product, stem of the program). Vendors: `VendorNames`(publishers of records and app, vendor folder unless loose). Web app: guest with a web-app id. Game: Steam or kind Game.
11. Namesake, only without records, Steam or guest; first that exists: visible match with the same name base; visible match whose name contains that of the app; first visible match; any visible record of the PC with the same name base.

**Matches** (:95-126):

- Steam: records with key `Steam App {id}`. Web app: records with the same web-app id in the command. Other hosted ones: none. Guest: namesakes whose command starts the same program.
- Else a record is about the app, first answer wins:
  1. Steam game or web app → no.
  2. A shortcut of the app has the product code that is the key name or in the command → yes.
  3. *location* = plain install folder; *holds* = program is under it; *elsewhere* = given, does not hold, exists, and is not under the product folder.
  4. Not elsewhere, and its icon is the program → yes.
  5. Holds, and the app has that key among its origins → yes.
  6. No product folder → no.
  7. Holds, and location is the product folder, below it, or *named like* the app or the record → yes.
  8. Location exists and does not hold → no.
  9. Icon or program of the command under the product folder → yes; else no.

**Own folder** (:132-181) → (folder, confirmed, note):

- Steam: plain install folder of the entry, else of the first record, only if directly below `…\steamapps\common`; confirmed if there are records. Else none, without a note.
- Each record with an install folder, in order: not plain, or `RefuseGoneFolder` says Unclear, Windows, SharedFolder or Yours (**not** Drive or TooHigh) → none, "its installer gives {0} as its folder, which is not a folder of its own" and nothing else is tried. It is the *vendor's folder* → none, "{0} is the folder of its maker, not its own". Holds the program: *its own* → confirmed, else none, "nothing proves that {0} is its own folder". Does not hold → remember *elsewhere*, next.
- Then the product folder: none → nothing, no note. The vendor's → note. *Confirmed* if nothing was elsewhere and an icon or command of a record lies in it. Not confirmed and not *named like* the names or the program, or not *its own* → note. Else (folder, confirmed).
- *Its own* (:161-172): take the parent instead if the name is structural and the parent is no program root. Yes if a telling name (names, program stem) begins the folder name, or a telling folder name begins one of them; or a name (whole or base) equals it; or it is under a program root and the folder name is telling or it is not directly in the root.
- *Vendor's* (:176-180): folder name is one of the vendor names and not the name of the app.

**Companions** (:183-190) go together with the app. Never for a guest, packaged, without program, or hosted. Helper: there are records, and it is in the product folder. If there are records and the other has matches: they share a key. Same program → yes. Else same folder, `Publishers.Same`, and not hand-placed.

**Others** (:192-218), what protects folders and names: all entries that are not the app, a companion or a helper, with program and install folder, names and vendors; then all records of the PC except its own ones, and except hidden ones whose key is a product code of its commands; their paths longer than 3 units.

**Leftovers** (:226-333), always worked out for the PC as it is now, before showing and again before removing. A refused or packaged plan → nothing. The list is built in this order:

1. *Taken* = paths of all others that exist (others of the plan + the records of **now**).
2. FolderNote → "Its folder is left alone: {0}."
3. Install folder: gone → RefuseGoneFolder; there → RefuseInstallFolder, then a tenant (a taken path is or is in it) → "other programs use that folder too". A reason → note "{0} is left alone: {1}.", and the folder counts as unknown from here. Else, if there: ticked only if confirmed, under a program root, and without data; `mayHoldUserData` if it holds data or is not under a program root. *Data*: a game, or *may hold work*.
4. Loose program that exists: RefuseProgramFile → note; tenant → "{0} is left alone: other apps are started with it too."; else item, ticked if `.exe` and `Refuse` allows it (so not in a personal folder); not `.exe` → may hold user data.
5. *leaves* = something is ticked so far, or the program (else the folder) does not exist while its drive is a fixed one that is there.
6. Shortcuts, not among the origins of the others, that are its own; ticked = leaves.
7. Records of the plan that still exist with the same command; App Paths; Run entries of its own files; each allowed by RegistryGuard and not listed yet; ticked = leaves.
8. Names no other app has as a name or vendor. If any are left: data folders in each data root, then keys below Software. For each folder there: its folded name is one of the names → itself; else is a vendor → the folders in it that have one of the names. Data folders: skipped if it is the home, is in it, or contains it while it exists; RefuseDataFolder (with those names) and no tenant. **Never ticked**, may hold user data.

*Its own file* (:292-296): not hosted, plain, not taken, and the program or in the folder. *Its own shortcut* (:298-309): an origin of the app without a target only if its product code is the key name of a record; for a guest only an origin that starts the same program with the same meaningful arguments; else has a target, and: opens the Steam game, or is its own file and not a hosted app.

**May hold work** (:336-350): breadth first, 3 levels: a folder whose folded name is in *UserDataFolders*, or more than 3000 folders seen → yes.

**RefuseNow** (:353-360): PathGuard by kind once more; shortcuts null; registry kinds RegistryGuard or Unclear.

**IsStillInstalled** (:363-370): had records and none of the keys is there → no. Else the program (or folder) exists; for guests, or without either, whether a record is there.

*Names* (*together*): no helpers, not the name of the app itself, distinct and sorted culture-aware ignoring case.

Tests, Core/UninstallPlannerTests.cs: :39 `An_installed_app_is_found_with_all_its_parts`, :63 `Office_apps_find_the_uninstaller_they_share`, :85 `After_its_uninstaller_ran_only_what_is_left_is_listed`, :99 `Still_installed_means_program_and_record`, :112 `Windows_nexus_and_helpers_are_not_offered`, :128 `An_app_whose_maker_forbids_it_is_refused`, :141 `A_hostile_install_location_leads_to_no_folder_at_all`, :151 `A_hostile_location_stays_harmless_when_the_program_is_gone`, :160 `The_same_name_alone_does_not_connect_a_record`, :171 `A_product_code_in_its_shortcut_connects_a_record`, :179 `Two_different_uninstallers_for_one_program_are_one_too_many`, :188 `An_uninstaller_that_is_gone_is_no_uninstaller`, :200 `A_folder_with_another_app_in_it_is_left_alone`, :209 `A_record_that_appeared_since_the_plan_protects_the_folder_too`, :218 `The_folder_of_a_maker_is_not_the_app_s`, :227 `A_folder_only_the_program_points_to_is_named_but_not_ticked`, :236 `Folders_that_may_hold_work_are_not_ticked`, :249 `Data_another_app_could_own_is_not_listed`, :257 `Links_in_place_of_folders_are_not_followed`, :267 `A_loose_program_is_only_its_file`, :277 `A_web_app_never_takes_its_browser_along`, :299 `A_steam_game_goes_through_steam_and_keeps_its_folder_unticked`, :311 `Entries_of_the_same_program_are_named`, :321 `Store_apps_have_no_leftovers_step`. Core/UninstallHostileTests.cs: :39 `A_game_started_by_a_launcher_does_not_take_the_launcher_along`, :66 `An_add_on_with_the_picture_of_the_program_is_not_its_uninstaller`, :76 `Arguments_alone_do_not_make_an_app_a_guest`, :88 `A_program_folder_with_work_in_it_is_never_ticked`, :99 `A_folder_for_many_programs_is_not_offered`, :108 `A_program_with_a_common_name_does_not_own_a_common_folder`, :116 `A_folder_of_its_own_on_another_drive_is_offered_unticked`, :126 `Only_a_program_is_ticked_not_a_script_or_document`, :133 `A_loose_program_that_others_run_on_stays`, :147 `A_program_on_a_missing_drive_is_not_gone`. The memory-only PC of the tests (Core/UninstallRuleTests.cs:8-58) should be ported first and then used for random comparisons with the C# version, as was done for the search.

End to end, with real files and keys of their own: Windows/ForceUninstallerTests.cs, for the modules here :65 `Ticked_things_go_to_the_bin_and_the_rest_stays`, :98 `What_changed_since_the_list_was_made_is_left_alone`, :224 `Entries_of_the_whole_pc_are_removed_in_one_import`, :238 `Refused_rights_leave_the_entries_where_they_are`, :247 `Without_a_backup_nothing_is_removed`.

### 8.8 UninstallBatch (Uninstalling/UninstallBatch.cs, 39 lines)

`From(plans, burn) → plans, kept`. Per plan, in order: refusal → kept with it. Not burning, not packaged, no command → kept with *SeenElsewhere* or "It has no working uninstaller. “Burn” can look for its files.". Same program as one already taken → merged: the later one takes its place only if the earlier has no command. Else added.

`SeenElsewhere(plan)`: no command but a namesake → "Windows also lists “{0}”, which may be this app. Try to uninstall it in Windows Settings under Apps first."

`IsSameProgram(a, b)`: one packaged → families equal ignoring case; a shared record key; equal commands (not null); else both not hosted and the same program path.

Tests, Core/UninstallBatchTests.cs: :17 `What_NaRa_may_not_remove_stays_and_says_why`, :25 `Without_an_uninstaller_only_burning_helps`, :35 `What_Windows_lists_under_a_similar_name_is_said`, :43 `Programs_of_one_uninstaller_are_asked_once`, :51 `Apps_that_only_share_a_host_are_not_the_same`.

### 8.9 BurnRules (Uninstalling/BurnRules.cs, 19 lines)

When an icon burns: only if the app itself goes. *Home*: none for hosted ones, else program, else folder.

- `WillGo(plan, chosen, listed, exists)`: no home → web app and everything listed was chosen. Else home does not exist, or an InstallFolder or ProgramFile was chosen that is it or holds it.
- `IsGone(plan, removed, listed, exists)`: something was removed, and home does not exist; without home: web app and everything was removed.

Tests, Core/ReclaimedTests.cs: :70 `Only_a_program_that_goes_burns`, :83 `Web_apps_burn_with_their_last_shortcut_although_the_browser_stays`, :93 `A_game_that_a_launcher_starts_does_not_burn_with_its_shortcuts`.

### 8.10 Reclaimed (Uninstalling/Reclaimed.cs, 56 lines)

`From(places, binned)`: a place without before or after → null. Total = sum of `max(0, before − after)`. Each thing in the bin: *new* if it is not one of the places or in one. Known size → added to the bin part, and to the total if new. Unknown size → null if new, else the bin part is unknown. Bin part at most the total.

`Sum(all)`: empty, or one null → null. Total added; bin part null if one is.

`Sentence` (sizes by `ByteSize.Text`, compared as texts), first that applies: total ≤ 0 → null; bin unknown → "{0} burned. What went to the Recycle Bin is free once you empty it."; bin 0, or total − bin reads the same as total → "{0} burned, and that space is free again."; bin reads the same as total → "{0} burned. That space is free once you empty the Recycle Bin."; else "{0} burned. {1} of it is in the Recycle Bin, and free once you empty it."

*ByteSize* (ByteSize.cs): ≥ 1 GiB one decimal "GB", ≥ 1 MiB none "MB", else `max(1, bytes >> 10)` "KB". So 1023.9 MiB is "1024 MB". **.NET** custom formats round half away from zero ("0.25" → 0.3), Rust's `{:.1}` rounds the exact binary value, ties to even: 1.25 GiB is "1.3 GB" in C# and "1.2" in Rust. The decimal sign is that of the region (1.3).

Tests, Core/ReclaimedTests.cs: :12 `What_the_uninstaller_deleted_is_free_and_the_bin_is_not`, :27 `It_is_said_in_one_sentence`, :30 `Where_things_went_is_not_guessed`, :39 `Half_a_measurement_says_nothing`, :47 `What_stays_or_grows_does_not_count`, :54 `Things_that_turned_up_later_are_counted_once`, :102 `Several_apps_are_added_up_only_when_all_are_known`.

---

## 9 Fire

The burning icon of NaRa, painted in software. All three are leaves.

### 9.1 FireFilm (Fire/FireFilm.cs, 88 lines)

Format: 2.11. `Read(stream)`: fewer than 4 bytes or version ≠ 1 → "Not a film of fire"; a number out of its range → "A film of impossible size"; ends too early → "The film ends too early" (all InvalidDataException). **.NET** reports broken zlib data as InvalidDataException too. `Open(path)`: one film shared by all flames for as long as one of them keeps it (weak reference → `Weak`). `Frame(strength, frame)`: side² bytes.

`Halved()`: side/2; each point = (4 points + 2) / 4, integer.

### 9.2 FirePainter (Fire/FirePainter.cs, 115 lines)

`new(film, side, plate)` · `Paint(pixels, moment, strength) → painted`. Pixels `0xAARRGGBB`, premultiplied. No allocation per picture.

1. Side ≤ 0 → error. Film side ≥ 2 × side → the halved film (once only).
2. Colors: with plate alpha 255; without, alpha = the largest of red, green, blue.
3. `Paint`: strength clamped to 0–1; frame = trunc(fraction of moment × frames) mod frames. Same frame as the last picture and strength changed by less than 0.01 since then → false, nothing painted.
4. Below 0.5 squeezed: calm = max(0, 1 − strength / 0.5); height = 1 − calm·0.34, width = 1 − calm·0.14. For pixel i, at = (i + 0.5) / side: column 0.5 + (at − 0.5) / width; row 0.88 + (at − 0.88) / height. Outside 0–1 → color 0. Else p = clamp(at·filmSide − 0.5, 0, filmSide − 1), from = min(trunc p, filmSide − 2), part = round((p − from)·256).
5. Above 0.5 mixed: mix = round(max(0, strength − 0.5) / 0.5 · 256); strength 0 of the film with its **last** strength.
6. Per row: `(n₁(256−mix) + w₁·mix)(256−part) + (n₂(256−mix) + w₂·mix)·part >> 8`; per pixel `h[from](256−part) + h[from+1]·part >> 16` → color. The shift comes **after** the sum. Fits in 32 bits signed.
7. Plate: corners with radius 0.23·side cut with an edge of one pixel (:94-110): each part × cover, truncated.

`Math.Round` rounds ties to even: `f64::round_ties_even`. The constants are written as `1 − calm·(1 − 0.66)` and `1 − 0.12`; keep the order of the operations to get the same bits.

Tests, Core/FireTests.cs: :12 `The_film_of_NaRa_burns_higher_and_brighter_with_its_strength`, :40 `The_same_picture_is_painted_once`, :54 `The_plate_is_opaque_except_for_its_round_corners`, :66 `Something_else_is_not_a_film`, :69 `A_film_may_have_one_strength_and_any_size`.

### 9.3 FlameMood (Fire/FlameMood.cs, 47 lines)

`Feel(load 0–1)` · `Relax()` · `Step(seconds)` · `Strength` (begins 0.5) · `Moment` (begins 0).

- Feel: aim = clamp((load − 0.05) / 0.75, 0, 1); taken if exactly 0 or 1, or at least 0.06 from the aim now. Relax: aim 0.5.
- Step: seconds clamped to 0–0.25; strength += (aim − strength)·(1 − e^(−3·seconds / T)), T = 2 s rising, else 8 s. Then the loop: strength < 0.5: 3.2 → 2.4 s, else 2.4 → 1.7 s, linear; moment = (moment + seconds / loop) mod 1.

Tests, Core/FlameMoodTests.cs: :13 `It_flares_up_in_two_seconds_and_calms_down_in_eight`, :35 `Small_changes_are_left_alone`, :54 `Every_load_has_a_strength`, :66 `A_wild_fire_moves_faster_and_a_pause_does_not_make_it_jump`.

---

## 10 Localization

### 10.1 Arabic (Localization/Arabic.cs, 52 lines; Arabic.json, 831 lines) — a leaf

`Arabic.json`, built into the program: `{ "texts": { English: Arabic } (787), "counts": { English plural: [5 forms] } (38) }`. The file can be copied unchanged. Placeholders are only `{0}`, `{1}`, `{2}`, without format or doubled braces (checked over the whole file).

- `Text(english)`: the translation or the English text itself.
- `Count(plural, n)`: form by `Form(n)`: 1 → 0; 2 → 1; n mod 100 in 3–10 → 2; ≥ 11 → 3; else 4 (0, 100, 101, 102, 200). Unknown → the English plural.
- `Fill(text, values)`: each value that is **text** becomes U+2068 + value + U+2069; if its first letter (`char.IsLetter`) lies outside U+0590–U+08FF, the value gets U+200E on both sides inside that. Numbers go in bare. If the result begins with U+2068 or an ASCII digit, U+200F is put in front. These invisible characters are part of what is compared.

Which values are text matters: a version or a size passed as text is isolated, a count is not. `L.T(text)` **without** values does not go through formatting at all, so braces would stay.

### 10.2 L (Localization/L.cs, 45 lines)

`Use(language)` once before the first text · `Resolve(language)` · `T(text, values…)` · `N(n, one, many, more…)` · `IsArabic` · `Culture`.

System → Arabic if the display language of Windows has the two-letter code `ar`, else English. `N`: {0} is n; English takes `one` only for exactly 1. `Culture`: ar-AE (Gregorian; ar-SA is not) or invariant. A null value becomes empty text.

Dates: month names of ar-AE come from the ICU data of Windows. Record the 12 names from the C# version instead of trusting a crate.

Tests, Core/TranslationTests.cs: :43 `Every_text_in_the_sources_is_translated`, :52 `Nothing_is_translated_that_no_longer_exists`, :62 `Translations_are_Arabic_and_use_the_same_values`, :81 `Arabic_plurals`, :84 `Names_keep_their_direction_inside_a_sentence`, :94 `English_stays_as_it_is_written`. The first two read the C# and XAML sources with patterns; the port needs a counterpart for its own sources, with the list of texts that are only used through a variable (:26-40).

---

## 11 Dependencies, leaves, order

State of `nara-rust` when this was written: search, `chars`, `pattern`, `model` (apps, categories, launch, moment) and `discovery` (digest, keys, names, paths, publishers) exist, some of it still in progress.

| Module | Needs |
|---|---|
| Localization, AppVersions, FireFilm, FirePainter, FlameMood, RegFile, StoreShelf, ReleaseNotes, records of 8.1 | nothing of NaRa (ReleaseNotes: `pattern`) |
| StoreErrors, StoreRanking, StoreQueue, ByteSize | L (Queue: IAppStore, Log) |
| DiaryQuery, StoreSearch | search; StoreSearch also Arabic, StoreShelf |
| JsonFile, DocumentStore | Log |
| ReleaseFeed | ReleaseNotes, Log |
| SettingsService | DocumentStore, HexColor, HotkeyGesture, ReleaseFeed.ParseVersion |
| PackRules | StoreShelf, HexColor, L |
| PackTemplates; PackFile; PackLibrary | StoreShelf; PackRules, JsonFile; PackRules, DocumentStore |
| PackCollector, BackupService | the library service; Backup also settings, packs, PathProbe.IsOnServer |
| UpdateService; UpdateMonitor | ReleaseFeed, OwnName, paths; settings, L |
| DiaryRules; PcDiary | AppVersions, names, paths, keys, publishers, PathProbe, LibraryQuery.IsNexus; DocumentStore |
| PathGuard; OwnNames | paths, names |
| UninstallCommand; RegistryGuard | PathGuard; OwnName |
| UninstallPlanner | all of the above in 8, keys, publishers, OwnName, L |
| UninstallBatch, BurnRules; Reclaimed | plan, paths; ByteSize |

Settings and updates point at each other in C# (settings use ParseVersion, the monitor uses settings); put ParseVersion into a small module of its own.

**Leaves**: Localization, AppVersions, Fire (three), RegFile, StoreShelf, ReleaseNotes; next to them StoreErrors, StoreRanking, StoreQueue, DiaryQuery, JsonFile.

**Proposed order**

1. Localization (every text needs it), ByteSize, OwnName, paths, Log.
2. JSON, JsonFile, DocumentStore, with files recorded from the C# version: good, cut off, from a newer schema, with wrong values.
3. Leaves without risk: Fire, AppVersions, StoreShelf, StoreRanking, StoreErrors, StoreSearch, RegFile.
4. ReleaseNotes, ReleaseFeed, HotkeyGesture, SettingsService.
5. Packs: rules, file, library, templates. StoreQueue.
6. After the library service: BackupService, PackCollector.
7. Diary: rules, PcDiary, query. Compare random sequences of scans with the C# version, not only the tests.
8. UpdateService, UpdateMonitor against a fake GitHub.
9. Uninstalling: PathGuard, RegistryGuard, OwnNames, UninstallCommand, then the planner, batch, burn rules, reclaimed. Compare on random PCs made of paths, records and entries, and only then connect anything that deletes.

**Hardest**: the planner (many small rules that lean on each other, a mistake deletes files); DiaryRules (state over several scans, order of lists); the repair of damaged JSON; UpdateService (each failure has its own text, silence is measured in three ways); ReleaseNotes (patterns of .NET); the culture-aware comparisons.

---

## 12 Open questions

1. **Import.** The contract says that import reads a copy of the files of the C# version. Only the export format, or also `library.json`, `settings.json`, `packs.json`, `diary.json` from the folder of NaRa? Diary and catalog ids only fit if app ids are made the same way.
2. **Names.** Folder, start entry, updater repository, setup name and User-Agent of the Rust version are not decided. Until then 2.1 and 7.1 cannot be finished, and *Sealed* places (8.2), NeverSoftware (8.3) and `OwnName` need both versions in them, so that neither offers to uninstall the other's data.
3. **Format names.** Should exports still say `nexus-export` and packs `nara-pack` version 1, so that files travel in both directions? Proposed: yes.
4. **Culture-aware comparisons** (1.3): ICU (`icu_collator`), the Windows API `CompareStringEx`, or ordinal without case and an accepted difference? The order of names is visible to the user, which the contract calls never acceptable.
5. **ByteSize** uses the decimal sign of the region even when NaRa is in English. Keep, or treat as a mistake in both versions?
6. **scan-cache.json without `snapshots`** makes every scan fail in C# (2.6, from reading the code, not tried). Better in Rust; also worth a small fix in C#.
7. **PackLibrary.Save** can keep more than 200 packs until the next start, which then drops the newest silently (5.2). Keep, or refuse the 201st?
8. **Texts.** Shared `Arabic.json` copied once, or taken from the C# repository at every build? Two copies will drift.
9. **Times without an offset** in files edited by hand: refuse (then the repair drops the value) or read as local, as .NET does?
