# Behaviour of the Windows layer (`Nexus.Windows`, `Nexus.Probe`, installer, release)

What the C# original **does**, so that a port can be checked against it. Read from the working tree of the C# repository (branch
`icons-uninstall`, version 1.3.0) on 2026-12-26 by reading only: nothing was built, run or measured for this document. Statements about .NET or
Windows internals that the source does not show are marked **[platform]**; check them with a test before relying on them.

**Conventions.** `X.cs:12` is relative to `src/Nexus.Windows/<section folder>/` unless a longer path is given. Tests are relative to
`tests/Nexus.Tests/`. "IC" = `OrdinalIgnoreCase`. "HR" = HRESULT. "Core" = `src/Nexus.Core`, described in other documents; its rules are only
named here. All P/Invokes are the `W` versions. Error texts in quotes are the English keys of the translation table (`L.T`).

Contents: [0 Rules for the whole port](#0-rules-for-the-whole-port) · [1 Discovery](#1-discovery) · [2 Icons](#2-icons) ·
[3 Launching](#3-launching) · [4 Integration](#4-integration) · [5 Uninstalling](#5-uninstalling) · [6 Store](#6-store) · [7 Probe](#7-probe) ·
[8 Installer, updating, release](#8-installer-updating-release) · [9 Dependencies and porting order](#9-dependencies-and-porting-order) ·
[10 Open questions](#10-open-questions)

---

## 0 Rules for the whole port

### 0.1 Identity: what the Rust version must NOT share with the C# one

Both must be able to exist side by side (`docs/PARITY-CONTRACT.md`). Each of these names is owned by the C# version; using it again would replace,
close, hide or update the real one.

| Name | Where | Effect if shared |
|---|---|---|
| `AppId {6E7B1C52-3B0E-4C57-9D0B-2F0A6C1E9A41}` | `installer/nara.iss:10` | Setup would treat the Rust version as an update of the C# one |
| `SetupMutex NEXUS-Setup-6E7B1C52` | `installer/nara.iss` | Harmless, but the two setups would block each other |
| Folder `%LOCALAPPDATA%\Programs\NaRa`, program name `NaRa.exe` | `installer/nara.iss`, `Core/OwnName.cs` | Overwritten files |
| Mutex and pipe `NEXUS.<SID>.<session>` | `Integration/SingleInstance.cs`, `src/Nexus.App/Program.cs:19-24` | The second program would hand its arguments to the first and exit; `--quit` would close the other |
| Run value `NaRa` in `HKCU\...\CurrentVersion\Run` and `StartupApproved\Run` | `Integration/StartupManager.cs` | One start entry for both |
| Data folder `%LOCALAPPDATA%\NaRa` (or `NEXUS`), `Documents\NaRa` | `Core/NexusPaths.cs` | Two writers of one library |
| GitHub `NaMohaaa/NEXUS`, asset names `NaRa-Setup-x.y.z.exe`, `NEXUS-Setup-x.y.z.exe` | `Core/Updates/ReleaseFeed.cs` | A Rust release there would be installed on every user's PC as an update |
| `.narapack` association, ProgId | `installer/nara.iss` | Double-click opens the other program |
| App user model id, window classes, tray id | `Integration/*` | Windows classes are per process; the tray id is per window. No conflict |

Global hotkeys *do* conflict: `RegisterHotKey` refuses the second program with error 1409, which is already handled (4.6).

### 0.2 Differences between .NET and Rust that matter in this layer

| .NET behaviour used | What Rust does | What to do |
|---|---|---|
| `string.Length`, slices and limits count **UTF-16 units** | bytes / `char`s | Work on `Vec<u16>`/`encode_utf16` wherever a limit is given: shortcut names 120, tooltips 127/63/255, descriptions 250, pipe strings 8192, buffer sizes |
| Paths are UTF-16 and may hold lone surrogates | `OsString` (WTF-8) keeps them, `String` cannot | Keep paths as `PathBuf`/`OsString` up to the point of a rule. The Core rules take text; a lossy conversion must never be used for the path that is *opened* |
| `StringComparison.OrdinalIgnoreCase` upper-cases each UTF-16 unit with simple mapping, no expansion | `to_uppercase` expands (`ß` → `SS`), `eq_ignore_ascii_case` is ASCII only | One helper: simple upper-case per code point (`CompareStringOrdinal(…, TRUE)` is the Windows equivalent **[platform]**) |
| `ToLowerInvariant` / `ToUpperInvariant`: simple mapping, no expansion, `İ` (U+0130) stays | `to_lowercase` expands `İ` to two characters | Same helper. Used in cache keys (2.2), so a difference there means other file names |
| `string.CompareOrdinal` sorts by **UTF-16 unit** | `str` sorts by code point; differs for U+E000–U+FFFF against supplementary characters | Compare `encode_utf16()` iterators in `FolderListing` |
| `StringComparer.OrdinalIgnoreCase` as sort order: upper-cases, then UTF-16 units; `_` (0x5F) sorts **after** letters, because letters are compared in upper case | – | Same helper; decides the order of sub-folders and so which program is found first within the budget (1.6) |
| `CurrentCultureIgnoreCase` sorting uses ICU of the user's culture | none in std | `DesktopTidy.Find` (4.4) and lists in the App. Use ICU4X collation or `CompareStringEx` |
| Regex: `\w`, `\d`, `\s`, `\b` are Unicode aware; `IgnoreCase|CultureInvariant`; `$` also matches before a final `\n` | `regex` crate: also Unicode; `$` only at the very end; no look-around, no back-references | Fine for every pattern of this layer (none uses look-around) with `(?i)`. Release notes in Core do use both |
| `Trim()` removes all Unicode white space, also U+00A0, **not** U+200B/U+FEFF | `trim()` the same set (`White_Space`) | Same, except that .NET also trims nothing else; keep `Trim('"')` as `trim_matches('"')` (removes several quotes) |
| `Path.GetExtension("a.")` = `""`, `(".lnk")` = `".lnk"`, includes the dot | `Path::extension(".lnk")` = `None`, no dot, `"a."` = `Some("")` | Port the three functions by hand: last `.` after the last `\`, `/` or `:` |
| `Path.GetFileNameWithoutExtension(".lnk")` = `""` | `file_stem` = `".lnk"` | By hand |
| `Path.GetDirectoryName(@"C:\a")` = `C:\`; of a root = `null`; normalises `/` to `\` and doubled separators | `parent()` similar, but `Some("")` for a bare name | By hand |
| `Path.Combine(a, b)`: if `b` is rooted, returns `b` | `join` the same | Same; a Steam `installdir` is checked in Core |
| `Path.IsPathFullyQualified` | `is_absolute` | Same result for `C:\x` and `\\s\x`; `/x` false in both |
| `Environment.ExpandEnvironmentVariables` leaves unknown `%x%` in place | none | `ExpandEnvironmentStringsW` has the same rule |
| `File.Exists` is `false` for every error, folders and blank names; `Directory.Exists` likewise | `Path::exists`/`is_file` also `false` on errors | Same. The code that must *not* mistake "no answer" for "gone" uses its own function (5.4) |
| `DateTime.Ticks` = 100 ns since 0001-01-01 | `SystemTime` | ticks = FILETIME + 504 911 232 000 000 000. In icon keys and digests |
| `DateTimeOffset(DateTime)` of a UTC value keeps offset 0, of a local value takes the local offset | – | Offsets are written to JSON (Core); keep them |
| `int.TryParse(text, InvariantCulture)` accepts white space around, a leading `+`/`-`; on failure the variable becomes **0** | `parse` accepts `+`/`-`, no white space | Trim first; mind the "becomes 0" (1.10) |
| Formatting numbers with the current culture: `StringBuilder.Append(int)`, `$"{x}"` | always invariant | Only visible in the icon key of a *negative* index under cultures with another minus sign; the result is a cache miss, nothing more |
| `Math.Round` = banker's rounding | `f64::round` = away from zero | `round_ties_even` everywhere in Icons and MonitorLayout |
| Casting `double` to `byte`/`int` truncates; out of range is unspecified in older and saturating in newer .NET **[platform]** | `as` saturates | All call sites clamp first |
| Finalizers free forgotten COM objects | `Drop` | Explicit `ReleaseComObject` calls become scopes |
| Exceptions cross many calls and are caught by type at the edges | `Result` | Each "failure" paragraph below names which errors are swallowed; every other error reaches the caller (for a source: `SourceRunner` in Core, which keeps the last result) |
| `new Thread` + STA | `CoInitializeEx(COINIT_APARTMENTTHREADED)` on a dedicated thread | .NET initialises COM for the thread by itself; Rust must, and must uninitialise after the last interface is dropped |

### 0.3 Threads and apartments

| Work | Thread | Why |
|---|---|---|
| `IAppSource.Scan` of every source | STA thread provided by Core's `CatalogService` | Shell COM objects |
| Icons | at most 2 STA threads "NaRa icons", below normal priority (2.3) | Icon handlers are STA; `ImageDecoder` waits for a WinRT operation inside an STA without pumping and that works because the operation completes on the thread pool |
| Launching, shortcuts | a new STA thread "NaRa shell" per call (3.1) | A slow shell extension must not block the window |
| File moves | STA thread (4.5) | `IFileOperation` |
| Uninstalling | STA thread "NaRa uninstall" | `IFileOperation`, `Schedule.Service` |
| Message window, tray, hotkey, menus | UI thread (needs a message loop) | |
| Living fire on the desktop | its own STA thread with its own message loop (4.3) | Independent of the UI thread |
| `ChangeWatcher.Changed` | timer (pool) thread | Subscribers must switch threads |
| WinGet COM | thread pool (MTA) | Out-of-process server |

### 0.4 Security decisions, in one place

1. **A server name in a file somebody else may have made is never touched.** Even `File.Exists(@"\\server\x")` signs in there and hands over the user name
   and a password hash (`Core/Discovery/PathProbe.cs:28-33`). `IsOnServer(p)`: length > 1, first char `\` or `/`, second char `\`, `/` or `?`.
   `IsRemote(p)`: that, or drive letter + `:` whose `GetDriveType` is network. Used in: indirect strings (1.2), icons of shortcuts (2.4, 2.5),
   file facts (1.11), startup programs (4.12), manual apps (1.15). Launching (3.2) has **no** such check: the user asked for that program.
2. **No `Resolve` when reading shortcuts** for the list (1.9): it would search drives and servers, and show dialogs.
3. **Cloud-only files are never opened** by a scan (attributes `Offline 0x1000` or `RecallOnDataAccess 0x400000`): opening would download them.
4. **Elevation is always asked for per action** by the shell or by `runas`; NaRa itself never runs elevated by design, and paths and registry items are
   checked again after the question (5.2, 5.3).
5. **Nothing is deleted for good**: the Recycle Bin or nothing (5.2). Registry entries only after a verified backup (5.3).
6. **The pipe** accepts only the same user (4.10). **The downloaded setup** is run from an open handle that forbids writing (8.2).
7. **Environment**: private variables of NaRa and its runtime do not reach started programs (3.4).

---

## 1 Discovery

`WindowsDiscovery.CreateSources()` (`WindowsDiscovery.cs:8-18`) fixes the order: AppsFolder, StartMenu, Desktop, Registry, AppPaths, ProgramFolders,
Games, Manual. Every source implements Core's `IAppSource`: `Kind` (flag), `GetFingerprint(options, ct) -> string?` (null = "cannot tell, scan") and
`Scan(options, ct) -> list of AppCandidate`. Core caches the candidates per source while the fingerprint is equal. All loops call
`ct.ThrowIfCancellationRequested()` once per item.

Fingerprints use Core's `Digest` (`Core/Discovery/Digest.cs`): SHA-256 over a byte stream, first 12 bytes in lower hex. `Add(text)` = length in
UTF-16 units as i64 little endian (null = −1), then the UTF-16LE bytes; `Add(number)` = i64 LE; `Add(DateTime)` = ticks. If a scan cache of the C# version is
never read by the Rust one, only the *inputs* matter, not the exact digest.

Shared tests: `Discovery/MachineTests.cs` (`Every_source_reads_this_pc`, `Second_scan_of_an_unchanged_pc_is_answered_from_the_cache`: at least 5 sources from
the cache, more than 20 entries, no removed entries).

### 1.1 KnownFolders — paths of Windows' folders (56 lines)

`SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY 0x4000, 0)`; trailing `\` removed; empty → null (`KnownFolders.cs:49-55`).

| Asked anew each time (the user can move them, OneDrive does) | Cached for the process |
|---|---|
| Desktop `B4BFCC3A-DB2C-424C-B029-7FE99A87C641` | ProgramFiles `6D809377-6AF0-444B-8957-A3773F02200E` |
| PublicDesktop `C4AA340D-F20F-4863-AFEF-F87EF2E6BA25` | ProgramFilesX86 `7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E` |
| StartMenu `625B53C3-AB48-4EC1-BA1F-A1EF4146FC19` | LocalAppData `F1B32785-6FBA-4FCF-9D55-7B8E7F157091` |
| CommonStartMenu `A4115719-D62E-491D-AA7C-E74B8BE3B067` | RoamingAppData `3EB685DB-65F9-4CF6-A03A-E3EF65729F3D` |
| Startup `B97D20BB-F46A-4C97-BA10-5E3608430854` | ProgramData `62AB5D82-FDC1-4DC3-A9DD-070D1D495D97` |
| CommonStartup `82A5EA35-D9CD-47C5-9629-E15D2F714E6E` | Windows `F38BF404-1D43-42F2-9305-67DE0B28FC23` |

- `StartMenus`: user's, then common; nulls dropped; distinct IC. `UserProgramFiles` = `<LocalAppData>\Programs`, computed, not the known folder.
- `ExpandGuidPrefix(text)` (:36): only if length ≥ 40, `[0]=='{'`, `[37]=='}'`, `[38]=='\'`; GUID parsed from the first 38 characters; result `<folder>\<rest>`,
  otherwise null. The shell writes such ids for desktop programs.

### 1.2 ShellInterop — COM declarations and helpers (195 lines), leaf

Interfaces: `IShellItem 43826d1e-…`, `IShellItem2 7e9fb0d3-…`, `IEnumShellItems 70629033-…`, `IPropertyStore 886d8eeb-…`, `IShellLinkW 000214F9-…`,
`IShellLinkDataList 45e2b4ae-b1c3-11d0-b92f-00a0c90312e1`; class `ShellLink 00021401-…`. The `windows` crate has all of them.
Property keys (:19-27): AppUserModel `{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}` id 5 (AUMID), 15 (package install path), 17 (package family name);
`{B9B4B3FC-2B51-4A42-B5D8-324146AFCF25}` 2 (link target parsing path); `{436F2667-14E2-4FEB-B30A-146C53B5B674}` 100 (link arguments).

- `GetString(store, key)` (:159): only VT_LPWSTR (31) and VT_BSTR (8); every other type, failure or white space only → null; not trimmed; `PropVariantClear` always.
- `FromBuffer` (:176): up to the first NUL, trimmed; empty → null.
- `LoadIndirect("@file,-id")` (:189): first strips leading `@`, space and `"`, expands variables, and returns null **if that is on a server**; then
  `SHLoadIndirectString` with a buffer of 512 characters; anything but `S_OK` → null. Test: `Windows/UntrustedShortcutTests.cs`
  `The_text_of_a_shortcut_does_not_load_a_library_from_a_server` (three spellings, under 500 ms).

### 1.3 FolderListing — files with certain endings (47 lines), leaf

`Files(folder?, recurse, extensions…) -> [(path, size, written UTC, created UTC)]` (`FolderListing.cs:12-32`).

- Null or missing folder → empty list. `EnumerationOptions`: `RecurseSubdirectories = recurse`, `MaxRecursionDepth = 8`, `IgnoreInaccessible = true`, `AttributesToSkip = 0`
  (hidden and system files **are** listed).
- Files whose *name ends with* one of the extensions, IC. This is a suffix test: `desktop.ini` matches the "extension" `desktop.ini`.
- Never descends into reparse points (junctions, symbolic links; also OneDrive folders with that attribute).
- Sorted by `CompareOrdinal` of the full path. The order decides which of two equal candidates comes first.
- `Digest.Add(folder, files)`: folder, count, then path, size, written of each.

### 1.4 AppsFolderSource — what the shell shows as "all apps" (207 lines)

**Fingerprint** (:28-60) adds: UI culture name; names of all sub-keys of
`HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages` (missing key → null); the listing of both
Start menus (`.lnk .url .appref-ms`, recursive). "Settled" rule: if the last write of that key, or written/created time of any of these shortcuts, or the last write of a
Start menu folder or its `Programs` sub-folder is within **60 s** of now, *in either direction* (`Duration()`), the result is null → scan. Reason: the shell refreshes its list
with a delay.

**Scan** (:62-89), STA:

1. `SHGetKnownFolderItem({1e87508d-89c2-42f0-8a7e-645a0f50ca58}, 0, 0, IShellItem)`, `BindToHandler(null, BHID_EnumItems {94f60519-2850-4924-aa5a-d15e84868039}, IEnumShellItems)`.
   A failing HR throws.
2. `Next(1)` until not `S_OK`. **An empty result throws** "The shell returned an empty application list" (:82), so that Core keeps the old list.
3. Per item (:91): name = `GetDisplayName(SIGDN_NORMALDISPLAY)`, id = `SIGDN_PARENTRELATIVEPARSING 0x80018001`; one of them blank → skipped.
   `IShellItem2.GetPropertyStore(0)`: family name, install path, link target, link arguments; a failing store leaves them null.
4. Family name present → package; otherwise → shortcut.

**Package** (:112): `EntryClassifier(name, aumid)`; if the result is App and `<install path>\MicrosoftGame.config` exists → Game. Launch = `AppsFolder` with the id; `Aumid = id`.
Publisher, version, folder, date from `PackageManager.FindPackagesForUserWithPackageTypes("", Main)`, read once per scan into a dictionary by family (IC, later wins).
If that call fails: warning, candidates without these fields. Each property is read on its own; any exception → default. Version `Major.Minor.Build.Revision`. `InstalledDate` only if year > 2000.
A publisher starting with `ms-resource:` (IC): rest without leading `/`; without any `/` in it, `Resources/` is put in front; then
`LoadIndirect("@{<full name>?ms-resource://<package name>/<path>}")`. Then `Publishers.Clean`. InstallLocation = `InstalledPath` ?? install path from the shell.

**Shortcut** (:133): `path = AsPath(target) ?? AsPath(id)`; if no path, `uri` = first of (target, id) that `LooksLikeUri`; the id counts as AUMID only if there is no uri, the id is no path and
does not start with `Microsoft.AutoGenerated.` (IC). `isFolder` by 1.11. Classified with (name, path ?? uri, arguments, aumid, isFolder), then `WithFileFacts`. No publisher or date here.

Tests: `MachineTests.Shell_lists_windows_own_apps`.

### 1.5 StartMenuSource, DesktopSource, LocalizedNames

- **StartMenu** (36): fingerprint = UI culture + listing including `desktop.ini`. Scan: both Start menus, recursive, `.lnk .url .appref-ms`; files under Startup or CommonStartup are
  skipped (`PathRules.IsUnder`); display name from LocalizedNames.
- **Desktop** (33): Desktop, PublicDesktop, and the archive folder of tidied shortcuts (`options.ShortcutArchive`), distinct IC; **not** recursive; `.lnk .url .appref-ms .exe .bat .cmd`.
- **LocalizedNames** (31): per folder once, `GetPrivateProfileSectionW("LocalizedFileNames", 32768 chars, <folder>\desktop.ini)`; lines split at the first `=` (position > 0); file name → indirect
  string (dictionary IC, last wins) → `LoadIndirect`. No entry or failure → null → the file name without extension is used.

### 1.6 ExeFolderScanner — programs in a folder (105 lines)

`List(folder, ct, budget = 80) -> [(path, size, written, folder names from the root to it)]` (`ExeFolderScanner.cs:36-69`).

- Constants: `MaxDepth 3`, `Thorough 80` folders, `Brief 30` folders, `MaxPrograms 200`.
- `Visit`: returns if `budget-- <= 0` or already ≥ 200 programs. Note: the count is only checked on entering a folder, so one folder with 500 programs yields 500.
- One flat enumeration (inaccessible ignored, no attributes skipped): `.exe` files IC are added in **file-system order**; sub-folders unless they are reparse points, start with `.`, or are in the ignore
  list (IC): `__installer _commonredist _redist backup backups cache commonredist crashpad crashreporter doc docs documentation drivers examples installer installers integrations jdk jre lang languages
  licenses locales localization logs node_modules pending plugins prerequisites python redist redistributables redists resources samples scripts sdk support swiftshader temp templates tests third_party
  thirdparty tmp translations uninstall update updater updates`.
- If a sub-folder is named `GPUCache`, `Local Storage` or `Code Cache` (IC), this is a browser profile: nothing below is visited (its own programs stay).
- Sub-folders sorted IC (this decides who gets the budget). Depth 1 → always descend. Depth 2 → only if it is the **only** child and this folder holds no program, or if both this folder's name and the child's name are
  "structural" (`PathRules.IsStructuralFolder`). Depth 3 → never.
- `DirectoryNotFoundException` → empty (deleted meanwhile, or a name ending in a dot, which normal paths cannot reach). Other errors propagate.
- `SubFolders(root)`: missing → empty; no reparse points; sorted IC by full path.
- `PickBest(programs, threshold, needNameMatch)` → Core `ExeRules.PickBest` with `ExeInspector.Inspect`.

Tests: `Discovery/ShortcutTests.cs` `Folder_that_cannot_be_opened_does_not_hide_the_others`, `Extra_folder_lists_portable_apps_and_one_program_per_sub_folder`.

### 1.7 ExeInspector — facts of a program file (117 lines)

`Inspect(path) -> ExeFacts?` (`ExeInspector.cs:17-59`): missing, cloud-only, not a PE file, or IO/access/argument/not-supported error → null, silently (expected for app execution aliases).

- Cache: map with key `lower(path)|length|write ticks`, held **weakly**: it lives through one scan and is dropped at the next garbage collection. In Rust: a cache owned by the scan.
- `ReadHeader` (:64): opened with share ReadWrite|Delete. 64 bytes, `MZ`; `e_lfanew` = i32 at 60 (negative → argument error → null); then up to 4+20+240+1600 bytes, at least 120, starting with `PE`
  (the two zero bytes are not checked). `IsGui` = subsystem (u16 at optional+68) equals 2. `HasIcon`: PE32+ (`0x20B`) → data directories at 112, else 96; entry 2 (resources); RVA 0 or outside the optional
  header → no icon; the section with `rva <= x < rva + max(virtual size, raw size)`; first 40 sections; in the root resource directory (named + id entries, first **64**) an entry with id **14** (`RT_GROUP_ICON`).
- Version resource via `FileVersionInfo.GetVersionInfo`: ProductName, FileDescription, CompanyName (`Publishers.Clean`), `Version = ProductVersion ?? FileVersion`; blank → null; trimmed.
  **[platform]** .NET takes the first language/code page pair of `\VarFileInfo\Translation`, and falls back to `040904B0`, `040904E4`, `04090000` if there is no FileVersion there. Port this function by hand
  on `GetFileVersionInfoExW(FILE_VER_GET_LOCALISED…)`/`VerQueryValueW` and compare with recorded answers: names of apps depend on it. A file with a header but without version resource has all four null.

Tests: `ShortcutTests` `Reads_subsystem_and_icon_from_the_header` (hand-made 1 KB PE file), `Files_that_are_no_programs_are_null`; `MachineTests.Knows_windowed_from_console_programs`.

### 1.8 ProgramFoldersSource — programs without shortcuts (163 lines)

**Roots** in order (:143): Program Files, Program Files (x86) if different, `LocalAppData\Programs` (all three: threshold `ProgramFilesThreshold`, budget 80), LocalAppData, RoamingAppData (threshold `AppDataThreshold`,
budget 30, name match needed). Sub-folders of a root are walked unless named (IC):

- program roots: `Common Files, dotnet, InstallShield Installation Information, Internet Explorer, Microsoft.NET, ModifiableWindowsApps, MSBuild, Reference Assemblies, Uninstall Information, Windows Defender,
  Windows Defender Advanced Threat Protection, Windows Kits, Windows Mail, Windows Media Player, Windows Multimedia Platform, Windows NT, Windows Photo Viewer, Windows Portable Devices, Windows Security, Windows Sidebar,
  WindowsApps, WindowsPowerShell, Package Cache`;
- app data: `Programs, Temp, Microsoft, Packages, Package Cache, CrashDumps, D3DSCache, NuGet, npm-cache, npm, pip, NVIDIA, Publishers, ConnectedDevicesPlatform, Comms, VirtualStore, Downloaded Installations, SquirrelTemp,
  Google, assembly, Apps`;
- every root: names ending in `-updater`.

The walk runs with at most **3** threads; results keep the order of the folders (:72-79). Each folder gives at most one candidate (`PickBest`).

**Extra folders** chosen by the user (:81-109):
1. Missing → nothing.
2. If a `.dll` lies directly in it, the folder is *one* app: best of its programs with `ExtraFolderThreshold`, candidate with this folder; its other `.exe` files are dropped.
3. Remaining launchable files in listing order: non-`.exe` → 1.11; `.exe` → `Score(facts, [own stem]) >= ExtraFolderThreshold`, candidate without a folder.
4. Every sub-folder: `PickBest(..., ExtraFolderThreshold, no name match)`, budget 80. The skip lists do not apply here.

**Candidate**: name `ExeRules.DisplayName(exe, folder name)`; launch `ShellItem` with working directory = folder of the program; InstallLocation = folder; InstalledAt = creation time of the folder (or file) if year > 1990.
`FromExe` (:117) is shared with AppPaths. Fingerprint: path, size, written of every found program, and the listing of each extra folder.

Test: `Extra_folder_lists_portable_apps_and_one_program_per_sub_folder`.

### 1.9 ShellLinkReader / ShellLinkInfo — reading .lnk files (131 + 21 lines)

`Read(path) -> ShellLinkInfo?`, STA. `CoCreateInstance(ShellLink)`, `IPersistFile.Load(path, STGM_READ)`; COM/IO/access/argument/cast errors → warning, null. **Never** `Resolve`. Text buffers 4096 characters.

Order of deciding the target (`ShellLinkReader.cs:37-62`):
1. `IShellLinkDataList.GetFlags` has `SLDF_HAS_DARWINID 0x1000` → `MsiGetShortcutTargetW` (three buffers of 39) and `MsiGetComponentPathW` (1024); only state 3 (`INSTALLSTATE_LOCAL`) → `AsPath`. Then `Advertised = true`.
2. `GetPath(SLGP_RAWPATH 4)` → `Expand` (**not** `AsPath`: any text is taken).
3. Property `LinkTargetParsingPath` → `AsPath`.
4. Name of the ID list, `SHGetNameFromIDList(SIGDN_DESKTOPABSOLUTEPARSING 0x80028000)`: with prefix `::{4234D49B-0245-4DF3-B780-3893943456E1}\` (IC) → AUMID (only if the property gave none); a path → target; `LooksLikeUri` → Uri;
   anything else → ShellTarget.

Other fields: AUMID from the property store; icon = `Expand`, then `AsPath` or the text as it is; index 0 without icon; description starting with `@` → `LoadIndirect`; working directory like the icon; arguments raw, trimmed.

- `Expand` (:113): blank → null; `Trim()`, `Trim('"')`; environment variables only if it contains `%`; empty → null.
- `AsPath` (:122): `Expand`; `{` → `ExpandGuidPrefix` or unchanged; accepted if `X:\`/`X:/` or starts with `\\` but not `\\?\`; `/` → `\`. Otherwise null.

Tests: `ShortcutTests` `Reads_everything_from_a_link_with_non_latin_names`, `Missing_target_is_still_reported`, `Expands_variables_in_targets`, `Damaged_link_is_null_not_an_exception`.

### 1.10 UrlFile — reading .url files (62 lines), leaf

`Read(path) -> (Url, IconPath?, IconIndex)?`; IO/access error → warning, null.

- Encoding (`UrlFile.cs:28-35`): all bytes valid UTF-8 → UTF-8; else the ANSI code page of the PC (code page 0) or Latin-1; in both cases a byte order mark wins (UTF-16 LE/BE, UTF-8, UTF-32). A UTF-16 file is not valid UTF-8 because of
  its mark `FF FE`.
- Parsing (:37): lines trimmed; `[` starts a section, active only if it equals `[InternetShortcut]` IC; split at the first `=` at position > 0; key trimmed at its end and upper-cased. `URL`: first wins. `ICONFILE`: first wins, `Expand`ed (a blank one lets a later one
  win). `ICONINDEX`: last wins, **a text that is no number sets 0**. No or empty URL → null.
- Icons use a *different* reader (2.5) with other rules. Keep both or unify deliberately.

Tests: `Reads_url_files`, `Url_file_without_url_is_null`, `Url_file_in_the_code_page_of_the_pc_keeps_the_user_name`.

### 1.11 ShortcutCandidates — file → candidate (121 lines)

`Read(file, source, displayName?)` (`ShortcutCandidates.cs:13`). Basis: name = display name or file name without extension; launch = the file itself; `OriginPath` = file; `InstalledAt` = creation time of the file.

1. `.lnk`/`.url` that cannot be read now (`IsUnavailable`: cloud-only; or opening gives an `IOException` other than file-not-found) → candidate with `IsUnread = true`, kind from the name alone. Access denied is *not* "unavailable".
2. `.lnk`: unreadable → null; no target, uri, shell target or AUMID → null. `CorrectProgramFiles`: `\Program Files (x86)\` at index 2 (IC) and the file does not exist, but does under `\Program Files\` → the latter (a 32-bit installer wrote it).
   Classified with (name, target ?? uri ?? shell target, arguments, aumid, isFolder). `TargetPath = target ?? uri` (a shell target is *not* kept there).
3. `.url`: `UrlFile.Read` or null; classified by name and address; `TargetPath` = address.
4. `.appref-ms`: basis, kind default (App).
5. Programs: classified; if App and `ExeRules.IsInstaller(file name)` → Helper "Installer"; working directory = its folder.

- `IsFolder(target)`: no extension **and** (`IsRemote` or the folder exists). So `\\server\share\name` without extension counts as a folder without asking the server.
- `WithFileFacts` (:95): only if the identity file is an `.exe`; not for hosted apps (`IdentityKeys.IsHostedApp`), not on remote drives, not for programs in the Windows directory with arguments (unless SystemTool); fills publisher, version and description **where empty**.

Tests: `Files_become_candidates`, `Shortcut_to_a_server_that_is_off_is_read_without_asking_it` (< 5 s), `Shortcut_that_is_only_in_the_cloud_is_not_opened`.

### 1.12 RegistrySource, UninstallKeys, RegistryStamp — installed programs (222 + 16 lines)

Keys, all in the 64-bit view, in this order (:210): HKLM `SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`, HKLM `SOFTWARE\WOW6432Node\…\Uninstall`, HKCU `…\Uninstall`.
Fingerprint: sub-key name, last write (`RegQueryInfoKeyW`), and 1/0 whether the icon file exists.

**Record** (:69): skipped if the key name starts with `Steam App ` (IC; the games source has them), without `DisplayName`, with `ParentKeyName` or `ReleaseType` (an update), or if `SystemComponent` ≠ 0 (DWORD) and there is neither location nor icon. Values must be
strings that are not blank; trimmed.
- `IconFile(value)` (:184): `Trim`; last comma at index > 2 followed by an integer (leading sign and white space, invariant) → index, rest = path; `AsPath`, else (null, 0).
- `Folder`: `AsPath`, without trailing `\`, longer than 3.
- `Date`: exactly `yyyyMMdd`, local time, year > 1995.

**Candidate** (:95): folder = InstallLocation ?? folder of the uninstaller; program = none if hidden or the name matches *plumbing*, else `FindProgram`. No program → `EnrichOnly` (it only adds facts to an app found elsewhere). TargetPath = program ?? icon if that is an `.exe`.
`Arguments = --app-id=<id>` if the uninstall command is one of a web app (`IdentityKeys.WebAppId`). Publisher = record ?? company of the program.

Plumbing (:202, IgnoreCase, CultureInvariant):
```
\b(?:redistributables?|runtime|sdk|drivers?|hotfix|update for|service pack|language pack|targeting pack|host fx|\.net host|webview2?|click-to-run|extensibility|prerequisites|common components|components?|maintenance service|auto updater|physx|vulkan|openal|anti-?cheat|vanguard|chipset|health check|bootstrapper|telemetry|shared framework)\b
```
(`\b` before `\.net host` needs a word character directly before the dot; kept as is.)

Shared installer folders (:205, same options):
```
\\(?:package cache|installshield installation information|common files|installer2?|clicktorun|nvidia corporation\\installer2)\\
```

`FindProgram` (:130): web app → none. (1) The icon, if an `.exe`, not the uninstaller, not in Windows, not in a shared installer folder, readable, and `Score(facts, [folder name, record name]) is not null` (any score). (2) Otherwise the folder, if it has an install root,
is not in Windows and exists: programs that are not "never an app" and not the uninstaller, with score ≥ `ProgramFilesThreshold`; **exactly one** must qualify (the search stops at two).
"Is the uninstaller": same exe key as the uninstall command, unless the folded file stem equals the key of the record's name.

`UninstallKey(command)` (:152): program of the command; none, in Windows, or `maintenancetool.exe` → null (one file for many products); else the exe key with the arguments. `ProgramOf` (:174): quoted → up to the second quote (index > 1); else up to and including the first
`.exe` (IC, index > 0); `AsPath`. `FolderOfUninstaller` (:163): folder of the icon, then of the uninstall program; not in Windows, needs an install root, not shared.

Tests: `ShortcutTests` `Registry_values_are_taken_apart`, `Program_that_removes_the_app_is_not_offered_as_the_app`.

### 1.13 AppPathsSource — `App Paths` (69 lines)

Same three roots with `App Paths` instead of `Uninstall`. Entries: default value through `AsPath`, trimmed. Distinct by `PathRules.Normalize(program)`, first wins. Then (:28-41): the key name must end with `\<file name>` (IC; others are aliases); not in Windows; must have an
install root; not `Shared`; file not `Plumbing`; readable; `Score(facts, [root folder name, parent folder name]) >= ProgramFilesThreshold`. Name = `DisplayName(facts, root folder name)`; origin = registry path (`HKEY_LOCAL_MACHINE\…`, in the spelling of .NET's `RegistryKey.Name`).

```
Shared:   \\(?:windowsapps|common files|internet explorer|windows (?:mail|media player|photo viewer|nt|defender))\\
Plumbing: ^(?:mso\w*|sdxhelper|skypeserver|table30|tabtip|ie\w*|wab\w*|cmmgr32|fsquirt|setup|install)\.exe$
```
Suites (:42-44): candidates that share a name (IC) and have a description are renamed to `AppNames.Clean(description, allVersions: true)`. Fingerprint: key, program, exists.

### 1.14 GameLibrarySource — Steam and Epic (165 lines)

**Steam folders** (:61): HKCU `Software\Valve\Steam` `SteamPath`; HKLM `SOFTWARE\WOW6432Node\Valve\Steam` `InstallPath`; HKLM `SOFTWARE\Valve\Steam` `InstallPath`. For each value: the path, `path\Steam`, its parent; accepted if `steamapps` is a folder or
`config\libraryfolders.vdf` a file; distinct IC.
**Libraries** (:91): from `steamapps\libraryfolders.vdf` and `config\libraryfolders.vdf` of each (Core `GameManifests.SteamLibraries`), then the Steam folders themselves; `\steamapps` appended; distinct IC; existing.
**Games**: `appmanifest_*.acf` (IC prefix) → `GameManifests.Steam`; `<library>\common\<InstallFolder>` must exist; first library with an app id wins. Launch = `steam://rungameid/<id>` as Uri. InstalledAt = creation time of the game folder.
**Icon** (:104): `DisplayIcon` of `Uninstall\Steam App <id>` if the file exists; else in each Steam folder `appcache\librarycache\<id>_icon.jpg`; else in `appcache\librarycache\<id>\` the first `.jpg` whose stem is 40 hex digits.
**Epic** (:129): `<ProgramData>\Epic\EpicGamesLauncher\Data\Manifests\*.item` → `GameManifests.Epic`; install folder must exist; target and icon = its program if that exists.
Files are read with share ReadWrite|Delete, UTF-8 with mark detection; an error → warning, skipped. Fingerprint: `.acf` listing of each library, `.item` listing.
Rules of the manifests: `Discovery/RuleTests.cs:470-529`.

### 1.15 ManualSource — apps the user added (63 lines)

One candidate per `options.ManualApps` entry, never dropped (:26-58): target `Trim()`, `Trim('"')`; `LooksLikeUri` → Uri, else ShellItem; `OriginPath = manual:<id>`; `InstalledAt = AddedAt` unless default. A local `.lnk` or `.url` is followed for target, icon, AUMID, description; its arguments
and working directory only where the user gave none. Kind: Game stays, **everything else becomes App** (an uninstaller the user added is an app). `IsLocalFile`: longer than 3, `[1]==':'`, not remote, exists.
Tests: `Manual_apps_follow_shortcuts_and_urls`.

### 1.16 ChangeWatcher — "something changed, scan again" (382 lines)

`Start(options)` (again = restart), `Stop()`, `Dispose()` (twice is fine), event `Changed(sources)` on a timer thread; a handler that throws is logged and the others still run.

| Watched | How | Reports |
|---|---|---|
| Both Start menus | recursive | StartMenu, AppsFolder |
| Desktop, PublicDesktop, shortcut archive | flat, `filesOnly` | Desktop |
| Extra folders | flat | ProgramFolders |
| Program Files, (x86), `LocalAppData\Programs` | flat, `foldersOnly` | ProgramFolders |
| The three Uninstall keys | registry, whole tree | Registry, ProgramFolders, Games |
| `PackageCatalog.OpenForCurrentUser()` | Installing/Uninstalling/Updating only when `IsComplete`; StatusChanged always | AppsFolder |

**Debouncer** (:85): quiet time **2.5 s**, limit **20 s**. Each signal ORs the sources and sets the timer to `min(quiet, limit − time since the first)`, not below 0. `Reset` drops what is pending.

**FolderWatch** (:149): `FileSystemWatcher`, buffer **32 KB**. Filter: only `DirectoryName` if `foldersOnly` or while waiting for a missing folder; else FileName, DirectoryName, LastWrite, Size.
- Missing folder: watches the nearest existing parent (not recursive); at any change there it tries again, in a loop until the state is stable; when the folder is there, it signals. The folder being deleted raises an error → signal, then the same path.
- Event filter (:233): `Changed` events, and *all* events when `filesOnly`, only count if the name or the old name ends in a launchable extension. So saving a document on the desktop is no reason to scan.
- Overflow or any other error → warning, signal, watcher made anew.
- A folder that may block (`PathProbe.Check` = Away: server, network drive, drive not ready) is handled on a pool thread, also when disposing.
- Rust: `ReadDirectoryChangesW` (crate `notify` merges and renames events differently; check the tests below before using it).

**RegistryWatch** (:276): `RegNotifyChangeKeyValue(key, subtree, REG_NOTIFY_CHANGE_NAME 1 | LAST_SET 4 | THREAD_AGNOSTIC 0x10000000, event, async)`, waited for by the thread pool; armed again **before** signalling. Closing the key sets the event once more; the `_disposed` flag swallows it.

Tests: `Discovery/ChangeWatcherTests.cs`: `Burst_becomes_one_event_with_all_sources`, `Endless_changes_are_reported_in_between`, `Reset_and_dispose_swallow_what_is_pending`, `Shortcut_created_renamed_and_deleted_is_noticed`,
`Changed_content_of_other_files_is_ignored`, `Program_folders_only_report_folders`, `Folder_that_appears_later_is_picked_up`, `Deleted_and_recreated_folder_keeps_being_watched`, `Folder_on_a_server_that_is_off_does_not_hold_up_the_caller`,
`Registry_changes_are_noticed_again_and_again`, `Saving_a_document_on_the_desktop_is_no_reason_to_scan`, `Watches_the_folders_of_its_options_until_stopped`.

---

## 2 Icons

One PNG of 128 × 128 per app in `<data>\icons`, made on demand. Everything between is `PixelImage`: BGRA, 8 bit, **straight** alpha, top row first.

### 2.1 IconService — cache on disk (219 lines)

Files: `<key>.png`; `<key>.none` (empty: looked, nothing there); `<file>.<thread id>.tmp` while writing, then `MoveFileEx` with replace. Constants (`IconService.cs:14-23`): size **128**; a look at the disk is trusted **30 s**; a failure is retried after **5 min**; `.none` is valid **7 days**;
`Prune` spares files younger than **10 min**.

- `TryGetCached(entry, custom?)` (:47): never extracts. With a custom icon: ready → its path; missing (not yet made) → null, so that the caller asks for it; "no icon" → falls back to the app's own.
- `GetOrCreateAsync` (:60): custom first; if it gives nothing, the own icon. Cancelled token → throws at once.
- State is remembered per (app id, custom text) and only trusted for the **same entry object** (reference comparison, :107) within 30 s. In Rust: `Arc::ptr_eq` or a version number.
- Same key asked for several times → one job, all wait. When the last waiter gives up before the job started, it is dropped (:140-166).
- Extraction gives nothing and was complete → `.none`; incomplete (something could not be read) or an exception → remembered in memory for 5 min only.
- `Invalidate(entry)`: generation of this app +1 (so the key changes, and with it the file name: the UI caches by path), old files deleted. Generations live in memory only; after a restart the key is generation 0 again.
- `Prune(entries, customs)`: deletes `.png`/`.none` whose key is not needed, and every old `.tmp`; other files stay. Quirk: the `.tmp` test compares the extension with its case, the filter before it without; `X.TMP` with a needed stem would stay.

Tests: `Windows/IconServiceTests.cs` (all of `Creates_a_png_once_and_finds_it_again`, `An_app_without_an_icon_is_looked_at_once`, `Simultaneous_requests_share_the_work_and_cancelled_ones_step_out`, `Invalidate_makes_a_new_file_with_a_new_name`, `Prune_keeps_only_what_is_in_use`,
`A_custom_picture_wins_and_a_broken_one_falls_back`, `A_file_that_is_only_in_the_cloud_is_not_downloaded_for_its_icon`, `An_updated_app_gets_a_new_file`).

### 2.2 IconSources — which files, and the cache key (114 lines)

**Key** (`IconSources.cs:32-38`): SHA-256 of the UTF-8 text `1|<generation>` + for each source `\n<kind>|<LOCATION upper invariant>|<index>|<stamp>`, first 16 bytes, lower hex. `1` is the pipeline version: raise it when the pixels change. Kinds: AppItem 0, Shortcut 1, Artwork 2, ShellFile 3.
**Stamp** (:103): `remote` (server or network drive), `<write ticks hex>-<length hex>`, `missing`, `unreadable`.

**Sources of an app, in order** (:54-88):
1. App from the Apps folder (`LaunchKind.AppsFolder` or target starting `shell:AppsFolder\`): AppItem with the id; stamp = `<version>|<install location>` for packages, else empty.
2. Otherwise a launch target that is a shortcut.
3. `IconPath` with `IconIndex` (*named*). 4. The launch target. 5. `TargetPath` (*named*). 6. Origins that are shortcuts.

`AddFile`: blank or not fully qualified → skipped. **A named path on a server is skipped unless it equals the launch target** (:70). Index: 0 for shortcuts, else the given one, else the one embedded in the text. Duplicates by (index, location IC) dropped.
Shortcut = `.lnk .url .appref-ms`. Artwork = `.exe .dll .ico .icl .cpl .scr .mun .ocx .png .jpg .jpeg .bmp .gif .webp`; everything else = ShellFile.
`ForCustom(text)`: one Artwork source, server allowed. `SplitLocation` (:96): `CleanPath` (3.1), last comma at index > 0 followed by an integer (invariant) → (path without trailing space and quotes, index).

Tests: `Splits_icon_locations`, `Icon_numbers_do_not_depend_on_the_region` (ar-SA, fa-IR, he-IL), `Package_updates_are_seen_through_the_version`; `Windows/UntrustedShortcutTests.cs` `The_server_an_icon_names_is_not_asked` (six spellings), `A_program_the_user_added_from_a_server_keeps_its_icon`.

### 2.3 IconWorkers (47 lines), leaf

At most 2 background threads, STA, below normal priority, name "NaRa icons"; first in, first out; a thread ends after **15 s** without work; started on demand.

### 2.4 IconExtractor — choosing the picture (252 lines)

`Extract(request, 128, out complete)` (`IconExtractor.cs:19-49`): for each source:
1. Not custom, not AppItem, cloud-only → skipped, `complete = false`.
2. Load; an exception → warning, `complete = false`.
3. Null or a *generic* icon → next. Generic: mean difference < **4** to one of the stock icons 0, 1, 2 (`SHGetStockIconInfo(id, 0)`, loaded once per process through 2.6).
4. `side` = larger side of the box of pixels with alpha ≥ 4. First image → best. A later one replaces it if `side > best * 5 / 4` (integer) **and** it looks the same (mean difference < **14**).
5. Best side ≥ **96** → stop.

Then `IconComposer.Compose`. Quirk: a first image that is wholly transparent has side 0, nothing "looks the same" as it, so it blocks all later ones and the app gets no icon.

Loaders:
- **AppItem** → shell image of `shell:AppsFolder\<id>`. **ShellFile** → shell image if the file exists.
- **Shortcut** (:63): missing or `NamesServer` → null. `.url`: icon file (2.5) if usable. `.lnk` (read with 3.6): its icon location; without one, its `.exe` target, index 0. Otherwise the shell image of the shortcut.
- **NamesServer** (:84): `.url`: icon on a server, or the address is a UNC `file:` address (`Uri.IsUnc`); `.lnk`: icon, path or target name on a server after `CleanPath`.
- **TryArtwork**: not on a server, exists, not cloud-only; IO/access/Win32/COM errors → warning, null.
- **Artwork** (:103): picture extensions: larger than 64 MB → null; `FromIco(data)`, or if the data is no `.ico` at all, `ImageDecoder`. Others → `FromModule`. The extension does not decide between ico and png: the content does.
- **Shell image** (:119): `SHParseDisplayName`, `SHCreateItemFromIDList` → `IShellItemImageFactory {bcc18b79-…}.GetImage(256×256, SIIGBF_ICONONLY 4)`; parse failure → null, image failure → exception. Then `GdiPixels.FromShellBitmap`, `ShellFrame.Remove`.

`ShellFrame.Remove` (:147): Explorer draws a faint frame around small icons. Only square images ≥ 128 whose four edge midpoints are not transparent; all pixels within 6 of the edge must have alpha < 128, all in the next 6 must be 0; then the outer 6 are cleared.

`IconComparison`: signature = box (alpha ≥ 4) scaled to 24×24 keeping proportions (`round_ties_even(size / side * 24)`, at least 1, centred with integer halves), colours multiplied by alpha (`c * a / 255`, integer). Difference = mean of absolute differences over all 2304 bytes; a missing signature = 255.

Tests: `UntrustedShortcutTests` `An_internet_shortcut_that_names_a_server_is_recognised`, `A_shortcut_that_names_a_server_is_recognised`; `Windows/IconPixelTests.cs` `The_frame_Explorer_draws_around_small_icons_is_removed`, `Recognises_the_same_picture_at_another_size`;
`IconServiceTests` `Internet_shortcuts_use_their_icon_file`, `Reads_icons_of_Windows_programs`, `Extracts_the_icon_of_a_packaged_app`.

### 2.5 UrlFile.ReadIcon (`IconExtractor.cs:235-252`)

Other rules than 1.10: ignores sections, no space allowed before `=`, **last** non-empty `IconFile` wins, a bad `IconIndex` is ignored; `CleanPath`; must be fully qualified, else (null, 0) (web addresses fall out here).

### 2.6 IconFrames — .ico files and program resources (223 lines)

- `Frame.Score` (:19): side = larger side; ≤ 256 → side, else `256 − min(128, (side − 256) / 8)` (integer); times 1.0 (≥ 32 bit), 0.9 (≥ 16), 0.6 (≥ 8), 0.4. Tried in **descending order, stable**; damaged frames (COM, argument, invalid operation, index errors) are logged and the next one tried; a frame without any alpha ≥ 1 is
  passed over.
- `FromIco` (:31): first u16 must be 0; entries of 16 bytes; those with length > 0 inside the file. Size and depth are taken from the data (PNG header, or BITMAPINFOHEADER with half the height), not from the directory.
- `FromModule(path, index)` (:49): `LoadLibraryExW(DATAFILE 2 | IMAGE_RESOURCE 0x20)` (this also finds `.mun` files). Error 193 (16-bit) → `PrivateExtractIconsW(path, index, 256, 256, …)`; any other error → exception. `index < 0` = resource id `-index`; else the index-th `RT_GROUP_ICON`; none → null.
  Named groups: the name pointer is kept for the life of the process.
- `DecodeBitmap` (:121): width and height 1–1024; 1, 4, 8, 16, 24, 32 bit; compression 0 or 3 (3 with a 40-byte header: 12 bytes of masks are skipped and ignored); palette `coloursUsed` if 1–256, else `2^bits`; an index beyond it stays black; 16 bit = 5-5-5, `v * 255 / 31`; positive height = bottom up.
  32 bit with any alpha ≠ 0 → alpha used, mask ignored; otherwise alpha from the mask (bit set = transparent); mask missing → opaque.

Tests: `Reads_icon_frames_of_every_depth`, `Reads_black_and_white_icons`, `Takes_the_largest_frame_but_not_a_poorly_coloured_one`, `Reads_png_frames_and_survives_damaged_ones`.

### 2.7 GdiPixels — HBITMAP and HICON → pixels (92 lines)

`GetObject` (≤ 4096 a side), `GetDIBits` 32 bit top-down on the screen DC; failure → warning, null. `FromShellBitmap` (:12): no alpha at all → null if also no colour, else opaque; if any pixel has a colour > alpha + 1, the bitmap is straight already; else un-premultiplied. `FromIcon`: monochrome icons (no colour bitmap):
upper half of the mask = transparency, lower half = colour; without alpha the mask decides.
Tests: `Shell_bitmaps_come_out_upright_with_straight_alpha`, `Shell_bitmaps_without_alpha_are_opaque_and_straight_ones_are_left_alone`.

### 2.8 ImageDecoder (39 lines)

WinRT `BitmapDecoder` (so WIC codecs of the PC decide which formats work, e.g. webp): scaled so that the larger side ≤ **512** (`round_ties_even`, min 1), Fant, BGRA8 straight, EXIF orientation respected, colour managed to sRGB; width and height swapped if the oriented width differs. First frame only.
In Rust: WIC directly (`IWICBitmapScaler` Fant, `IWICColorTransform`) or the same WinRT API; the `image` crate gives other pixels and other formats.

### 2.9 PixelImage, Plate, IconComposer, Resampler — the uniform look (49 + 65 + 156 lines), leaves

- `Bounds(minAlpha)`: box of pixels with alpha ≥ it. `Unpremultiply`: alpha 0 and 255 untouched, `min(255, (c * 255 + a / 2) / a)`.
- `Compose(source, canvas)` (`IconComposer.cs:16`): `all` = box alpha ≥ 4 (none → null); plate if needed; `core` = box alpha ≥ 48, or `all`. `coverage` = Σalpha in core / 255 / side²; scale factor from **0.97** (coverage ≤ 0.78, a shape) linearly to **0.90** (≥ 0.93, a full tile);
  `scale = min(canvas * factor / core.Side, canvas / all.Side)` so shadows are never cut; sizes `clamp(round(size/2)*2, 2, canvas)` (even); placed so that the *core* is centred, clamped into the canvas.
- `Plate.For` (:19): weighted by alpha, ≥ 98.5 % of the picture white (min channel ≥ **215**) → dark plate `#333742`; ≥ 98.5 % black (max channel ≤ **48**) → light plate `#F1F2F5`. Plate: side 0.90 of the canvas, corner radius 0.22 of the side, glyph 0.60, anti-aliased by distance.
- `Resampler.Draw` (:55): separable Catmull-Rom, radius 2 × max(1, step), `f32` accumulators and weights (weights computed in `f64`, normalised), colour weighted by alpha; samples outside the source count as transparent, except that the kernel is cut at the edges when the box spans the whole source dimension. Pixels with alpha ≤ 0.5/255
  dropped; `(value + 0.5)` clamped and truncated.
- For pixel-equal output keep the order of additions and the `f32`/`f64` mix.

Tests: `Light_shapes_get_no_dark_edge`, `Margins_go_and_every_shape_ends_up_about_equally_large`, `Soft_shadows_are_never_cut_off`, `Glyphs_drawn_for_one_theme_get_a_plate`.

### 2.10 PngWriter (103 lines), leaf

8 bit RGBA, chunks IHDR, one IDAT, IEND. Per row all five filters are tried; the smallest sum of absolute signed bytes wins, the first on a tie. zlib level "Optimal". The compressed bytes will differ from another deflate; the pixels must not. The `png` crate is a fair replacement. Test: `Png_files_read_back_exactly`.

### 2.11 IconFire — the burning icon of the uninstall window (393 lines), leaf

`new(icon premultiplied BGRA, side)`, `Draw(now seconds, frame)`, `Finish(now)`, `IsOver(now)`, `Width = round(side * 1.5)`, `Height = round(side * 5/3)`. Pure function of (icon, finish time, now): no random source. Constants `IconFire.cs:10-21`: Left 0.25, Top 0.5; Lighting 0.8 s, Eating 1.7 s, Settling 0.9 s; reach −0.32 → 0.12 while waiting →
1.06; 60 flakes, 30 sparks; colour ramp of 7 stops. Order of drawing: glow, icon, heap of ash, flakes, flames, sparks. `Finish` counts once, not before 0.48 s. `IsOver`: finish + 2.6 s. `now = +∞` draws the end state (reduced animations).
Hash (:386): i32 multiplications wrapping (`x*374761393 + y*668265263 + seed*974711`), then u32 `h ^= h>>13; h*=1274126177; h ^= h>>16; h*=2246822519; h ^ h>>15`, low 24 bits / 2²⁴. The arithmetic is `f64` with `f32` fields; bytes are `value + 0.5` truncated.
The frames of an animation are an accepted difference; port the formulas as they are, it is less work than new ones.

Tests: `Windows/IconFireTests.cs` `Unlit_it_is_the_icon`, `It_waits_until_it_may_have_everything`, `In_the_end_the_ash_lies_still`, `Any_size_and_an_empty_picture_are_fine`, `Colours_never_exceed_their_alpha`.

---

## 3 Launching

Starts apps, opens their folder, writes shortcuts. Depends on: Core (`AppEntry`, `LaunchResult`, `L`, `Log`, `OwnName`), `ShellInterop`,
`KnownFolders`. Used by the app, `Icons` (`CleanPath`, `ShellLinkFile`), `DesktopTidy`, `Uninstalling`. `LaunchInterop.cs` (228 lines) holds only
declarations: `ShellExecuteExW`, `AssocQueryStringW`, `AllowSetForegroundWindow`, `IShellLinkW`, `IPersistFile`, `IApplicationActivationManager`,
environment block, job queries, `SHChangeNotify`.

### 3.1 AppLauncher — entry points (262 lines), StaThread (26 lines, leaf)

`StaThread.Run(name, work)` makes a **new background STA thread for every call**; the result or the exception goes to the returned task. The shell needs an
STA apartment with OLE; do not run this on a pool thread. Thread name `NaRa shell`.

Every public call goes through `Guarded` (`AppLauncher.cs:219`):

| Thrown | Result |
|---|---|
| `FileNotFoundException` | "The program this entry points to no longer exists: {file name of the exception, else the subject}" |
| `UnauthorizedAccessException` | `LaunchErrors.From(5)` |
| anything else | `LaunchErrors.From(HRESULT)` |

**CleanPath** (`:259`): expand `%variables%` of `text.Trim().Trim('"').Trim()`. All leading and trailing quotes go, not only one pair.
**IsGone** (`:250`): only for fully qualified paths; `GetFileAttributes` must say *file not found* or *path not found*. Access denied, unreachable
network and everything else count as **not gone**. A bare name (`notepad.exe`) is never "gone", because Windows looks it up in `PATH` and `App Paths`.

`WindowState` (`:12-17`) is `SW_SHOWNORMAL 1`; only tests change it.

### 3.2 Launching, by kind of target

**File** (`:34`), in this order:

1. `CleanPath`; empty → "This entry has no program to start."
2. `IsGone` → Missing(path).
3. `.lnk` with a dead target (3.6 `FindDeadTarget`) → Missing(target). Left to Windows, a dead shortcut searches the disk for seconds and then reports "cancelled".
4. `ShellExecutor.Execute(path, args, WorkingDirectoryFor(…), asAdmin)`; error → 3.3.

There is **no** check for server paths here: the user asked for exactly this program.

**WorkingDirectoryFor(target, requested)** (`:108`): the requested folder (CleanPath) if it exists; a stale one is ignored, because Windows would refuse the
launch. Else `null` for `.lnk`, `.url`, `.appref-ms` (they carry their own). Else the folder of a fully qualified target; else `null`.

**Item of the Apps folder** (`:48`). The id may come with or without `shell:AppsFolder\` in front.

1. Not as administrator and a *packaged* id (3.5): `AllowSetForegroundWindow(ASFW_ANY = -1)`, `CoCreateInstance(CLSID 45BA127D-10A8-46EA-8AB7-56EA9078943C)`,
   `IApplicationActivationManager::ActivateApplication(id, args or null, 0)`. HR ≥ 0 → done. HR < 0 → warning and go on: some packages (installer stubs,
   apps being updated) refuse this but open through the shell.
2. `SHParseDisplayName("shell:AppsFolder\" + id)`. Fails → "This app is no longer installed, or Windows has not finished registering it."
3. Target of the item (3.6 `TargetOf`) is gone → Missing(target).
4. `ShellExecuteEx` with the ID list (`INVOKEIDLIST`). Working directory: only an existing requested one. Errors name the display name, else the id.

**Address** (`:78`):

1. `Trim`. Starts with `shell:AppsFolder\` (IC) → item of the Apps folder, never elevated.
2. Launchable? Regex `^[a-z][a-z0-9+.\-]+:[^\s\u0000-\u001F]` (IC, culture invariant; `:22`) **and** no control character anywhere (`:92`). A scheme has at least
   two characters, since one would be a drive letter. The character after the colon must not be white space, later spaces are allowed.
   No → "\"{0}\" is not an address Windows can open."
3. Scheme other than `shell`: a handler must exist (`HasHandler :94`): `AssocQueryStringW(ASSOCF_IS_PROTOCOL 0x1000, ASSOCSTR_PROGID 20, scheme)`, then
   `ASSOCSTR_COMMAND 1`; HR ≥ 0 (also `S_FALSE`) **and** length > 1. None → "No installed app handles {0}: links. The program this entry belongs to may have
   been removed." Without this check Windows shows its "find an app in the Store" dialog.
4. `ShellExecuteEx`, never elevated.

**ShellExecutor** (`ShellExecutor.cs`, 55 lines; STA) — `Execute(file, pidl, args, directory, asAdmin, show)` → 0 or a Win32 error:

- First `AllowSetForegroundWindow(-1)`, then `ChildEnvironment.Refresh()` (3.4).
- `fMask` = `NOASYNC 0x100` (the thread ends right after the call) | `FLAG_NO_UI 0x400` | `UNICODE 0x4000` | `FLAG_LOG_USAGE 0x04000000` | `FLAG_HINST_IS_SITE 0x08000000`,
  plus `INVOKEIDLIST 0xC` with an ID list.
- `hwnd` = the foreground window **if it belongs to this process**, else 0. Without an owner UAC may open minimised; with a foreign owner that program would freeze.
- `hInstApp` = the COM site of 3.4. `lpVerb` = `runas` or null. `nShow` = `WindowState`.
- Failure with `GetLastError() == 0` is reported as 2.

**CanRunAsAdmin** (`:125`): address → no. Packaged id → `PackagedApps.IsFullTrust`. Other Apps-folder id → extension of (`TargetPath` ?? launch target).
File → its extension; `.lnk` → extension of (`TargetPath` ?? the path stored in the link). Extensions `.exe .com .bat .cmd .msc` (IC, `:20`). Exception → warning, no.

**Open location** (`:157`). `CanOpenLocation` = packaged or `FindLocation` found something. `FindLocation` (`:183`), first match, each CleanPath and fully qualified:

1. packaged: `InstallLocation` if the folder exists, else `PackagedApps.FindFolder`
2. `TargetPath` that exists as a file
3. launch target of a file entry, as file or folder
4. the first shortcut among the origins that exists
5. `InstallLocation` that exists

A folder is opened itself (`ShellExecuteEx` on its ID list); a file is selected with `SHOpenFolderAndSelectItems(pidl, 0, null, 0)`, whose failure is only logged.
Nothing found: packaged → opens `shell:AppsFolder`; else Missing(`TargetPath`) or "NaRa does not know where {0} is stored."

**CreateDesktopShortcutAsync** (`:207`): into the constructor's folder, else the known Desktop folder (which answers for OneDrive and localised names); created if missing; then 3.7.

### 3.3 LaunchErrors — code → sentence (56 lines), leaf

1. Negative HR with facility 7 → the low 16 bits.
2. 1223, `0x80270000`, `0x80004004` → "user cancelled", which is **not** an error.
3. `name` = file name of the subject (trailing `\` removed), else the subject. `subject` = whole path.

| Codes | Sentence |
|---|---|
| 2, 3 | The program this entry points to no longer exists: {subject} |
| 15, 21, 1005, 1167 | The drive that holds {subject} is not ready. |
| 53, 64, 67, 1203, 1231, 1232 | The network location of {subject} cannot be reached right now. |
| 5 | Windows blocked {name}: this account is not allowed to open it. |
| 32, 33 | {name} is in use by another program. Try again in a moment. |
| 11, 191, 192, 193 | {name} is damaged or is not a program Windows can run. |
| 216 | {name} was made for a different kind of PC, or is damaged. |
| 225, 226 | Windows blocked {name}: the virus protection reported it as harmful. |
| 577, 4551 | Windows blocked {name}: it is not signed by a publisher this PC trusts. |
| 740 | {name} needs administrator rights. Use "Run as administrator". |
| 1259, 1260 | Windows blocked {name}: a policy on this PC does not allow it. |
| 1392, 1393 | {name} is damaged and cannot be read. |
| 1155 as administrator | {name} cannot be run as administrator. |
| 1155, 1156, 1157 | No installed app can open {name}. |
| 8, 14, 1455 | There is not enough free memory to start {name}. |
| 14001 | {name} is missing a component it needs. Reinstalling it usually helps. |
| other | {name} did not start. + " " + reason |

Reason: Windows' own message (`FormatMessage`, in the language of Windows); if that contains `0x` there was none, then "Windows gave no reason (code {0})." with
the code in hexadecimal when negative, else decimal; otherwise "Windows says: {0}". **[platform]** .NET answers "Unknown error (0x…)" for unknown codes; Rust's
`io::Error` words this differently, so test on "FormatMessage found nothing" instead of on the text.

### 3.4 ChildProcessSite, ChildEnvironment, WithheldVariables — a clean environment (177 lines)

Purpose: a program started by NaRa must see what it would see when started by Explorer. `ShellExecuteEx` has no parameter for that, so a COM *site* is given:

- `IServiceProvider {6d5140c1-7436-11ce-8034-00aa006009fa}::QueryService` answers only for `ICreatingProcess {c2b937a9-3110-4398-8a56-f34c6342d244}`.
- `ICreatingProcess::OnCreating(ICreateProcessInputs {f6ef6140-e26f-4d82-bac4-e9ba5fd239a8})` runs right before `CreateProcess`. It is **not** called for elevated
  launches and Store apps, which other processes create. An exception inside is swallowed and logged: failing here would cancel the launch.

Rules:

1. **Private prefixes** (`:57`, IC): `NEXUS_`, `DOTNET_`, `COMPLUS_`, `MICROSOFT_WINDOWSAPPRUNTIME_`.
2. **Overrides** (`:65`): each variable of NaRa with such a prefix whose value differs from the one configured in Windows (user, else machine) → that
   configured value, or *remove*. So a `DOTNET_ROOT` the user set himself is put back, not lost.
3. `ICreateProcessInputs::SetEnvironmentVariable` can replace but not remove (null crashes it). To be removed: `NEXUS_*` are set to `""` (NaRa reads empty as unset);
   the others are **withheld**: taken out of NaRa's own environment while Windows copies it (`:128`). Overlapping launches share one gap by counting; values are given
   back when the last one ends, or after 1000 ms, because a UAC prompt can follow for minutes after the copying.
4. **CreateFlags** (`:115`): in a job whose limits include `BREAKAWAY_OK 0x800` → add `CREATE_BREAKAWAY_FROM_JOB 0x01000000`, so children outlive whatever started NaRa.
5. **Refresh** (`:89`), before each launch: `OpenProcessToken` + `CreateEnvironmentBlock(token, inherit = false)`; entries `NAME=value` end with an empty one and are cut at the
   first `=` **from index 1** (names like `=C:` exist). Private prefixes are skipped; differing values are set in NaRa's own process. Nothing is ever removed.
   Failure → warning. Reason: NaRa runs for weeks, and `PATH` changes meanwhile.

**Rust:** `MICROSOFT_WINDOWSAPPRUNTIME_`, `DOTNET_`, `COMPLUS_` are not set by a Rust program, but a value inherited from *whatever started it* (for example the C# NaRa) still
must not be passed on, so keep the list and add the private variables of the new runtime (`WEBVIEW2_*` if set by the program, `TAURI_*`, `RUST_*`; decide). `std::env::set_var` is not
thread safe on other systems and `unsafe` in edition 2024; on Windows it is `SetEnvironmentVariableW`, which locks **[platform]**.
If the Rust version never sets private variables in its own process, rule 3's withholding becomes unnecessary; rules 4 and 5 remain.

### 3.5 PackagedApps — facts about Store apps (95 lines)

- **IsPackagedAumid** (`:14`): `^[A-Za-z0-9.\-]{3,50}_[0-9a-hjkmnp-tv-z]{13}![^\s!\\/]+$` (IC, culture invariant). In .NET `$` also matches before one final `\n`, in Rust it does not; such an id does not occur. Desktop programs in the Apps folder have free-form ids.
- **FindFolder**: family = text before `!`; `GetPackagesByPackageFamily` (first call must answer 122 *insufficient buffer*), then `GetPackagePathByFullName` for each; the first folder with an `AppxManifest.xml`.
- **IsFullTrust**: only such apps can be elevated. Reads `AppxManifest.xml`, finds the element with local name `Application` whose `Id` equals the part after `!` (IC). If any attribute with local name
  `TrustLevel` is present: true if `mediumIL` (IC). Else true if `EntryPoint` is `Windows.FullTrustApplication` (IC). DTDs are refused. Folder: the entry's `InstallLocation` if it holds a manifest, else `FindFolder`. Cached for the process only on success; read error → false; no folder → false.

### 3.6 ShellLinkFile — .lnk for launching, icons, desktop (127 lines)

A **second** reader beside 1.9, with other rules (buffer 2048 UTF-16 units). STA thread.

- `TryRead`: `IPersistFile::Load(path, STGM_READ)`; `GetPath(SLGP_RAWPATH 4)`; path, working folder and icon with `%variables%` expanded but *not* trimmed; arguments raw; name of
  the ID list (`SIGDN_DESKTOPABSOLUTEPARSING 0x80028000`), present also when there is no path; `IsAdvertised` = data flag `0x1000` (Windows Installer). COM, cast, IO, access errors → warning, `null`.
- `FindDeadTarget` (`:59`): not advertised, and the path `IsGone`. Then `IShellLinkW::Resolve(0, SLR_NO_UI 1 | SLR_NOUPDATE 8 | 1000 << 16)`; `S_OK` and the found path exists → fine (Windows
  tracks moved programs and repairs the link on opening) → `null`. Else the stored target.
- `TargetOf` (`:78`): property `System.Link.TargetParsingPath` (`{b9b4b3fc-2b51-4a42-b5d8-324146afcf25}, 2`) of a shell item; `null` for Store apps.
- `Write`: `SetPath` or `SetIDList`; arguments, folder, icon only if not blank; description cut to **250 UTF-16 units** (the shell refuses more than `INFOTIPSIZE`); `IPersistFile::Save(file, TRUE)`.

### 3.7 ShortcutWriter — new shortcuts (119 lines)

Never overwrites. By kind of entry:

| Entry | Result |
|---|---|
| Address | `.url` |
| Item of the Apps folder | `.lnk` with ID list; id cannot be parsed → `FileNotFound` → Missing |
| `.lnk .url .appref-ms`, unchanged by the user, or unreadable, advertised, without path | plain copy (no overwrite), then attributes `Normal` |
| `.lnk` with the user's own arguments or folder | new `.lnk` to its program; arguments and folder of the entry, else of the link; icon of the link, else of the entry, else the program |
| Other file or folder | must exist; working folder of the entry, else its own; icon only if the file exists |

- **.url text** (`:83-97`): `[InternetShortcut]\r\nURL=…\r\n`, and if an icon file (`IconPath` ?? `TargetPath`) exists `IconFile=…\r\nIconIndex=n\r\n` (n = `IconIndex` only with an `IconPath`, else 0).
  UTF-16LE **with BOM**: Windows reads INI files as ANSI or as UTF-16 with BOM.
- **SafeName** (`:99`): invalid file name characters (`"<>|:*?\/` and 0–31) → space; runs of spaces → one; at most **120 UTF-16 units**, never splitting a surrogate pair; end trimmed of `.` and space;
  empty → `Shortcut`; if the part before the first `.` is `CON PRN AUX NUL COM1-9 LPT1-9` → `_` in front.
- **UniquePath**: `name.ext`, `name (2).ext`, `name (3).ext` …
- Afterwards `SHChangeNotify(SHCNE_CREATE 2, SHCNF_PATHW 5, path)`.

### 3.8 Tests

`Windows/AppLauncherTests.cs` (real processes, hidden windows): starting `Starts_a_program_with_arguments_in_its_own_folder`, `Starts_a_batch_file_in_the_requested_folder`,
`A_missing_start_folder_falls_back_to_the_folder_of_the_program`, `Items_without_a_path_start_the_same_way`, `Typed_Apps_folder_addresses_mean_the_app`; environment `Variables_meant_for_NEXUS_do_not_leak`,
`Variables_the_user_configured_in_Windows_are_put_back`, `Programs_get_the_environment_as_it_is_now`, `Overlapping_launches_give_every_variable_back`; failures `Missing_programs_are_named`,
`Files_that_are_not_programs_fail_with_a_sentence`, `An_app_that_left_the_Apps_folder_is_reported`, `Rejects_text_that_is_no_uri`, `A_protocol_without_a_program_is_explained_instead_of_opening_the_Store`,
`Saying_no_to_UAC_is_not_an_error`, `Errors_read_like_sentences`; facts `Knows_what_can_be_elevated`, `Reads_the_trust_level_of_a_package`, `Tells_packaged_ids_from_others`,
`Location_prefers_the_program_then_the_shortcut_then_the_folder`; shortcuts `Creates_a_shortcut_to_a_Store_app`, `Creates_a_shortcut_to_a_program_without_ever_overwriting`,
`A_shortcut_made_from_a_shortcut_is_a_copy_or_carries_the_new_arguments`, `A_shortcut_to_an_address_is_a_url_file`, `A_shortcut_to_something_gone_fails_and_creates_nothing`, `Names_become_valid_file_names`,
`Long_names_are_cut_without_splitting_a_character`. Not covered by a test: the real UAC prompt, `BREAKAWAY`, `FindDeadTarget` with a tracked move.

---

## 4 Integration

Everything that ties the program to the desktop: windows, tray, keys, start-up. Depends on Core and `WindowInterop.cs` (262 lines of declarations). Constants
of Windows are given with their numbers, since those are what the source holds.

### 4.1 MessageWindow — a hidden window that hears Windows (136 lines)

A top-level window, **not** message-only (`HWND_MESSAGE`), because those get no broadcasts. `WS_POPUP`, `WS_EX_TOOLWINDOW`, never shown; class `NaRa.MessageWindow.<pid>.<n>`, title `NaRa`.
Lives on the UI thread; `Dispose` must run there.

- `ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW 1)` for `TaskbarCreated` (registered message) and the tray message `WM_APP+1`, so that Explorer reaches an elevated copy.
- Timer 1: `WM_SETTINGCHANGE`, `WM_THEMECHANGED`, `WM_DWMCOLORIZATIONCOLORCHANGED`; timer 2: `WM_DISPLAYCHANGE`. Each restarts its timer with **250 ms**, so a burst gives one event.
- `After(id, ms, action)`: one-shot timer for the tray.
- `WM_QUERYENDSESSION` → 1. `WM_ENDSESSION` with `wParam ≠ 0` → `SessionEnding`, **once**; settings are saved there.
- `WM_CLOSE` → event `CloseRequested`, returns 0; the window is not destroyed (`taskkill` without `/F`, installers).
- An exception in a handler is logged and the message goes to `DefWindowProc`. In Rust: no panic may cross the window procedure.

Tests `Windows/WindowIntegrationTests.cs`: `Bursts_of_system_changes_arrive_as_one_event`, `Session_end_is_announced_once_and_only_when_it_happens`, `A_close_request_does_not_destroy_the_window`.

### 4.2 BottomMostWindow — "live on the desktop" (161 lines)

Keeps the main window directly above the desktop and below everything else. Created and disposed on the window's thread.

- `SetWindowSubclass(hwnd, proc, 0x4E58)`; fails on another thread → `Win32Exception`. `SetWinEventHook(EVENT_SYSTEM_FOREGROUND 3, 3, WINEVENT_OUTOFCONTEXT 0)`. Timer `0x4E59`, 200 ms.
- `WM_WINDOWPOSCHANGING` (`:61`): raised and `SWP_NOZORDER` set → only add `SWP_NOOWNERZORDER`. Else `hwndInsertAfter` := target (`HWND_BOTTOM` normally), clear `SWP_NOZORDER`, add `SWP_NOOWNERZORDER`
  (without it menus and dialogs of our own would sink too).
- `WM_SYSCOMMAND` with `wParam & 0xFFF0 == SC_MINIMIZE 0xF020` → swallowed. `WM_SIZE` with `SIZE_MINIMIZED` ("minimise all" does not ask) → `ShowWindowAsync(SW_SHOWNOACTIVATE 4)`.
- **"Show desktop"** does not minimise windows, it lifts the desktop over them, and a change of the active window is the only notice. So on each foreground change now and again after 200 ms (`:104`):
  1. Desktop window = `DesktopIcons.FindHost` (4.13). Is it above us? Then insert after `GetWindow(desktop, GW_HWNDPREV)`, i.e. directly above the desktop but below the taskbar.
     Still not above → `HWND_TOPMOST` if the desktop is topmost, else `HWND_TOP`. Mark *raised*.
  2. Raised, but other *visible* windows are between us and the desktop (topmost ones do not count while we are topmost) → `HWND_NOTOPMOST` if needed, `HWND_BOTTOM`, no longer raised.
- Walking the window order stops after 5000 steps, because the list can change underneath.

Test: `The_desktop_window_stays_at_the_bottom_and_follows_a_raised_desktop` (a stand-in window plays the desktop).

### 4.3 DesktopFlame — the fire on the desktop (442 + 76 lines)

A layered window that burns above everything, can be dragged, and shows how busy the PC is. Rules of the picture are in Core (`FireFilm`, `FirePainter`, `FlameMood`).

- **Own thread**, STA, stack 256 KB, name `Desktop fire`, own message loop. Class `NaRa.DesktopFlame.<pid>.<tid>`; `WS_POPUP`; `WS_EX_LAYERED | TOOLWINDOW | NOACTIVATE`; hand cursor 32649.
  Commands arrive as `WM_APP+1` (changed) and `WM_APP+2` (put out). **Its events are raised on this thread.**
- Drawing: `UpdateLayeredWindow(…, ULW_ALPHA 2)` from a premultiplied 32-bit top-down DIB. Frame timer 50 ms; 500 ms while covered.
- No drawing at all when animation is off, the session is locked (`WM_WTSSESSION_CHANGE` 7/8) or the display is off (`GUID_CONSOLE_DISPLAY_STATE 6fe69556-704a-47a0-8f24-c28d936fda47`, data 0).
- **Covered** (`DesktopFlame.Place.cs:44`), looked at every ≥ 500 ms, walking up at most 5000 windows: one of them fully covers it (without its empty 10 % at the bottom), is visible, not minimised, not cloaked (`DWMWA_CLOAKED 14`) and cannot shine through. *Shines through* (`:64`): `WS_EX_LAYERED` **or** `WS_EX_TRANSPARENT`; or `WS_EX_NOREDIRECTIONBITMAP 0x200000` and (topmost, or without a caption and not the foreground window).
- Mood: `PcLoad.Highest` (4.8) if it follows the PC, else it relaxes.
- **Place** (`:15`): 96 DIP, margin 24 DIP, 10 % empty below the flame. No monitors → nothing. No saved spot → main monitor (the one at 0,0, else the first), lower right corner, **lower left in Arabic**. A saved
  spot is clamped to ±2^20, goes to the monitor nearest to its centre (squared distance), and is kept inside the work area, whose bottom is extended by `int(height × 0.10)` so that the foot stands on the taskbar.
- Mouse: `WM_MOUSEACTIVATE` → `MA_NOACTIVATE 3`. A drag starts beyond `SM_CXDRAG 68` for that DPI; press and release without drag = click. `WM_CAPTURECHANGED` ends a drag: clamp, save, event `Moved`. `WM_DPICHANGED` during a drag scales the grip;
  otherwise, and after `WM_DISPLAYCHANGE`, it is placed again after 600 ms.
- `WM_CLOSE` is ignored. Right click: `NativeMenu` (4.7), then the foreground is given back. Tooltip `tooltips_class32` with `LPSTR_TEXTCALLBACK -1`, answered at `TTN_GETDISPINFOW -530` with at most 80 characters: "CPU {0}%, graphics {1}%" or "CPU {0}%"; right-to-left style in Arabic.
- Any exception → log "The fire on the desktop went out", window gone, the program goes on.

Tests `Windows/DesktopFlameTests.cs`: `It_starts_in_a_lower_corner_of_the_main_monitor_with_its_foot_on_the_taskbar`, `It_stays_where_the_user_put_it_in_the_size_of_that_monitor`, `It_comes_back_onto_a_monitor_that_exists`,
`Only_windows_nothing_shines_through_let_it_rest`, `The_processor_is_busy_when_it_is_not_idle`, `The_load_is_measured_only_while_somebody_follows_it`.

### 4.4 DesktopTidy — move app shortcuts off the desktop and back (196 lines)

STA thread `NaRa desktop`. Looks at the user's and the public desktop, not into folders on them.

**IsAppShortcut** (`:141`):

- `.appref-ms` → yes.
- `.url` → the first line starting with `URL=` anywhere (read as UTF-8, no sections: a *third* simple reader) is launchable (3.2) and its scheme is none of `http https file ftp mailto`.
- `.lnk` (3.6): advertised → yes. With a path: not a folder; extension in `.exe .com .bat .cmd .msc .cpl .appref-ms`; not NaRa itself (`OwnName.IsOwnProgram` of the file name, or the running program);
  `explorer.exe` only without arguments or with `shell:AppsFolder` in them. Without a path: the ID list name does not start with `::` (a place such as "This PC") and is a packaged id or can be parsed under `shell:AppsFolder`.

**Find** (`:37`): the above **and** the caller's `isKnownApp`; sorted by name, *current culture*, ignoring case.

**Archive** (`:45`): distinct paths (IC) → free name in the archive folder (` (2)` …) → move (4.5) → list of (original, archived, local time with offset).
**Restore** (`:70`): file = the archived path, else the same name in today's archive folder (OneDrive may have moved Documents). Missing: something is at the original place → counts as back; else failed. Target: the public desktop
if it came from there (IC), else the user's *current* desktop, not the recorded one.
**Perform** (`:97`): two groups: what this account may move (`CanMoveAway` and `CanAddTo`) goes without a question; all others in **one** elevated operation. Result: moved, failed, cancelled (either group).

Tests `Windows/DesktopTidyTests.cs`: `Lists_app_shortcuts_and_nothing_else`, `Tells_Store_apps_from_places`, `Moves_shortcuts_away_and_back`, `What_cannot_be_moved_is_reported_and_the_rest_still_moves`, `Restoring_copes_with_changes_in_between`,
`Restoring_works_after_OneDrive_moved_the_desktop_and_Documents`.

### 4.5 FileMover — moving the way Explorer does (205 lines)

`IFileOperation` (CLSID `3ad05575-8857-4850-9277-11b85bdb8e09`, IID `947aab5f-0a5c-4c13-b4d6-4bf7836fc9f8`) on an STA thread, all moves as one operation, so at most one UAC prompt and one Ctrl+Z.

- Flags: `SILENT 4 | RENAMEONCOLLISION 8 | NOCONFIRMATION 0x10 | ALLOWUNDO 0x40 | NOCONFIRMMKDIR 0x200 | NOERRORUI 0x400 | ADDUNDORECORD 0x20000000`; elevated also `SHOWELEVATIONPROMPT 0x40000` (else `NOERRORUI` swallows the
  UAC prompt) and `REQUIREELEVATION 0x10000000` (skips the "you need permission" question before it). Owner window set.
- A progress sink (`04b0f1a7-9490-44bc-96e1-4296a31252e2`) learns the final name in `PostMoveItem`.
- **The disk has the last word:** moved = the source is gone and the target exists, whatever HRESULT came back.
- Cancelled = not everything moved, and (HR is `0x800704C7`, `0x80270000`, `0x80004004`, or aborted while elevated).
- `CanMoveAway` = `CreateFileW(DELETE 0x10000)`, `CanAddTo` = `CreateFileW(FILE_ADD_FILE 2)`; share 7, `OPEN_EXISTING`, `BACKUP_SEMANTICS | OPEN_REPARSE_POINT`. Only error **5** means no: elevation does not help against a missing or locked file.

### 4.6 GlobalHotkey (99 lines)

`RegisterHotKey(hwnd, id, modifiers | MOD_NOREPEAT 0x4000, vk)`; ids from `0x4E01`, one per object. Gesture parsing is Core.

- Same gesture again → success without doing anything. `null` → release. Unusable → "Use Ctrl, Alt or Win together with another key, or a function key."
- **The new one is registered before the old one is released**; a refused one leaves the old one working.
- Error 1409: with Win "{0} is reserved by Windows or used by another app. Pick a different shortcut.", else "{0} is already used by another app. Pick a different shortcut." Other: "Windows did not accept {0} as a shortcut (code {1})."
- `IsAvailable`: true for the own one, else a trial registration on the thread.

Tests: `A_refused_hotkey_leaves_the_previous_one_active` (WindowIntegrationTests), `HotkeyGestureTests.cs` (`Round_trips`, `Rejects_unusable`).

### 4.7 TrayIcon (267 lines), NativeMenu (57 lines)

- `Shell_NotifyIconW`, id 1, `NOTIFYICON_VERSION_4`. Add fails → delete, add again; then 20 retries every **1500 ms** (at sign-in the taskbar comes later). Added again on `TaskbarCreated`.
- Limits in UTF-16 units: tip 127, balloon title 63, text 255; blank text → one space (else no balloon). `NIIF_USER 4 | LARGE_ICON 0x20 | RESPECT_QUIET_TIME 0x80`.
- `NIN_SELECT` → activated; `NIN_KEYSELECT` is debounced for 150 ms (Enter sends it twice); `WM_CONTEXTMENU` → menu at the *signed* coordinates in `wParam`; `NIN_BALLOONUSERCLICK` → event. Nothing chosen → `NIM_SETFOCUS`.
- Icon: `PrivateExtractIconsW` at `SM_CXSMICON 49` for the DPI of the monitor of `Shell_TrayWnd`; balloon icon at `SM_CXICON 11`; loaded again when that size changes.
- Dark menus: undocumented `uxtheme.dll` ordinals 135 `SetPreferredAppMode` (2 dark, 3 light) and 136 `FlushMenuThemes`; missing → light menu.
- `NativeMenu`: command id = index + 1; `MF_GRAYED 1`, `MF_CHECKED 8`, `MF_SEPARATOR 0x800`, one default item. `SetForegroundWindow` first, then `TrackPopupMenuEx(RETURNCMD 0x100 | NONOTIFY 0x80 | RIGHTBUTTON 2 | BOTTOMALIGN 0x20`, in Arabic `| LAYOUTRTL 0x8000)`, then `PostMessage(WM_NULL)`:
  without these two the menu does not close on a click elsewhere.

No tests; checked by hand and in the trials.

### 4.8 PcLoad — how busy the PC is (190 lines)

- Runs only while somebody follows (`Follow()` returns a handle; counted). A look every **2 s**, counted from the end of the last. The first look is a baseline; `Current` is `null` until the second and when nobody follows. Opening the graphics counter can take half a second, so it is done in the background.
- Processor: `GetSystemTimes`; `clamp(1 − Δidle / (Δkernel + Δuser), 0, 1)`: kernel time contains idle time.
- Graphics: PDH, `PdhAddEnglishCounterW("\GPU Engine(*engtype_3D)\Utilization Percentage")` (names are translated otherwise), `PdhGetFormattedCounterArrayW(PDH_FMT_DOUBLE 0x200)`; `PDH_MORE_DATA 0x800007D2` → buffer × 1.25, at most 4 MB. Items with status ≤ 1 and a finite value are summed per **the part of the name from `luid` on**; the highest sum / 100, clamped.
  *Quirk:* that part still contains the engine number (`luid_…_phys_0_eng_3_engtype_3D`), so with several 3D engines on one chip they are not added up. Keep, or decide (section 10).
- Broken counters → graphics `null`; never an error. `Highest` = the greater of both.

### 4.9 MonitorLayout (106 lines, leaf), WindowPlacementHelper (102 lines)

Pure geometry, no Windows calls:

- `Scale(dip, dpi)` = round(dip × dpi / 96), .NET **banker's rounding** (`f64::round_ties_even`).
- `Restore` (`:44`): the saved position is **kept** if at least **60 %** of the area is visible in the work areas (sum over all monitors), its title bar is reachable (32 DIP high, at least 100 DIP wide, half of the height visible), and — for a maximised window, when the saved monitor still exists — it is on that monitor.
  Target = the monitor it overlaps most if kept, else the monitor of the saved device name (IC), else the nearest to its centre. Ratio = target DPI / saved DPI (1 if none was saved). Kept and |ratio − 1| < 0.001 → returned unchanged, to the pixel. In all other cases width and height × ratio, then clamped into the work area.
- `Centre` with a vertical bias 0–1; the horizontal half is an integer division. `FittingSize` never exceeds the work area.

Windows side: `Capture` takes the *normal* position (`GetWindowPlacement`), shifted by (work area − monitor) when minimised or maximised, since those are workspace coordinates; "maximised" = zoomed, or minimised with `WPF_RESTORETOMAXIMIZED 2`. `Move` leaves the minimised or maximised state with `SW_SHOWNOACTIVATE` and calls
`SetWindowPos` **twice**, because the first can change the DPI. A hidden window is cloaked meanwhile (`DWMWA_CLOAK 13`), so nothing flashes, and the foreground is given back. `MirrorFrame` = `WS_EX_LAYOUTRTL`.

Tests `Windows/MonitorLayoutTests.cs`: `Visible_windows_stay_exactly_where_they_were`, `A_window_of_an_unplugged_monitor_moves_to_the_nearest_one`, `A_window_mostly_off_screen_is_pulled_in`, `A_window_larger_than_the_monitor_is_made_to_fit`, `Size_follows_the_scaling_of_the_monitor`,
`A_maximised_window_returns_to_its_own_monitor`, `Centres_with_a_vertical_bias`, `The_smallest_window_grows_with_the_scaling_but_always_fits`, `The_first_window_and_the_quick_search_fit_small_screens`, `Finds_the_monitors_of_this_PC`; `WindowIntegrationTests.cs`: `A_window_position_survives_a_round_trip`,
`A_hidden_window_whose_monitor_is_gone_comes_back_on_screen`, `A_minimised_window_still_tells_its_position`.

### 4.10 SingleInstance — one copy per user and session (215 lines)

Identity `<name>.<user SID>.<session id>`. The app's name is `NEXUS`, or `NEXUS-` + the first 12 upper-case hex digits of SHA-256(UTF-8 of lower-cased `NEXUS_DATA`) when that variable is set (`src/Nexus.App/Program.cs:19-24`): a copy on test data must not be taken for the real one.

**Start** (`Program.cs`): `TryAcquire` → else `Signal(args, 4000 ms)` and exit 0 → no answer: `TryAcquire` once more (the other was just closing) → else exit 0. Then the current directory becomes the user's profile, or started programs would keep the program folder locked.

- Mutex `Local\<identity>`, not owned: its **existence** counts; Windows removes it with the last process. Access denied (the other copy is elevated) → "another runs".
- Pipe `<identity>`, byte mode; protected ACL with full control for the user's SID only. Not .NET's `CurrentUserOnly`, which also refuses the same user with administrator rights. The session is part of the name since pipes are shared by all sessions.
- Message: `i32` LE magic `0x5355584E`; `i32` count ≤ 64; each `i32` byte length ≤ 32768 + UTF-8. The sender cuts each argument at 8192 UTF-16 units. Anything else → the client is dropped. Answer: one byte `0x2A`, sent before the arguments are delivered; then the server waits for the client to close.
- Server: one client at a time, **3 s** for each; an error → 500 ms pause, then on. Arguments that arrive before the first handler are kept for it. Events come on a background thread.
- Client: `GetNamedPipeServerProcessId` + `AllowSetForegroundWindow(pid)`: only it may pass on the right to come to the front. Impersonation level *Identification*.

Arguments (`StartupOptions`, App): `-`, `--`, `/` trimmed, lower case: `autostart minimized search settings rescan quit updated`, or the path of a pack file, made absolute **before** it is sent.

Tests `Windows/SingleInstanceTests.cs`: `Only_one_runs_and_it_gets_the_arguments_of_the_others`, `Signalling_nobody_gives_up_in_time_and_the_place_is_free_again`, `Garbage_and_silent_clients_do_not_stop_it`, `Simultaneous_starts_all_get_through`.

### 4.11 ForegroundHelper (53 lines)

Show or restore; `SetForegroundWindow`; refused → send an empty `INPUT` with `SendInput` (makes this process the last to have had input) and again; refused → `AttachThreadInput` to the foreground thread, unless that window is hung, `BringWindowToTop`, `SetForegroundWindow`, detach. Still refused → warning. Returns nothing the user would see.

### 4.12 StartupManager (67 lines), StartupPrograms (70 lines)

**Own start entry** (HKCU): `…\CurrentVersion\Run`, value `NaRa` = `"<program>" --autostart`. `…\Explorer\StartupApproved\Run`, value of the same name: first byte **odd** = switched off in Task Manager → state `BlockedInWindows`. Switching on or off always deletes the approval value. Errors → false / off.
Tests `Windows/StartupManagerTests.cs`: `Switches_on_and_off`, `Respects_Task_Manager_until_switched_on_again`.

**Everything that starts with Windows** (only read, for the diary): HKCU `Run`; HKLM `Run`; HKLM `WOW6432Node\…\Run` (approval key `Run32`); both start-up folders except `desktop.ini`. Key `{hive}\{approval}\{name}` or `{hive}\StartupFolder\{name}`, hive written `CurrentUser` / `LocalMachine` (names of a .NET enum, **stored in the diary**, so keep them).
Allowed = no approval value, or first byte even. Program from the command by `RegistrySource.ProgramOf` (1.12). Reading fails → `null` for the whole list, not an empty one, or the diary would report everything as removed. Description only for files that are not remote.
Tests `Windows/StartupProgramsTests.cs`: `Takes_a_command_apart`, `Reads_what_this_PC_starts`.

### 4.13 DesktopIcons (93 lines) — show and hide the desktop icons

Host = `Progman`, or the `WorkerW` that has a child `SHELLDLL_DefView`. State = `WS_VISIBLE` of its `SysListView32`; not found → registry `Explorer\Advanced\HideIcons`. Switching: `SendMessageTimeoutW(view, WM_COMMAND, 0x7402, 0, SMTO_ABORTIFHUNG 2, 3000 ms)`, **once**, because it is a toggle; then up to 25 × 20 ms for the state to follow; if it does not, `HideIcons` is written.
Test: `Reads_the_state_of_the_desktop_without_changing_it`.

### 4.14 Small ones

- **DiskNames** (33, leaf): volume serial number as `X8` of a fixed or removable drive; `null` for the system drive and all others. Cached per object. Used to know a drive again under another letter.
- **MemoryTrimmer** (44): .NET garbage collection modes and `K32EmptyWorkingSet`. Only the working-set part can mean something in Rust; memory is an accepted difference, so leave it out first.
- **SystemAppearance** (47, leaf): accent colour from WinRT `UISettings` as `#RRGGBB`, failure → `#0078D4`; dark = `AppsUseLightTheme == 0`; `SPI_GETHIGHCONTRAST 0x42`; `SPI_GETCLIENTAREAANIMATION 0x1042`, failure → animations on. Test `Reads_the_appearance_and_trims_memory`.
- **SetupRunner** (52): see 8.2. Tests `Windows/SetupRunnerTests.cs`: `The_setup_is_told_where_this_copy_is`, `Settings_of_the_runtime_are_not_passed_on`, `Only_a_copy_with_an_uninstaller_was_installed`, `A_file_that_is_locked_against_changes_can_still_be_started`, `What_windows_does_not_start_is_an_error_for_the_user`.

---

## 5 Uninstalling

"Burn it (force uninstall)": run the app's own uninstaller, then offer what is left. **The rules are in Core** (`UninstallPlanner`, `PathGuard`, `RegistryGuard`, `RegFile`, `UninstallCommand`, `Reclaimed`); this folder reads the PC for them
and does only what they allow. Every reason why something stayed is English up to the end (for the log) and translated last (`ForceUninstaller.cs:157`).

**The most dangerous part of the program. Port the guards and their tests first, then the readers, and the parts that remove something last.**

### 5.1 ForceUninstaller — the order of things (178 lines)

Every call on a new STA thread `NaRa uninstall`, except where noted.

| Call | Does |
|---|---|
| `PlanAsync` (one or many), `LeftoversAsync`, `PreviewAsync` (`:43-60`) | Only read. Many apps share one reading of the PC. `LeftoversAsync` reads without the list of entries |
| `StartUninstallerAsync(plan, quiet)` (`:65`) | No command → "{0} has no working uninstaller." Address (for example of a game launcher) without handler → "The program that installed {0} is no longer there." Else `ShellExecutor` with the folder of the program as working directory, **not** elevated (an uninstaller asks itself). Returns once it runs: many hand over to a copy of themselves, so its end says nothing |
| `Quiet`, `RunsByItself` (`:76`) | The quiet command of the *first* record, only if it differs from the visible one |
| `WaitForWindowsInstallerAsync` | 5.8, at most 2 min |
| `IsStillInstalledAsync` | Records read again; pool thread |
| `RemoveStoreAppAsync` (`:87`) | WinRT `PackageManager.FindPackagesForUser("", family)` without frameworks and resource packages; none → "{0} is no longer installed."; one with `SignatureKind.System` → "{0} is a part of Windows and can't be uninstalled."; else `RemovePackageAsync(fullName)` one after the other, stop at the first error. Current user only |
| `RunningAsync`, `CloseAsync` | Programs in the chosen *install folders* and *program files* (5.5); patience 8 s |
| `RemoveAsync(plan, chosen, owner, attended)` (`:130`) | below |

**RemoveAsync**

1. The list is **made again** now; the one the user saw may be minutes old. A chosen item no longer on it is not touched: gone → counts as removed; else "it changed in the meantime, so NaRa left it alone".
2. Files and folders → `Recycler` (5.2) with a check that is asked again for each path right before (`:161`): shortcuts must lie in a known shortcut folder (below it for Start menu and Quick Launch, directly in it for the desktops) and still be a readable shortcut; all else goes to `UninstallPlanner.RefuseNow`.
3. If an *install folder* could not be removed, all registry items except those of kind *SoftwareKey* stay: "it is kept because the program's folder is still there". The program still needs them, and Windows needs the record to uninstall it another day.
4. Registry items → `RegistryRemover` (5.3), backup folder `Documents\NaRa\Removed apps\<app> yyyy-MM-dd HHmm`, then ` (2)`…; local time, invariant culture; `null` in the report if there were no entries or nothing was written.
5. If an install folder went: `Mentions` (5.7) of it.
6. Report: items in the order of the choice, each with reason and place in the bin.

### 5.2 Recycler — into the Recycle Bin or not at all (160 lines)

`IFileOperation::DeleteItem` on an STA thread.

- Only existing paths; two groups: `CanMoveAway` (4.5) first, then the rest elevated, so there is at most one question.
- Flags: `NOCONFIRMATION 0x10 | ALLOWUNDO 0x40 | NOERRORUI 0x400 | WANTNUKEWARNING 0x4000 | RECYCLEONDELETE 0x80000 | ADDUNDORECORD 0x20000000`; elevated also `0x40000 | 0x10000000`; nobody there (`attended` false) also `SILENT 4`. `WANTNUKEWARNING`: Windows asks before it destroys what is too big for the bin.
- `check(path)` before queuing; `SHCreateItemFromParsingName` fails → "Windows could not open it".
- **PreDeleteItem in the sink is the real guard** (`:116`): it is called at the last moment, after the UAC prompt. No path → abort. `check` says no (a link took the folder's place meanwhile) → abort, remember why. `TSF_DELETE_RECYCLE_IF_POSSIBLE 0x80` not set, i.e. Windows is about to delete for good → abort: "this drive has no Recycle Bin, or it is switched off".
- `PostDeleteItem` tells the place in the bin (`SIGDN_FILESYSPATH 0x80058000`).
- **The disk has the last word**: a queued path that no longer exists was removed. Else: bin missing, refused, declined ("administrator rights were not given" / "it was cancelled"), or if nothing stopped the operation: "something in it is in use. Restart Windows and try again" when it may be moved, else "Windows did not allow it".
- An abort ends the *whole* operation, so the others are started again without the item, in a loop, until none is left or a round changed nothing.

**Rust:** the sink is a COM object implemented in Rust (`windows` crate, `#[implement(IFileOperationProgressSink)]`); a panic must not cross it. Return `E_ABORT` as in the source.

### 5.3 RegistryRemover — save, verify, remove (147 lines)

Per item, in this order (`:22`): `RegistryGuard.Allows` no → `PathGuard.Unclear`; does not exist → counts as gone; cannot be saved → "it could not be saved first"; else saved.

- **Save** (`:54`): `NN <name>.reg` (number from 01). A *value* is written by `RegFile.Value` (UTF-16LE with BOM; only `REG_SZ` and `REG_EXPAND_SZ`, not expanded; another type → not saved → not removed). A *key*: `System32\reg.exe export <key> <file> /y /reg:64`, hidden, 30 s, exit code 0. Then the file is read back and must contain `[<key>]` (IC): an export that failed half way is no backup.
- **Own entries** (HKCU): `DeleteSubKeyTree` / `DeleteValue`, then looked at again.
- **HKLM**: all together, so that Windows asks once. `removal.tmp.reg` (`RegFile.Removal`) is written, **opened with share *read only*, read back and compared**, and stays open while `reg.exe import "<file>" /reg:64` runs with verb `runas`, hidden, 60 s: what runs with administrator rights must be what was written here. Refused (1223) → "administrator rights were not given"; still there → "Windows did not allow it". The file is deleted.
- **Exists**: an answer that cannot be had counts as *there*.
- **FileName** (`:142`): `\/:*?"<>|` and control characters → `_`; trimmed of space and `.`; at most 60 UTF-16 units, trimmed again; empty → `app`. *Quirk:* this cut can split a surrogate pair, unlike 3.7.

### 5.4 PcReader (115 lines), PcView (109 lines), UninstallPlaces (107 lines)

**PcReader** — what the rules need to know, only reading, 64-bit registry view with `WOW6432Node` written out:

- *Records*: each sub key of the uninstall keys: `DisplayName`, `Publisher`, `InstallLocation` (as path, else as written), `DisplayIcon` (path part), `UninstallString`, `QuietUninstallString` (expanded), `SystemComponent ≠ 0` → hidden, `NoRemove ≠ 0`. Texts trimmed, blank = none; numbers only if DWORD. Dropped if name, folder and command are all missing.
- *App Paths*, *Run* and *RunOnce* entries whose program can be read from the command.
- *Shortcuts* (`:68`): below the Start menus and Quick Launch; only directly on the desktops and in NaRa's archive of tidied shortcuts. Null for a file that is itself a link, only in the cloud, or unreadable. `MsiGetShortcutTargetW` gives the product code of advertised shortcuts.
- One key that cannot be read is logged and skipped.

**PcView** — **"no answer" is never "gone"**, and every doubt is on the side of leaving alone:

| Question | How | In doubt |
|---|---|---|
| `Exists` | `GetFileAttributes` | only *file/path not found* and invalid names = no; refused, unreachable → **yes** |
| `IsOnFixedDrive` | `GetDriveType` fixed and ready | no |
| `LongPath` | `GetLongPathNameW`, 1024 units | the path as it is |
| `RealPath` | `CreateFileW(access 0, share 7, BACKUP_SEMANTICS)`, `GetFinalPathNameByHandleW`, 4096 | none |
| `HasLink` | each part of the path: reparse point or cloud only | **yes** |
| `Folders`, `SubKeys` | one level, no reparse points | empty |

`RegistryPath.Open` knows only `HKEY_LOCAL_MACHINE` and `HKEY_CURRENT_USER`.

**UninstallPlaces.OfThisPc** (`:23`) — the only place that names real folders; tests build their own. Each path through `PathGuard.Canonical`, longer than 3 characters, distinct (IC).

| List | Content |
|---|---|
| Program roots | Program Files, Program Files (x86), `%LOCALAPPDATA%\Programs`, `{6D809377-6AF0-444B-8957-A3773F02200E}`, `%ProgramW6432%` |
| Data roots | Roaming, Local, LocalLow `{A520A1A4-1780-4FF6-BD18-167343C5AF16}`, ProgramData |
| Shared | `{5CD7AEE2-2219-4A67-B85D-6C9CE15660CB}`, `{BCBD3057-CA5C-4622-B42D-BC56DB0AE516}` (per-user program folder and its common part, as Windows names them), all game libraries (Steam and its `common`, parents of Epic games, parents of GOG games from the registry) |
| Sealed, never touched | Windows, `{F7F1ED05-9F6D-47A2-AAAE-29D317C6F066}`, `{DE974D24-D9C6-4D3E-BF91-F4455120B917}`, `{FD228CB7-AE11-4AE3-864C-16F3910AB8FE}` (Common Files, Fonts), NaRa's data, `Documents\NaRa`, program folder, both old and new names of it, Temp, `<data root>\Microsoft`, `Local\Packages`, `Local\Temp`, `LocalLow\Temp`, Start menus |
| Personal | 14 known folders (`:69-75`: Desktop, Documents, Downloads, Pictures, Music, Videos, Saved Games, Favorites, Contacts, Links, Searches, 3D Objects, Public …), `OneDrive*` variables, OneDrive accounts from the registry, `<profile>\OneDrive` |
| Registry | `Uninstall`, `App Paths`, `Run`, `RunOnce` under `HKLM\SOFTWARE`, `HKLM\SOFTWARE\WOW6432Node`, `HKCU\Software` |

The Rust version must seal **both** programs' folders: its own and those of the C# NaRa.

### 5.5 RunningPrograms (87 lines)

A program is found by the **file it was started from** (`OpenProcess(QUERY_LIMITED_INFORMATION 0x1000)`, `QueryFullProcessImageNameW`, 1024 units), never by its name. Not meant: this process, this program file, any NaRa, everything in the Windows folder. Closing: `CloseMainWindow` (`WM_CLOSE` to the main window) → look every 250 ms until the patience ends → for the rest open with
`TERMINATE 1`, **ask the path again through this handle** (the number may belong to another program by now), `TerminateProcess(…, 1)` → 300 ms → return what still runs. Processes that may not be opened are skipped and therefore not reported.

### 5.6 SpaceMeter (74 lines), FolderSize (26 lines, leaf)

"How much room did that make": measured before and after, only reading, never throws, `null` when unknown.

- Before: places = leftovers without registry items, or for a Store app its install folders plus `Local\Packages\<family>`. The program lies in none of them → `null`, because more will go than was counted. Places inside others are left out.
- `FolderSize.Measure`: at most **10 s** each; skips reparse points, `Offline`, `RecallOnOpen 0x40000`, `RecallOnDataAccess 0x400000`; logical length, not size on disk. Too slow → incomplete → the whole answer `null`.
- After: Store apps get up to 10 × 200 ms, since Windows tidies up after it has said "done". What lies in the bin now is subtracted (`Reclaimed.From`, Core).

### 5.7 Mentions (47 lines)

Hints only, nothing is changed: services (`HKLM\SYSTEM\CurrentControlSet\Services\*\ImagePath`, expanded, without `\??\`) whose program is in the removed folder: "the service {0}"; scheduled tasks via COM `Schedule.Service` (late bound; all folders, flag 1 = hidden ones too) whose **XML contains** `<folder>\` (IC): "the scheduled task {0}". In Rust `ITaskService` instead of `IDispatch`.
*Quirk:* XML text is escaped, so a folder with `&` is not found. Any failure → warning, hint missing.

### 5.8 WindowsInstaller (30 lines, leaf)

`Global\_MSIExecute`: does not exist → free; cannot be taken at once → busy; access denied → busy; abandoned → free. Asked every 500 ms, at most 2 min, then the installer may say so itself. **Rust:** a mutex belongs to a thread; take and release it on the same one.

### 5.9 Tests

`Windows/ForceUninstallerTests.cs`, on temporary folders and a private registry key: `Ticked_things_go_to_the_bin_and_the_rest_stays`, `What_changed_since_the_list_was_made_is_left_alone`, `Things_that_were_never_offered_are_refused`, `A_junction_is_never_followed`, `A_file_in_use_keeps_the_folder_and_its_record`,
`Entries_stay_with_a_folder_that_could_not_be_removed`, `What_cannot_be_told_counts_as_there`, `Everything_is_checked_again_when_Windows_is_about_to_remove_it`, `A_link_inside_the_folder_goes_without_what_it_leads_to`, `Programs_in_the_folder_are_found_and_closed`, `Entries_of_the_whole_pc_are_removed_in_one_import`,
`Refused_rights_leave_the_entries_where_they_are`, `Without_a_backup_nothing_is_removed`, `Sizes_are_added_up_and_can_be_cut_short`, `What_it_took_up_is_measured_before_and_after`, `What_is_not_measured_in_time_stays_unknown`, `Files_that_are_only_in_the_cloud_take_no_room`.
The whole way through the interface, with sample programs: `tools/try-features.ps1:168-316` (throwaway machines only).

---

## 6 Store

### 6.1 WingetStore — downloads through the Windows Package Manager (313 lines)

NaRa has no downloads of its own. WinGet runs in a process of its own (COM server started by Windows) and does the download, the SHA-256 check and the installation. The interface `IAppStore` and its rules (ranking, queue, error texts) are Core. Uses the package `Microsoft.WindowsPackageManager.ComInterop` types
(`Microsoft.Management.Deployment`); its `.winmd` must lie beside the program, or the types cannot be marshalled between the processes.

**Creating objects** (`:300`): `CoCreateInstance(clsid, CLSCTX_LOCAL_SERVER 4, IInspectable)`; when elevated also `CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION 0x4000000`, or the user's WinGet is refused. Normal WinRT activation does not work for an unpackaged program.

| Class | CLSID |
|---|---|
| `PackageManager` | `C53A4F16-787E-42A4-B304-29EFFB4BF597` |
| `CreateCompositePackageCatalogOptions` | `526534B8-7E46-47C8-8416-B1685C327D37` |
| `FindPackagesOptions` | `572DED96-9C60-4526-8F92-EE7D91D38C1A` |
| `PackageMatchFilter` | `D02C9DAF-99DC-429C-B503-4E504E4AB000` |
| `InstallOptions` | `1095F097-EB96-453B-B4E6-1613637F3B14` |

**Connecting** (`OpenAsync :36`): one at a time; a connection younger than **50 s** is reused, because what is installed is read only while connecting. `InstallOptions.AcceptPackageAgreements` is set once as a probe: it came with WinGet 1.5, older ones answer `E_NOINTERFACE`. Composite catalog of `OpenWindowsCatalog` (only `winget`, not `msstore`) with
`RemotePackagesFromAllCatalogs`, so every app also says whether it is here.

| Result | State |
|---|---|
| connected | Ready |
| `0x80040154` class not registered | Missing |
| `0x80004002` no such interface | Outdated |
| `0x8A15003A` by policy; or the source wants its own terms accepted | Blocked |
| anything else | Offline |

**Limits:** connecting 5 min (the first time WinGet downloads its list), questions 2 min, installing without limit. WinGet's process can end in the middle, and then the operation **never completes**: so its `Status` is read every **3 s**, which fails once the process is gone (`:208`).
**Lost connection** (`0x800706BA`, `0x800706BE`, `0x80010108`): forget everything; a question is asked again **once**, an installation is not.
**Lists** across the process border have no working enumerator: read by `Count` and index.

| Call | Rules |
|---|---|
| `FindAsync(ids)` | one selector per id, `EqualsCaseInsensitive`; answers in the order of the ids, unknown ones left out |
| `SearchAsync(text)` | trimmed; first field `Name`, then `CatalogDefault`, each `ContainsCaseInsensitive`, limit 100 (WinGet sorts by id and cuts off, so names first); `StoreRanking.Order(…, 40)` |
| `InstalledAsync` | catalog `LocalCatalogs`. Ids without `\` are from the public list. Ids `ARP\…` (not `MSIX\…`): their names are looked up in the public list (`EqualsCaseInsensitive`), and what is installed there is added. Distinct by id (IC), sorted by name, *current culture*, ignoring case |
| `GetDetailsAsync(id)` | `DefaultInstallVersion`, metadata, `GetApplicableInstaller`; none → `null`. Publisher, else the id up to the first `.`. Needs administrator = elevation required, or elevates itself, or scope *System*. Takes about a second, so only on demand |
| `InstallAsync` | below |
| `TrySetUpAsync` | `RegisterPackageByFamilyNameAsync("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe")`: all a new PC needs; failure → false |

**InstallAsync** (`:143`), never throws: connected? → package? else "gone" → **the terms of the publisher must equal exactly those shown** (title, text, address, order), else "terms changed" → options *Silent*, scope *Any*, `AcceptPackageAgreements` = there were terms → install. Progress: queued → waiting; downloading → share rounded to 2 digits, `null` without a total;
installing; everything after → finishing. Cancel → `Cancel()` on the operation. Afterwards the connection is dropped, so that the next question sees the new app. Success = status *Ok* or "needs a restart" (`RebootRequired` or `StoreErrors.IsRestart`). Errors → `StoreErrors.Explain(status, HR, installer exit code)`.
An app that is installed takes the text of `StoreApp.Installed`; the version to be installed is not shown in lists, since WinGet downloads a file per app for it.

Tests: none for this class (it needs WinGet); the queue in front of it: `Core/StoreQueueTests.cs`. By hand: `nexus-probe store <text>`, `nexus-probe installed`; for real: `tools/try-features.ps1:318` onwards.

**Rust:** the `windows` crate does not contain these types; generate bindings from the `.winmd` with `windows-bindgen`, and test marshalling early. The command line `winget.exe` is no equal replacement: it has no structured output and other ways to show terms.

---

## 7 Probe

`src/Nexus.Probe` (`nexus-probe`): the same discovery without a window, for people and for comparing two versions. `Program.cs` 180, `UninstallCommands.cs` 85, `ProbeCategorizer.cs` 15 lines. Console output is UTF-8. **Its data folder is `NEXUS_DATA`, else `%TEMP%\nexus-probe`**, so it never touches the real library (but `uninstall-plan` and `uninstall` use the real `NexusPaths`).

| Command | Does | Exit |
|---|---|---|
| `scan [--force] [--all] [--json] [--extra=<folder>]…` | the catalog; without `--all` no helpers (uninstallers, manuals, links) | 0; as a table 2 if a source failed. `--json` is always 0 |
| `dupes` | pairs with the same name key or the same target | 0 |
| `why <text>` | raw findings, identity keys and merged entries that contain the text | 0 |
| `installed` | installed and also in WinGet; runtimes are marked "left out" | 0 |
| `watch` | change notifications until Enter | 0 |
| `store <text> [--install]` | search or install; **missing in the help text** | 0 / 1 |
| `uninstall-plan <text> \| --all` | what force uninstall would offer; changes nothing | 0 |
| `uninstall <exact name> --yes` | really does it; refused without the variable `CI` | 0 / 1 / 2, refused 3 |
| anything else | help | 1 |

- Command in lower case (invariant); `--` flags IC, but `--extra=` must be written exactly so.
- The table shows sources as `AF SM DT RG AP PF GM MN`; names cut to 46, publishers to 26, arguments to 50 UTF-16 units with `…`; column widths count UTF-16 units.
- `ProbeCategorizer`: Game → Games, SystemTool → System, else Other. **So the category in the JSON is not the one of the app**; the real categorizer has to be compared by its own tests.
- `uninstall`: exactly one offered app with that name (IC) → plan → Store app, or quiet uninstaller, up to 180 × 1 s until the record is gone, 3 s more → ticked leftovers → close → remove unattended.

**scan --json is the unit of comparison** in the parity contract: `Catalog` in the source-generated format of `NexusJson` (Core document). Compare after sorting the keys of objects; the order of the *entries* is visible to users and must be equal. Times (`firstSeen`, `lastScan`) differ. Run both within minutes, with `--force`, and separate data folders.
Tests: none; `Discovery/*Tests.cs` prove the parts.

---

## 8 Installer, updating, release

### 8.1 Installer (`installer/nara.iss`, 427 lines, Inno Setup 6)

Per user, no administrator rights, `%LOCALAPPDATA%\Programs\NaRa`, `x64compatible` (also ARM under emulation), Windows ≥ 10.0.19041, LZMA2 max, English and Arabic with their own terms. Not code-signed. All identities: 0.1.

**Order of a run**

1. `PrepareToInstall` (`:287`): `StopProgram` for `NaRa.exe` and `NEXUS.exe`: runs (= cannot be opened for writing exclusively) → `<exe> --quit`, then up to **40 × 250 ms**; still running → "NaRa is still running. Quit it from its icon next to the clock, then try again."
2. **The old version steps aside** (`:233`): each file in `nexus-files.txt` is *moved* to `nexus-previous\`, the list itself **last**. Names with `..` or empty are skipped. Files not on the list are not ours and stay: people install into folders they already use. Each move is retried 20 × 250 ms (virus scanners).
   A list already in `nexus-previous` means the last setup never ended (power cut): that version is brought back first. A move fails → everything back, "Another program is using the files of NaRa. Restart your PC, then try again."
3. `[Files]`, `[Icons]` (Start menu; desktop if ticked), `[Registry]` (Run entry if ticked, `.narapack`).
4. `ssPostInstall`: `CarryOver` (from the old name: shortcuts, Run entry *with its block from Task Manager*, taskbar pin; only shortcuts whose target is this folder's `NEXUS.exe` or cannot be read), then the list in `nexus-previous` is deleted first, then the folder.
5. Did not get there → `DeinitializeSetup` (`:365`) brings the old version back; as an update it starts it with `--updated`, and it finds out by itself that it is still the old one (8.2).

- `/UPDATE=1` = started by NaRa: no desktop icon unless there is one (`:183`), since the user or "Tidy desktop" may have removed it; starts `NaRa.exe --updated` at the end (`:92`). The start-up task is offered only on the first installation (`:141`).
- **Uninstall** (`:302`, `:407`): quit first, else stop; Run entry; `.narapack` only if it still leads to this copy (`:393`); `updates` folder of the data. Settings only on a question whose default is *No*, never when silent, and only in a folder with **≥ 2** of `library.json`, `catalog.json`, `scan-cache.json`, `logs\nexus.log` (`:380`), because another program may be called Nexus.

**Rust:** the Tauri bundler's NSIS/WiX templates have neither the step-aside with rollback nor the carry-over nor the marks. Either keep Inno Setup with this script (new `AppId`, mutex, folder, list names, no `CarryOver`), or port these rules to an NSIS hook. The WebView2 runtime is a new prerequisite: present in Windows 11, not sure on Windows 10.

### 8.2 Updating (`src/Nexus.Core/Updates`, `Services/UpdateController.cs`, `Views/UpdateDialog.cs`, `Integration/SetupRunner.cs`)

**ReleaseFeed** (80 lines, leaf) — which answers count:

- Asks `https://api.github.com/repos/NaMohaaa/NEXUS/releases/latest`. Patterns (.NET `\z` = Rust `\z`): tag `^v?([0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5})\z`; digest `^sha256:([0-9a-fA-F]{64})\z`; setup file `^(?:NaRa|NEXUS)-Setup-(.+)\.exe\z` (IC).
- Not an object or no `tag_name` text → error. Draft, prerelease, odd tag, not newer → no update.
- Asset name must be exactly `NaRa-Setup-x.y.z.exe`; its address must equal the one **worked out beforehand** (IC); `digest` required; size 1 … 500 MiB. The first asset with that name decides. Something missing → warning, no update.
- Redirects only to `https`, default port, no user info, host `github.com`, `githubusercontent.com` or below.

**UpdateService** (314 lines):

- User agent `NaRa/x.y.z`, `Accept: application/vnd.github+json`, no cookies, no automatic redirects, silence of **30 s** ends it, answer ≤ **2 MiB**, ≤ **5** redirects, each checked. Nothing else about the PC is sent. Runs off the UI thread, since looking for a proxy can take seconds; the system proxy is used **[platform]**. The HTTP client is made on first use.
- 404 on asking = no update. The answer is kept in `updates\release.json` **only as a hint** after a restart. Before a download it must be confirmed by GitHub *in this session* (`:117`), because any program can write to that folder, a setup with a matching SHA-256 included; everything but the notes must be equal, else "This update was changed or replaced on GitHub in the meantime. …".
- Download (`:114`), one at a time: a complete, matching file is reused; else all own setups and parts are deleted; `Content-Length` must match if given; `<name>.part` gets its full length at once (a full disk shows at the start); buffer 128 KiB, 30 s of silence per read; more bytes than announced → stop; flush to disk; SHA-256 → move over. The part never survives.
- `OpenSetupAsync` (`:140`): opened with share **read only** and hashed again; the open handle is passed on, so the checked file is the one that runs.
- `RemoveOldFiles`: only `NaRa-Setup-*`/`NEXUS-Setup-*` with `.exe`/`.part` that are not newer. `HasNewerSetup` after `--updated` = the update failed.

| Failure | Sentence |
|---|---|
| 403, 429 | GitHub isn't answering this network right now. Try again in an hour. |
| 404, 410 (download) | This version is no longer on GitHub. Check for updates again in Settings. |
| ≥ 500 | GitHub has a problem right now. Try again later. |
| other status, bad redirect, no JSON, TLS error, endless answer | The answer didn't come from GitHub. If this network has a sign-in page, sign in there first, then try again. |
| no connection; silence while asking | NaRa can't reach GitHub. Check your internet connection, then try again. |
| broken or silent download | The download stopped before it was complete. … |
| wrong size or hash | The file on GitHub is not the one that was announced, so NaRa didn't use it. … |
| `0x80070070`, `0x80070027` | There isn't enough space for the update. Free about {(size × 6 >> 20) + 1} MB, then try again. |
| other file error | The update couldn't be saved. Restart your PC, then try again. |

**UpdateMonitor** (114): first look after 3 min, then every 30 min whether a check is due; due = switched on, last check ≥ **24 h** away *in either direction* (a wrong clock must not stop it), and the pause after a failure over: 1 h, 2 h, 4 h, 4 h …. Automatic failures are silent. Switched off while GitHub answers → the answer is thrown away. Each version is announced once (`AnnouncedUpdate`).
**UpdateController** (91): the tray tells only if the window is not showing. No update while apps are being installed or a setup runs. Only a copy with `unins000.exe` beside it can update itself (`CanInstall`); others get the download page.
**ReleaseNotes** (91): Markdown → plain text, leaves out the sections *Install*, *Is it the real file?* and SHA-256; limits 40 000 and 4 000 characters. Its patterns use look-around and back-references, which the `regex` crate refuses: write a small scanner or use `fancy-regex` with the size limit (`Strange_texts_do_not_keep_it_busy`).

**SetupRunner** (`Integration/SetupRunner.cs`): `CreateProcess` directly (no shell), arguments `/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1 /DIR=<folder without the last \>` (before a closing quote it would mean something else); environment with the overrides of 3.4 **except `NEXUS_*`**: `NEXUS_DATA` tells the setup's `--quit` which copy to ask. Then waits for the exit code, which normally never comes, since NaRa has quit.
Still here: code 0 → 10 s more, then "The update didn't finish. This is still version {0}, with everything as it was." Windows refuses → "Windows didn't let the update start. A virus scanner or a rule on this PC may block it."

**Rust:** the Tauri updater plugin has another trust model (its own signature, own manifest). Not the same behaviour as above; choose knowingly. If ported: `std::fs::OpenOptions::share_mode(FILE_SHARE_READ)` for the locked file.

Tests `Updates/` (with `FakeGitHub.cs`): `ReleaseFeedTests` (`Only_a_higher_version_counts`, `Releases_that_cannot_be_trusted_or_used_are_ignored`, `Downloads_come_from_this_repository_only`, `Redirects_stay_with_github` …), `UpdateServiceTests` (`Asks_once_and_says_only_its_name_and_version`,
`A_release_and_setup_that_were_planted_are_not_used`, `Another_file_than_the_announced_one_is_never_kept`, `Never_reads_more_than_announced`, `Redirects_elsewhere_are_not_followed`, `The_checked_file_cannot_be_exchanged_while_it_is_open`, `Old_files_go_and_everything_else_stays` …),
`UpdateMonitorTests` (`Asks_once_a_day`, `Failures_are_silent_and_retried_with_growing_pauses`, `A_wrong_clock_does_not_stop_the_checks`, `Each_version_is_announced_once` …), `ReleaseNotesTests`. The whole way, with a stand-in for GitHub on the machine and one deliberate failure: `tools/try-features.ps1:89-166`.

### 8.3 Building and publishing

- **`build.ps1`** (54): finds a .NET 10 SDK; tests unless `-SkipTests`; `dotnet publish` to `dist\app` (output outside the source tree, `NEXUS_DIST`); adds `THIRD-PARTY-NOTICES.txt`; writes `nexus-files.txt` (relative paths, **ASCII**, itself not listed); `-Installer` → ISCC with `AppVersion`, `SourceDir`, `OutputDir`. Version from `Directory.Build.props`, or `-Version`.
- **`.github/workflows/build.yml`** (147): on push to `main`, pull requests, by hand; a newer run cancels the older.

| Job | What |
|---|---|
| `test` | unit tests on windows-2025 |
| `build`, `build-next` | the installer, and the same as version **99.0.0** to have something to update to |
| `features` | `try-features.ps1` on windows-2022 (updating **from v1.1.0**), windows-2025 and windows-11-arm (from the latest release): update, failed update, downloads, a pack, force uninstall, diary |
| `try` | `try-on-clean-pc.ps1` on windows-2022 `en-US`, windows-2025 `tr-TR` and `ar-SA`, windows-11-arm `de-DE`: install, find, Alt+Space, start, upgrade, contrast themes, 150 % scaling, Arabic, uninstall. The regions are chosen for the culture traps: Turkish i, Arabic digits and calendar, decimal comma |
| `release` | only on `main` and after all others: `publish.sh` |

- **`publish.sh`** (29): version must match `(0|[1-9][0-9]{0,4})(\.…){2}`; already published → ends well; this commit is no longer the newest of `main` → ends well; tag exists without a release (withdrawn) → error; lower than the newest → error. Uploads the setup **twice**, also as `NEXUS-Setup-x.y.z.exe`, for copies from before the renaming. `gh` keeps the release a draft until the files are there.
- **`release-notes.sh`** (22): the section `## <version>` of `CHANGELOG.md` (missing → error), how to install, SHA-256 of the setup.
- **`trial.ps1`** (83), **`try-features.ps1`** (446), **`try-on-clean-pc.ps1`** (110) refuse to run without the variable `CI`: they press keys, change `hosts` and delete settings. They work through UI Automation by the *names* of buttons and texts, the log lines `Started in …` and `Scan … total n`, and the window titles `NaRa` and `NaRa quick search`. A Rust version that keeps these can be tried by the same scripts.
- `make-fire.cs` (272) and `make-app-icons.cs` (36) make pictures that are in the repository; run by hand, nothing to port. The latter uses `IconComposer`.

**Raising the version on `main` publishes to everybody.** The Rust repository must not get this job before it has its own names (0.1).

---

## 9 Dependencies and porting order

```
Core (rules, model, JSON, paths, log, language)
 ├─ ShellInterop, KnownFolders, StaThread, FolderListing, UrlFile, LaunchErrors … (leaves)
 │   ├─ ShellLinkReader ─ ShortcutCandidates ─ StartMenu / Desktop / Manual source
 │   ├─ ExeInspector ─ ExeFolderScanner ─ ProgramFolders source
 │   ├─ RegistrySource, AppPaths, Games, AppsFolder source
 │   │        └─ WindowsDiscovery ─ Probe (scan --json)        ChangeWatcher (KnownFolders, GameLibrarySource, RegistryStamp)
 │   ├─ LaunchInterop ─ ShellExecutor + ChildProcessSite, ShellLinkFile, PackagedApps ─ AppLauncher, ShortcutWriter
 │   │        ├─ Icons (CleanPath, ShellLinkFile, ExeInspector) ─ IconService
 │   │        ├─ DesktopTidy (+ FileMover)
 │   │        └─ SetupRunner (ChildEnvironment) ─ updating
 │   └─ WindowInterop ─ MessageWindow ─ TrayIcon, GlobalHotkey;  MonitorLayout ─ WindowPlacementHelper;  DesktopIcons ─ BottomMostWindow;  PcLoad, NativeMenu ─ DesktopFlame
 ├─ Uninstalling: PcReader (Discovery) + PcView + FileMover + ShellExecutor ─ Recycler, RegistryRemover ─ ForceUninstaller ─ SpaceMeter
 └─ Store: WingetStore (Core only)
```

There is one circle between folders: Icons and Uninstalling use Launching (`CleanPath`, `ShellLinkFile`), and Launching uses Discovery (`ShellInterop`). In Rust put the shell helpers, known folders and both link readers into one lowest module.

**Leaves** (portable at once, testable without the rest): `KnownFolders`, `ShellInterop`, `FolderListing`, `RegistryStamp`, `UrlFile`, `ExeInspector`, `PixelImage`/`Plate`/`PngWriter`/`IconComposer`, `IconFire`, `IconWorkers`, `StaThread`, `LaunchErrors`, `MonitorLayout`, `DiskNames`, `SystemAppearance`, `WindowsInstaller`, `FolderSize`, `ReleaseFeed`.

**Proposed order**

1. Core model, path rules and JSON (other documents), then the leaves above.
2. Link and address readers, `CleanPath`, `StaThread`.
3. The sources of Discovery, one after the other, **each compared with the raw findings of the C# probe**; then `scan --json`. *First gate: the same catalog on several PCs.*
4. `Launching` (user-visible value, small, well tested), then `IconService` and what is below it.
5. `ChangeWatcher`; `SingleInstance`, `MessageWindow`, `TrayIcon`, `GlobalHotkey`, placement, `StartupManager`. Look first at what Tauri brings (tray, hotkey, single instance, window state): a plugin may be used where it passes the rules in section 4, e.g. *new hotkey before old one is released*, *arguments kept until somebody listens*, *cloaked moving*.
6. `DesktopTidy` + `FileMover`; start-up programs; diary inputs.
7. `Uninstalling`: guards with tests → readers → `uninstall-plan --all` of both versions compared on real PCs → only then the parts that remove.
8. `Store`. Try the bindings early (one day), because a failure there changes the plan.
9. `PcLoad`, `DesktopFlame`, `BottomMostWindow`, `IconFire`.
10. Installer, updating, workflow, with new names.

**Hardest:** (a) the COM site that cleans the environment of started programs (3.4); (b) `IFileOperation` with sinks, elevation and "the bin or nothing" (5.2); (c) WinGet across processes (6); (d) `BottomMostWindow` against "Show desktop", here on a window that belongs to Tauri/WebView2 (4.2);
(e) icons that look the same (section 2) and the choice of language in version resources (1.7); (f) `ChangeWatcher` (1.16): `FileSystemWatcher` must be rebuilt on `ReadDirectoryChangesW`; (g) sorting by the culture of the user, where Rust has nothing built in.

---

## 10 Open questions

1. **Names of the Rust version** (0.1): program file, `AppId`, install and data folder, mutex/pipe, Run value, repository, asset names. Also: `OwnName.IsOwnProgram` hides NaRa from its own list by *file name + company*. Under another file name the C# version will list the Rust one as an app and offer to uninstall it; is that wanted? The Rust one should treat both as its own.
2. **`.narapack`**: may the Rust version register itself, or only appear under "Open with"?
3. **Global hotkey**: both use Alt+Space by default, the second gets error 1409. Another default, or a message?
4. **"Tidy desktop"** of both would share `Documents\NaRa`. A separate folder means that each puts back only what it took away. Same for `Removed apps`.
5. **Icons**: must they be equal to the pixel (then WIC and GDI and the same resampler), or is equal *choice of picture* enough? A cache of its own is needed either way.
6. **Sorting**: .NET uses ICU, as shipped with Windows; `CompareStringEx` uses NLS and can differ in punctuation and Arabic. Same order is "never acceptable" to lose. Use `icu.dll` of Windows, or accept?
7. **Quirks to keep or repair?** PDH key contains the engine number (4.8); `IconIndex` 0 (1.10, 3.7); two `.lnk` and three `.url` readers with different rules (1.9, 3.6, 1.10, 4.4); file name cut in the middle of a character (5.3); escaped XML in task search (5.7); `store` missing in the help and `--json` always ending with 0 (7).
8. **Private variables**: which ones of the new runtime must be kept from started programs (3.4)?
9. **WebView2** on Windows 10 PCs without it: download, bundle, or refuse?
10. **Updating**: this scheme (GitHub digest) or Tauri's signed manifest? The latter needs a private key that the owner has to keep.
11. **Not proven by any test**: tray and menu, WinGet, elevation, `WANTNUKEWARNING`, job breakaway, second monitor with other scaling at run time. These need the trial scripts or a checklist.
