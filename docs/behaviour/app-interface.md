# Behaviour of the interface (src/Nexus.App)

What the C# NaRa does, as a specification for the Rust version. Source: commit `60b12d9` (1.3.0). Written from reading the source; nothing was run.

**References.** `path:line` without a prefix is relative to `src/Nexus.App`. `W/` = `src/Nexus.Windows/Integration`, `C/` = `src/Nexus.Core`, `T/` = `tests/Nexus.Tests`.
**Texts.** English texts are quoted exactly; they are also the keys into `C/Localization/Arabic.json`. `T("…")` = one text, `N(n, one, many)` = counted text. `{0}` = value.
**Units.** Sizes are device-independent pixels (DIP, 96 per inch) unless "px" is written. Glyphs are code points of *Segoe Fluent Icons / Segoe MDL2 Assets*.
**Scope.** Rules that live in Core or Windows are repeated only where the interface depends on them; other documents own them.

## 1. Module map

| Module | Files | Purpose | Uses |
|---|---|---|---|
| Entry | `Program.cs`, `App.xaml(.cs)`, `app.manifest` | One instance, data folder, log, UI thread, start failure | SingleInstance, NexusPaths, Log |
| StartupOptions | `Services/StartupOptions.cs` | Command line → options | PackFile.IsPack |
| AppHost | `Services/AppHost.cs` | Owns every service; all actions that more than one view needs | everything below |
| Small services | `StartupSetting`, `StoreLogos`, `UiContext`, `DiaryKeeper`, `DesktopFire`, `UpdateController` | see section 4 | AppHost |
| Theming | `Theming/*` | Colours, styles, material, mirroring | SystemAppearance |
| Controls | `Controls/*` | Tile, row, card, icon, flame, burning icon, sidebar button, settings line | Theming, AppItem, C/Fire |
| View models | `ViewModels/*` | State of pages, without any window | Core services, L |
| Views | `Views/*` | Windows, pages, menus, dialogs | all above |

Dependency direction: Core rules → view models → AppHost → controls → pages → windows. AppHost and the view models know each other (the view models take the host); break this in Rust with a command/event interface.

**Leaves** (depend on nothing in the interface): StartupOptions, StoreLogos, UiContext, Theme maths, Tokens, Styles, Direction, NameColor, Observable/SyncTo, NavItem, T, IPage, Pickers, Dialogs/NameDialog, ColorDialog, LookPicker.

## 2. Process

### 2.1 Program properties
- GUI program, x64, `asInvoker`, PerMonitorV2, long paths, Common Controls 6, segment heap (`app.manifest:7-26`). Description "All your Windows apps in one place" (`Nexus.App.csproj:10`). Unpackaged; no runtime needed.
- `Assets/nara.ico`, `Assets/nara.fire`, `Assets/apps/<WingetId>.png` (54 files, 40 DIP) lie beside the program.

### 2.2 Command line (`Services/StartupOptions.cs`)
Input: arguments. Output: record of flags and one pack path.
1. Every argument with extension `.narapack` (ignoring case) becomes a full path, relative to the *caller's* folder (`:21`).
2. For each argument: strip all leading `-` and `/`, lower-case invariantly, compare (`:28-39`): `autostart`, `minimized`, `search`, `settings`, `rescan`, `quit`, `updated`. Otherwise, if it is a pack file: Pack (the last wins). Otherwise ignored, silently.

| Argument | First start | NaRa already runs |
|---|---|---|
| none | show main window | show main window |
| `--autostart` (written by "Start with Windows") | hidden if "Start minimized" and launcher mode | nothing |
| `--minimized` | hidden | nothing |
| `--search` | quick search on top of the main window start | quick search only |
| `--settings` | main window on Settings | same |
| `--rescan` | shows as usual, scan runs anyway | forced scan, window stays as it is |
| `--quit` | exit 0, starts nothing | quits |
| `--updated` (from the setup) | reports result of update | shows window, reports |
| `x.narapack` | opens the pack question; never hidden | same |

Public list in the README: search, settings, rescan, minimized, quit, `.narapack`. The other two are internal.
Quirks: a Unix-style path argument such as `/quit` is a flag; `---Search` works.

### 2.3 Single instance (`Program.cs:14-26`, `W/SingleInstance.cs`)
1. Name = `NEXUS` (kept from old versions because they share data). If env `NEXUS_DATA` is non-empty: `NEXUS-` + first 12 upper-case hex digits of SHA-256(UTF-8(lower-invariant(value))).
2. Try to acquire mutex `Local\{name}.{SID}.{session}`. Taken → send the arguments through the named pipe of the same id and wait up to 4000 ms. Answered → exit 0. Not answered → try once more to acquire (the other was closing); fails → exit 0.
3. Pipe protocol: little-endian int32 magic `0x5355584E`, int32 count (≤ 64), each: int32 byte length + UTF-8 (sender ≤ 8192 UTF-16 units, reader ≤ 32768 bytes); answer byte `0x2A`. Server drops a client after 3000 ms. ACL: this user only. The client calls AllowSetForegroundWindow for the server first.
4. Arguments that arrive before the interface is ready are queued.

**The Rust version needs its own name** (parity contract: both run side by side).

### 2.4 Start order
`Program.cs:26-41`: quit flag → current directory = user profile (so launched programs do not inherit NaRa's folder) → create data folders → log → log-only handlers for unhandled and unobserved errors → UI loop. `App.xaml.cs:33-43`: AppHost constructor, `Start`. Failure → log, message box (`MB_ICONERROR` 0x10; Arabic adds right-to-left and right-aligned, 0x180010) "NaRa couldn't start.\n\n{message}\n\nDetails are in {log folder}", caption `NaRa`, exit code 1. After a successful start, unhandled UI errors are logged and swallowed; before it, they end the process (`:27`).

`AppHost` constructor (`Services/AppHost.cs:65-84`), in this order: settings → language (`L.Use`; fixed for the whole run) → library → IsFirstRun = !FirstRunDone (constant for the run) → catalogue → packs → backups → icons → diary → store queue → library view model → update controller.

`Start` (`:125-156`): apply accent and label colours; load cached catalogue; remember known entries; refresh lists; subscribe to events; then

    hidden = no pack && (minimized || (autostart && StartMinimized && DesktopMode == Supplement))

Not hidden → ShowMain. Then at low priority: StartIntegration, `Rescan(force:false)`, and by option quick search / settings / report update / open pack.

`StartIntegration` (`:158-192`): hidden message window; tray icon with tooltip `NaRa`; menu dark mode; desktop fire; hotkey; follow-up timer; watcher (if on); rescan timer (if > 0 min); backup timer (first after 30 s, then every 6 h); update timer; if no main window exists: TrimSoon.

### 2.5 Second start (`AppHost.Handle`, `:195-204`), first match wins
Quit → quit. Rescan → forced scan and *continue*. Search → quick search. Settings → settings. Updated → main window + report. Pack → open pack. Else show the main window unless Autostart, Minimized or Rescan was given.

### 2.6 Quitting (`:207-263`)
- `AskToQuit`: a question is already open → just show the main window. Nothing being installed → quit at once. Busy → show main window, close any open dialog (up to 40 × 50 ms); if that fails: error notice "NaRa is in the middle of something. Quit it once that is done."; else dialog "Quit NaRa now?" / "NaRa is still installing apps. If it quits now, the one it is working on may stay incomplete, and the ones after it are not installed." / "Quit NaRa" / "Keep installing" (default: keep).
- `Quit`, once only: save window placement; dispose watcher, timers, updates, hotkey, tray, desktop fire, message window, instance (each may fail: warning only); flush settings, library, packs, diary; log; if "restart" was asked start own exe with `--settings`; leave the loop.
- Windows signs out (`WM_ENDSESSION`): save placement and flush immediately, Windows kills the process right after. `WM_CLOSE` to the message window (installer, Task Manager) = Quit without a question.
- Work that finishes after the loop has ended is dropped silently (`Services/UiContext.cs:15`).

## 3. What is stored, and when

Data folder `%LOCALAPPDATA%\NaRa` (or `NEXUS` when an old installation is recognised), or `NEXUS_DATA`. Documents: `Documents\NaRa\Desktop shortcuts`, `…\Removed apps`.
All JSON documents are written by one rule: 400 ms after the last change, at the latest 2000 ms after the first one (`C/Library/DocumentStore.cs:15-17,66`), and on flush.

| What | When |
|---|---|
| Settings | On every change of a control; no "Save" button. An update that equals the current value writes nothing and raises no event |
| Window placement | When the window hides, when NaRa quits, when Windows signs out (`Views/MainWindow.xaml.cs:118`). Only if it was shown. Not on each move |
| Fire position | When a drag ends |
| Order of tiles | When a drag ends with result Move |
| Launch count/time | After a successful launch |
| FirstRunDone | After the first complete scan |
| AnnouncedUpdate, LastUpdateCheck | On tray announcement; when the server answered |
| Backups | 30 s after start, then each 6 h (one per day kept) |
| Diary | With each scan; NaRa's own work as soon as it starts |
| Registry Run value, `HideIcons` | Immediately with the switch; the registry is the truth, not the setting |
| **Not** stored | Search text, page, history, ticks in Get apps, chosen diary filters, scroll position. They live until NaRa quits; search text only until the window closes, ticks in Uninstall only until its page is left |

Settings and defaults (`C/Model/Settings.cs:21-76`):

| Setting | Default | Setting | Default |
|---|---|---|---|
| Language | System | HotkeyEnabled / Hotkey | on / `Alt+Space` |
| Theme | Dark | HotkeyAction | QuickSearch |
| Accent | `#5B8CFF` | StartWithWindows | off |
| SidebarColor, HeadingColor | null (theme) | StartMinimized | on |
| Backdrop | Mica | CloseToTray, MinimizeToTray | on, on |
| Animations | on | HideAfterLaunch | off |
| IconScale | Medium | DesktopMode | Supplement |
| Layout | Grid | WatchForChanges / RescanMinutes | on / 60 |
| Sort | Name | Sources / ExtraFolders | All / none |
| HiddenParts | none | ShowHelpers / ShowSystemTools | off / on |
| FlameFollowsPc / FlameOnDesktop | on / off | NotifyNewApps / UpdateCheck | on / on |
| GridClick | Double | FlameSpot, Placement | null |

`HiddenParts` ids (`C/Model/ShownParts.cs`): `row:<kind lower-case>`, `section:collections`, `section:categories`, `collection:<id>`, `category:<id>`, `home:favorites|recent|frequent|collections|apps`; compared ignoring case. Hidden parts are stored, not shown ones, so later additions appear.

Tests: `T/Core/SettingsServiceTests.cs:58 Hidden_parts_are_kept_and_a_broken_list_does_no_harm`, `:78 Changed_is_raised_once_on_the_calling_thread_and_not_for_equal_settings`, `:174 Accent_is_normalised`, `:186 Label_colors_are_a_color_or_left_to_the_theme`, `:194 A_bad_update_keeps_the_previous_value_rather_than_the_default`.

## 4. Services

### 4.1 AppHost: applying changed settings (`:421-445`)
Old and new record are compared field by field:

| Changed | Effect |
|---|---|
| Accent | new accent colours, AppearanceChanged |
| HeadingColor, SidebarColor | label brushes |
| Theme, Backdrop, DesktopMode | both windows re-themed, tray menu dark/light |
| Hotkey, HotkeyEnabled | register again |
| RescanMinutes | timer again (≤ 0: none) |
| WatchForChanges, ExtraFolders | watcher restarted |
| Sources, ExtraFolders | unforced scan |
| IconScale | all loaded tile icons reloaded at the new size |
| UpdateCheck → off | found update forgotten |
| anything except Placement, FlameSpot, LastUpdateCheck, AnnouncedUpdate | library lists refreshed (debounced 60 ms) |

Windows theme/accent/contrast change (`:447`): re-apply accent if it is `system`; re-theme if Theme = System or contrast is or was on.

### 4.2 Hotkey (`:458-492`)
Off → unregister. Text cannot be parsed → error "That shortcut can't be used.". Registration refused → "Another app already uses this shortcut." (or Windows' text). **Only before the first run is done** alternatives are tried in order: `Win+Alt+N`, `Ctrl+Shift+Space`; the first that works is saved. While the user records a shortcut the current one is suspended.
Pressed: action Dashboard → ToggleMain; else toggle quick search.
Syntax (`C/Model/HotkeyGesture.cs`): parts joined by `+`; valid = one key plus at least one of Win/Ctrl/Alt, or F1–F24 alone; written in the order Win, Ctrl, Alt, Shift. Tests: `T/HotkeyGestureTests.cs:13 Round_trips`, `:29 Rejects_unusable`; `T/Windows/WindowIntegrationTests.cs:63 A_refused_hotkey_leaves_the_previous_one_active`.

### 4.3 Scanning (`:505-576`)
- Sources = chosen sources plus Manual always.
- Forced: a notice at the end: "Everything is up to date." or "Scan finished: {0}." where {0} joins with `T(", ")` the non-zero of "{0} added", "{0} removed", "{0} updated". Failure: "The scan didn't finish. Your apps are unchanged." (error). Unforced: silent.
- Watcher reports a change: scan now, again after 15 s and again after 60 s (setups finish slowly).
- After a scan: reconcile the library with old and new list; if anything changed, invalidate icons of updated apps, and when something was removed or updated prune the icon cache (user-chosen icons stay); give the scan to the diary; if the diary wants confirmation and no follow-up is due, one more scan after 75 s.
- First complete scan: set FirstRunDone, announce nothing.
- Announce new apps (`:578`): not while NaRa installs apps nor within 120 000 ms after; count only entries that are added, no helper, not NaRa, without Manual source, not hidden/removed, never launched. Needs NotifyNewApps. 1: "{0} is ready to launch."; 2: "{0} and {1} are ready to launch."; more: "{1} and {0} more are ready to launch.". Window visible → info notice with "Show" → Newly added; else tray balloon "New app found" / "New apps found".

### 4.4 Launching (`:627-642`)
1. The same app was launched within 900 ms → ignored. The clock restarts with **every** attempt, so hammering never launches twice (`ViewModels/AppItem.cs:105`).
2. Ring on its icon. Elevated if asked (Ctrl) or "Always run as administrator".
3. Success → record launch; hide the window if "Hide NaRa after opening an app" and launcher mode. Cancelled at the UAC prompt → silent. Failure → error notice (own text, else "{0} didn't start.") with action "Rescan".

### 4.5 Other actions
- Open file location; desktop shortcut → "Shortcut to {0} is on your desktop.".
- Hide/show again: "{0} is hidden." / "{0} apps are hidden.", Undo.
- Remove from launcher (`:657`): manual entries are deleted, all others only flagged. "{0} was removed from NaRa. The app itself is untouched." / "{0} apps were removed from NaRa."; Undo restores flags and manual entries.
- Add manually: "{0} was added."; if that app already exists as removed or hidden it is shown again after the scan.
- Notices (`Post`, `:694`): window visible → in the window. Not visible → only errors, as tray balloon titled `NaRa`; everything else is dropped.
- Links: `ms-windows-store://pdp/?ProductId=` falls back to `https://apps.microsoft.com/detail/<id>`; no browser → "Your browser didn't open. The address is {0}".
- Downloads finished (`:596`): unforced scan if any succeeded; one message joined by spaces: "{0} is installed." / "{0} apps are installed." · "{0} could not be installed." / "{0} apps could not be installed." · "Restart Windows to finish."; an error if any failed; action "Show" → Get apps; tray title "Get apps".

### 4.6 Small services
- **StartupSetting**: writes Run value with `--autostart`; only on success mirrors it to settings. Failure: "Windows didn't allow the startup change.".
- **StoreLogos**: `Assets/apps/<id>.png`, 40 DIP, cached ignoring case, null when missing. No network: asking makers' servers would tell them who looks.
- **DiaryKeeper** (`:14-43`): passes the scan on; a source counts as answered if it had no error, and the Store list only if it found more than 0. Creation time accepted only after 1990. Any failure: log, false.
- **DesktopFire**: exists iff FlameOnDesktop and not desktop mode. See section 12.
- **UpdateController**: first look after 3 min, then each 30 min, a request at most once in 24 h; first look deletes old setup files. Tray balloon "NaRa {0} is ready" / "Click here to see what's new and update." only while the window is not visible, once per version. Can install itself only if `unins000.exe` lies beside the program. While setup runs: "The update is being installed. NaRa closes in a moment and opens again by itself."; while apps install: "NaRa is still installing apps. Update it when they are done.". After an update: "NaRa was updated to version {0}." or error "The update didn't finish. This is still version {0}, with everything as it was.". Tests: `T/Updates/UpdateMonitorTests.cs:58 Asks_once_a_day`, `:153 Each_version_is_announced_once`.

## 5. Memory when the window closes

1. Closing hides the window; it is not destroyed (`Views/MainWindow.xaml.cs:107`). Search is cleared.
2. When neither main window nor quick search is visible: one-shot timer 12 s (`Services/AppHost.cs:349-370`); showing a window cancels it. Then two full compacting collections and `EmptyWorkingSet` (`W/MemoryTrimmer.cs:10`), result logged.
3. While open: 4 s after showing or changing page, give back committed but unused memory if ≥ 8 MB (`:32`).
4. One minute after a page change, Settings (unless a shortcut is being recorded) and Get apps are destroyed if not visible; postponed while a dialog is open (`Views/MainWindow.xaml.cs:263`). Their *state* survives in view models.
5. Icons load when a tile appears, at the size needed. Flames stop and free their painter when not visible. New/favourite marks exist only on tiles that show them.
6. If NaRa starts hidden, neither window is created before it is needed.

Measured for C# (docs/ARCHITECTURE.md there): empty window 25 MB, home with 200 apps 62 MB, tray 3 MB.
**Rust:** no garbage collector, so steps 2–3 become "destroy the web view, then EmptyWorkingSet". Then the window *is* destroyed, so everything in the last row of section 3 must live in Rust, not in the page.

## 6. Theming

### 6.1 Colours (`Theming/Tokens.xaml:6-72`)

| Token (`Nx…Brush`) | Dark | Light | High contrast (system colour) |
|---|---|---|---|
| Base | #0F1115 | #F1F3F7 | Window |
| Panel | #0DFFFFFF | #A6FFFFFF | Window |
| PanelStroke | #12FFFFFF | #14101828 | WindowText |
| Field | #0FFFFFFF | #B3FFFFFF | Window |
| FieldStroke | #1AFFFFFF | #1F101828 | WindowText |
| Hover | #12FFFFFF | #0F101828 | ButtonFace |
| Pressed | #0AFFFFFF | #0A101828 | ButtonFace |
| Text, Heading, SidebarActive | #F3F5F9 | #171A21 | WindowText |
| TextMuted, Sidebar | #A9B0BE | #4E5666 | WindowText |
| TextFaint | #7F8797 | #697184 | WindowText |
| Popup | #F21B1E25 | #F7FFFFFF | Window |
| Danger | #FF7A70 | #C4322A | WindowText |
| Accent | #5B8CFF | #5B8CFF | Highlight |
| AccentText | #8FB1FF | #2C59C9 | Hotlight |
| AccentSoft | #2E5B8CFF | #295B8CFF | ButtonFace |
| OnAccent | #FFFFFF | #FFFFFF | HighlightText |
| SelectionMark | transparent | transparent | Highlight |

Colours are `#AARRGGBB`; CSS wants `#RRGGBBAA`. Solid quick search: dark #171A20, light #FAFBFD.

### 6.2 Accent and derived colours (`Theming/Theme.cs`)
- Presets in order (`:15-19`): Blue #5B8CFF, Cyan #22B8DB, Mint #2FBF93, Lime #8DB83A, Amber #E9A23B, Coral #F2705C, Rose #E86AA6, Violet #9A7BF5, Graphite #8D97A8. Order matters: new collections take `Presets[count % 9]`.
- `system` → Windows accent; unreadable → #0078D4. Hex must be exactly 7 characters `#RRGGBB`, else the fallback; written upper-case.
- `Mix(c, target, p)`: per channel, **truncated** to a byte (`:190`).
- Accent light 1/2/3 = mix with white .15/.28/.5; dark 1/2/3 = mix with black .12/.25/.4 (`:54-83`). AccentSoft alpha 0x33 (dark), 0x2B (light). Fill brushes default/hover/pressed: alpha 255 − 26·i. All skipped in high contrast.
- Text on accent: relative luminance > 0.42 → #10131A, else white (`:116`). Secondary: alpha 0xC8.
- Luminance (`:193`): c ≤ 0.03928 ? c/12.92 : ((c+0.055)/1.055)^2.4; weights .2126/.7152/.0722.
- `EnsureContrast` (`:178`): up to 12 steps, mix .12 towards white/black until 4.5 : 1. Background luminance: dark 0.018; light panel .93; light sidebar .70. Applied to user colours for headings, sidebar and app names, so a chosen dark blue is lighter on dark.
- Name colour brushes: one per hex, repainted on theme change; high contrast ignores them (`:104-110`).
- Theme System: registry `AppsUseLightTheme` = 0 → dark; missing → light.

### 6.3 Type and shapes (`Theming/Styles.xaml`)
Fonts: Segoe UI Variable Display / Text / Small, each with fallback Segoe UI.

| Style | Font, size | Style | Shape |
|---|---|---|---|
| Title | Display 26 semibold, spacing −15/1000 em, ellipsis | Ghost button | h 34, min w 34, pad 10, radius 8, no border |
| Section | Text 14 semibold | Card | 1 px PanelStroke on Field, radius 12 |
| Body | Text 14 | Divider | 1 px, starts at 52 |
| Caption | Small 12 muted | Key badge | radius 4, pad 6,1,6,2 |
| Tile name | Small 12 | Settings line | pad 16,12, min h 60, icon 17 in 20, gap 16 |
| Sidebar | Text 13.5 | Sidebar button | h 36, margin 8,1, radius 8 |

- Sidebar button (`:55-114`): selected = AccentSoft + marker 3×18 radius 1.5 (visible in high contrast only), fades .12 s; hover .083 s; drop target border 1.5 accent.
- Tile container radius 12, focus ring accent with margin 3; row container radius 10, margin 0,1. Hover, pressed, selected (AccentSoft), disabled .4, while dragged .85, neighbours move 10 (tiles) / 8 (rows). No check marks.
- Dialog radius 14, normal buttons 8, notice 12, search box 9.

### 6.4 Material (`:120-148`)
Mica = MicaBaseAlt; Acrylic = desktop acrylic; Solid = none, Base colour. Unsupported Mica → row explains it. Caption buttons: transparent; ink Text, inactive TextFaint; hover ink at alpha 0x18, pressed 0x10.

### 6.5 Animations
All custom ones only if setting **and** Windows' "Animation effects" are on (`AppHost.cs:119`).

| Animation | Values |
|---|---|
| Tile icon hover / press | scale 1.08 / .94, 130 ms |
| Launch ring | visible 900 ms, fades .25 s |
| Page change | from 10 below, opacity 0 → 1: .18 s / .14 s |
| Notice | 24 → 0 in .2 s, opacity .15 s |
| Flames | 50 ms frames, one clock for all |
| Burning icon | 33 ms frames: lights .8 s, eaten 1.7 s, settles .9 s |

### 6.6 Arabic
- Whole window mirrored (FlowDirection) and frame `WS_EX_LAYOUTRTL`, so caption buttons are at the left (`Theming/Direction.cs:10-17`). Dialogs inherit; menus from the tray use `TPM_LAYOUTRTL`.
- Stay left to right: shortcut texts and button, key hints, paths, burning icon and flame, hex colours.
- Pictures are not mirrored. Drag regions of the title bar are computed from the mirrored position (`MainWindow.xaml.cs:219`).
- Language: System → Arabic iff the Windows UI language is `ar`. Date culture ar-AE (Gregorian), else invariant. Values in sentences are wrapped U+2068…U+2069 and other names also U+200E; results starting with an isolate or digit get U+200F (`C/Localization/Arabic.cs:38-41`). Plurals: 1; 2; n%100 in 3–10; ≥ 11; else.
- Tests: `T/Core/TranslationTests.cs:43 Every_text_in_the_sources_is_translated`, `:52 Nothing_is_translated_that_no_longer_exists`, `:62 Translations_are_Arabic_and_use_the_same_values`, `:81 Arabic_plurals`, `:84 Names_keep_their_direction_inside_a_sentence`, `:94 English_stays_as_it_is_written`. The first scans C# and XAML sources for `L.T(`, `L.N(`, `{controls:T Text='…'}`; the port needs the same scan over its own sources.

## 7. Controls

- **AppTile**: icon 36/48/72 (Small/Medium/Large) by scale; margin 6,12,6,6; gap 8; name 12/15, for ≥ 72: 13/17; at most 2 lines, centred, ellipsis. Star E735 top right (named "Favorite"), badge "New" top left. No icon → letter plate: radius .24, letter .46 of the side. Tooltip created on hover only.
- **AppRow**: icon 32; name with the matched parts in accent text (ranges in **UTF-16 units**), subtitle, last use at the far side. **AppCard**: h 56, one click opens.
- **AppIcon**: any size; radius a quarter of the side; hidden from screen readers.
- **Letter plate**: first letter or digit of the name, upper-case, else `?`. Colour: FNV-1a 32 over the UTF-16 units of the name (offset 2166136261, prime 16777619), mod 360 = hue; HSL s .42 l .46, channels truncated (`ViewModels/AppItem.cs:72,173`).
- **Tooltip**: name, or name + newline + description if they differ (ignoring case). Hidden apps are drawn at opacity .55.
- **Flame** (`Controls/Flame.cs`): paints `nara.fire` at round-half-away(width × scale) px; follows PC load if the setting is on; without animation a still picture (moment 0, strength .5); keeps its last picture and frees memory while the host is not visible.
- **BurningIcon** (`Controls/BurningIcon.cs`): 96 DIP (≤ 128 px); an app's icon burns to ash while it is uninstalled. Finish waits for the end. Without animation: nothing, then the final ash. Failure to paint: warning, counts as finished.
- **SettingRow**: gives its header as accessible name to the control in it; hides an empty description.
- **UpdateHint**: accent button above Settings in the sidebar, "Update to {0}", only if an update was found. **UpdateCard**: see settings.
- **AppElements.FromSource** (`Controls/IAppElement.cs:18`): walks from the clicked element up to the app it shows; stops at a scroll viewer.

Fire rules and tests: `C/Fire/*`; `T/Core/FireTests.cs:40 The_same_picture_is_painted_once`, `:54 The_plate_is_opaque_except_for_its_round_corners`; `T/Core/FlameMoodTests.cs:13 It_flares_up_in_two_seconds_and_calms_down_in_eight`; `T/Windows/IconFireTests.cs`.
FlameMood: rises 2 s, calms 8 s; load .05 = idle, .80 = full; changes below .06 ignored; loop 3.2/2.4/1.7 s; a step counts at most .25 s.

## 8. Main window (`Views/MainWindow.xaml(.cs)`)

### 8.1 Window
- First opening: saved placement, else 1240×800 centred on the monitor with the mouse pointer. Minimum 620×460, never more than the monitor holds. Restoring across monitors: `W/MonitorLayout.cs` — at least .6 visible and the title bar reachable, else the named monitor, else the nearest; sizes scale with the DPI ratio. Tests: `T/Windows/MonitorLayoutTests.cs`.
- Reopened after its monitor went away → placed again. Coming to the front: `W/ForegroundHelper.cs`, three steps (plain, after an empty input event, attached input), else a log warning.
- **Close** (`:124`): quitting → closes. Desktop mode → ignored. CloseToTray → hides. Else AskToQuit. **Minimise** with MinimizeToTray in launcher mode → hides (search is *not* cleared then, unlike closing).
- **Desktop mode** (`:169`): not minimisable, maximised, kept directly above the desktop (`W/BottomMostWindow.cs`: every z-order change is redirected to the bottom; on foreground changes checked at once and after 200 ms, so it follows "Show desktop"; minimising refused). Back: normal, restored.
- Tests: `T/Windows/WindowIntegrationTests.cs:36 Session_end_is_announced_once_and_only_when_it_happens`, `:51 A_close_request_does_not_destroy_the_window`, `:104 The_desktop_window_stays_at_the_bottom_and_follows_a_raised_desktop`.

### 8.2 Layout
Title row 52 high: flame 26, word mark "NaRa" (13, spacing .12 em), search box (max 560, h 36, pad 38/7/60/6, magnifier, hint "Ctrl F" while empty), caption buttons. Empty title area drags the window; the search box does not.
Sidebar 236 wide; below 820 window width 56 wide (**compact**): word mark, status and section headings go, icons stay, scroll bar hidden; search margins 24/170 → 12/156 (`:188`).
Content on Panel with a 1 px line and a 12 radius at the upper inner corner. Bottom of the sidebar: update hint, Settings, status line (11.5) with ring 13.

Sidebar rows (`ViewModels/LibraryViewModel.cs:42-48`): Home E80F · All apps E71D (count) · Favorites E734 (count) · Recent E81C · Most used E9D9 · Newly added E710 (count) · Get apps E896 · Packs E7B8 · PC diary E787 · Uninstall E74D · Hidden ED1A (only while something is hidden, or it is open; count). Then **Collections** with + ("New collection") in stored order, tinted; **Categories** with + ("New category"): own ones always, built-in ones only if not empty. Counts appear above 0 only.
Built-in categories (`C/Model/Categories.cs:20-33`), in order: games E7FC, creative E790, development E943, media E8D6, communication E8BD, internet E774, productivity E8A5, hardware E950, utilities E90F, system "Windows" E770, other E71D.
Hiding a row hides only the row: the page stays reachable by other ways.

Right-click on a row: menu of the collection/category, then "Hide from the sidebar" ED1A (not for Home, All, Hidden; notice "{0} is no longer in the sidebar." + Undo), then "Choose what to show…" E71D.

### 8.3 Navigation (`LibraryViewModel.cs:103-134`)
Same page → nothing. The page left goes onto the history; going back skips deleted collections and categories and does not push. Search text is cleared on entering or leaving a page (Get apps, Packs, PC diary, Uninstall). If the open collection/category disappears → Home. Clicking a row always clears the search. New category → opens it. Pages are created at the first visit and hidden, not rebuilt, afterwards (section 5.4 for the two that go).

### 8.4 Search box (`:438-475`)
- On Settings, or a page without own search, typing moves to Home and searches there. On a page with a hint the text goes to the page; the placeholder is the page's hint, else "Search apps, makers or categories".
- Library search: at most 40 results, first one selected. Searched: name, publisher, category, and keywords: program file name without extension, original name if renamed, aliases, English name of a built-in category in Arabic, names of its collections. Weight = min(1, usage/8)·.8 + .2 if favourite. Ranking itself: Core search document. Windows tools are always found, hidden apps never.
- Results refresh in place while a scan runs; selection stays.
- Nothing found: "Nothing matches “{0}”", help text, and from 2 characters a button "Look for “{0}” in Get apps".

### 8.5 Keys

| Key | Where | Effect |
|---|---|---|
| Ctrl+F, K, L (no Alt) | window | focus search, select all |
| Ctrl+, | window | Settings (key code 0xBC; AltGr+, still types) |
| F5 | window | forced scan |
| Alt+Left, mouse button 4 | window | back |
| Esc | page, no text box focused | back, else Home |
| Esc | results focused | clear search, focus box |
| any printable character except space | nothing typed into | goes to the search box (not on Settings) |
| Down / Up, PgDn / PgUp | search box | move selection by 1 / 6, clamped |
| Enter, Ctrl+Enter | search box | open; as administrator |
| Esc | search box | clear; if empty focus the content |
| Down | search box on a page | focus the page; Up, Pg, Enter do nothing |
| Enter, Ctrl+Enter, F2, Esc | tile or row | open; as admin; edit; clear selection |
| Ctrl/Shift+click, Ctrl+A, arrows | grid, list | select |
| Menu key, Shift+F10 | anything with a menu | menu |

Window keys are ignored while a dialog is open, a shortcut is recorded, or focus is in a popup (`:488`). Enter re-runs the search if the box is newer than the results, so fast typing never opens the wrong app.

### 8.6 Drag and drop
- From grid, list, favourites: custom format `NaRa.AppIds`, ids joined with `|`; offers move, copy, link.
- Onto the sidebar (`:367-401`): Collection "Add to {0}", Favorites "Add to {0}", Category "Move to {0}", Hidden "Hide"; all others refuse. Notice "{0} is now in {1}." / "{0} apps are now in {1}." (Hidden has its own with Undo). Onto a collection tile on Home: "Add to {0}", without a notice.
- Reordering inside Home, All, Favorites, Collection. A drop with result Move commits. On Home/All the sort order becomes "My order" with "Now using your own order." + Undo (restores previous order and sorting).
- From Explorer onto the window: "Add to NaRa". A pack among the files → only the *first* pack is opened, the rest ignored. Otherwise each file is added, named after the file. Only folders → "Drop programs, shortcuts or files here. A folder with portable apps can be added in Settings, under Finding apps.".

### 8.7 Notice bar (`:533-576`)
Bottom centre, max 560, min h 44, 24 from the edge plus the height of a page's bar. Icons: success E73E, error E783 (Danger), info E946. Stays 9 s for errors, 7 s with an action, else 4 s; a new one replaces the old one. Action closes it. "Dismiss" button. Live region, polite. While hidden its buttons take no focus and no clicks. Dropped if the window is not visible.

## 9. Library pages (`Views/LibraryView.xaml(.cs)`)

### 9.1 Which apps, in which order (`LibraryViewModel.cs:328-397`)

| Page | Apps | Order |
|---|---|---|
| Home | visible, without Windows tools unless favourite | chosen sorting |
| All apps | visible | chosen sorting |
| Favorites | favourites | own order; those not in it after, by name |
| Recent | ever launched, incl. Windows tools | last launch, newest first |
| Most used | launched ≥ 1 | usage score, then count |
| Newly added | new | first seen, newest first |
| Hidden | hidden | chosen sorting |
| Category | visible in it | chosen sorting |
| Collection | not hidden | stored order |

Visible = not hidden, not removed, and (no Windows tool, or "Show Windows tools", or favourite). New = never launched, no helper, first seen more than 5 min after the oldest entry and less than 7 days ago.
Sorting (`C/Library/ResolvedApp.cs:98`): by name with the **user's culture, ignoring case**, then stable by the chosen key descending. "My order": listed ones first, others keep the incoming order. Usage score: half-life 10 days.
Sort menu: Name, Most used, Recently used, Recently installed, My order; hidden on pages with own order and while searching.

### 9.2 Layout
- Header: title, "{0} app(s)", sort button ("Sort by {0}"), grid/list button ("Show as list" E8FD / "Show as grid" F0E2; not on Home, which is always a grid), "Add an app" +.
- Tiles: Small 92×94, Medium 112×110, Large 148×142 minimum; height + 30·(text scale − 1); columns = max(1, floor((width − 44)/min)), width = floor((width − 44)/columns). Virtualised, cache half a page.
- List rows: AppRow. Results: AppRow with highlight.
- Home, above the grid: welcome card (first run only); Favorites; Recent and Most used as cards, count = max(2, floor((width − 46)/200)), each with "See all"; Most used only from 4 apps on; Collections (tiles min 210×76, first 4 icons, count); heading "Applications". Each part can be hidden and disappears when empty.
- Welcome: "NaRa found {0} apps on this PC", text with the shortcut (or how to find the tray icon if the shortcut failed), buttons "Tidy my desktop", "Start with Windows" (only if off), "Got it". Shown until dismissed or NaRa ends.
- Empty pages: icon, title, text per page (`LibraryViewModel.cs:370-383`); during the first scan "Finding your apps" with progress.
- Relative times (`AppItem.cs:162-171`): < 1 min "Just now"; < 60 min "{0} min ago"; "Today, {0}", "Yesterday, {0}" with the short time of the *user's* culture; < 7 days weekday; else `d MMM yyyy`, both in the *language's* culture.
- Status: "{0} apps · Checked {1}" (time in lower case), "Finding your apps…", "Checking for changes…", "Not scanned yet".

### 9.3 Clicks
Grid: single or double as set; Ctrl/Shift+click only selects. List rows, results, favourites strip, cards: always one click. Right-click on a selected app → menu for the whole selection; on another one → that one becomes the selection.

### 9.4 App menu (`Views/AppMenu.cs:25-120`), in order
1. *One app only:* **Open** E8A7 (Enter) · Run as administrator E7EF (Ctrl+Enter; disabled if impossible) · Open file location E838 · Create desktop shortcut E71B · separator
2. Add to / Remove from favorites E734/E8D9 · Add to collection E8B7 ▸ each collection as a tick, New collection… · Category E8EC ▸ radio list, Back to automatic E777 (if any was changed), New category… · Name color E790 ▸ Default E8D2, nine presets, More colors… · Take out of this collection E738 (only there) · separator
3. Edit details… E70F (F2, one only) · Hide ED1A / Show again E7B3 · Remove from launcher E74D
4. *One app, if uninstalling is offered:* separator · Burn it (force uninstall)… ECAD

Uninstalling is offered (`C/Uninstalling/UninstallPlanner.cs:31`) not for NaRa or a copy of it, helpers, Windows tools, Windows' own packages or anything in the Windows folder.

## 10. Quick search (`Views/QuickSearchWindow.xaml(.cs)`)
660×486 on the monitor with the pointer, 36 % from the top. Always on top, no title bar, not in Alt+Tab, title "NaRa quick search". Acrylic, or solid colour if material is Solid.
Box ("Open an app", 19), list, footer: caption and keys "Open Enter", "As admin Ctrl Enter", "Close Esc".
Empty → "Suggestions", 7: most used, favourites, new, then visible non-Windows apps, without doubles. Text → up to 30 results, "{0} result(s)". None → "Nothing matches “{0}”" or "Finding your apps…".
Up/Down **wrap around** (unlike the main window), PgUp/PgDn move 6 and clamp. Enter, Ctrl+Enter, click open and close it. Closes on Esc, on losing focus, and when the shortcut is pressed again. Opening clears the text. Created once, then hidden and reused. After Tab the list has the focus: arrows then work as in any list, only Enter and Esc are handled by the window (`:103`).

## 11. Pages

### 11.1 Get apps (`Views/StoreView`, `ViewModels/StoreViewModel.cs`)
- Shelf of 54 recommended apps in sections with icons that ship with NaRa (`C/Store/StoreShelf.cs`; tests `T/Core/StoreShelfTests.cs:39,55,63`). Above: "Recent downloads" of this run.
- Search from 2 characters, 350 ms after the last key; a newer query cancels the older one. Order: shelf hits, then apps NaRa knows, then the rest in WinGet's order. After 6 s of waiting: "Windows is getting the list of apps. The first time this can take a minute or two.".
- Card states: Available → "Install" (or "Open the Store" for Store-only ones) · Waiting · "Downloading {0}%" / "Downloading…" · "Installing…" · Installed → "Open" if NaRa knows it · Failed → "Didn't work. {0}", "Try again". Waiting and downloading ones can be cancelled.
- Tick several (Available or Failed, not Store-only) → bar at the bottom "Install {0} apps" / "Clear".
- Trouble card with "Try again" and, where useful, a second button: Missing "This PC needs one more part from Microsoft" → "Set it up"; Outdated "A part of Windows is too old" → opens App Installer in the Store (9NBLGGH4NNS1); Blocked by policy; Offline "No connection".
- Installed marks refresh when the page is shown and the last look is older than 1 min. Ids WinGet does not know disappear from the shelf.
- **Install question** (`StoreInstallDialog.cs`): details of all apps, 4 at a time ("Getting the details…"); per app publisher and version, website, licence, "Windows will ask for permission." if elevated, terms with text or link, and for apps not on the shelf "Not one of the apps NaRa recommends. Make sure this is the maker you expect: anybody can use a similar name.". Apps without an answer or details are left out and named. "By installing these apps you accept the license terms of their makers.". Links only `http`/`https`. Refused while an update of NaRa installs.
- Queue rules and tests: `C/Store/StoreQueue.cs`, `T/Core/StoreQueueTests.cs`, `T/Core/StoreTests.cs`.

### 11.2 Packs (`PacksView`, `PacksViewModel.cs`)
- "My packs" and "Ready-made". Card: icon, name, text, first 5 app letters/icons + "+n", caption "{0} apps", "… · All installed", "{0} of {1} installed", "… · Installing…". Buttons Install, Edit (own) / Make it mine (ready-made). More: Share as a file… · Make a collection of it (only if some are here) · Duplicate ("{0} (copy)") · Delete pack… (question).
- Installed = WinGet says so, or the library has an app of the same name and no conflicting version, or it was installed by NaRa within 10 min and not refuted.
- Install: only what is missing, through the install question; "Also make a collection of it" is ticked; new apps join the collection for 5 min as the library finds them. Store-only ones: "{0} is only in the Microsoft Store. Install it there." with a button. WinGet unreachable → error with "Get apps".
- Edit (`PackEditDialog.cs`): name (60, required), description (160), search (350 ms, 8 offers, Enter jumps to the first), "Add apps from this PC", "Add all {0} apps", at most 200 apps, at least 1 to save. Runtimes are not offered.
- File `.narapack` (≤ 256 KB): open by button, drop, double-click. Question lists unknown apps first with a warning; "It goes to your packs. Nothing is installed until you choose Install there."; "Keep it". Another dialog open → "NaRa is still waiting for an answer. Open the pack again after that.". Bad file → its message or "That file couldn't be read.".
- Share: file name = pack name split at characters invalid in file names, joined with a space, trailing dots removed; empty → `NaRa`.
- Tests: `T/Core/PackTests.cs`, esp. `:161 A_collection_fills_up_as_the_library_finds_the_apps`.

### 11.3 PC diary (`DiaryView`, `DiaryViewModel.cs`)
- "Since when is something wrong?": Any time / Today / 3 days / A week / A month. What: All / Added / Updated / Removed / Startup. Search. Count "{0} change(s)".
- Days as headings ("Today", "Yesterday", weekday + date, year if not this one), newest first; within a day entries known only by day last, others newest first.
- Lines (`:46`): "Installed with NaRa" / "New on this PC" / "Installed or updated" (known only from Windows) · "Updated from {0} to {1}" / "Updated" · "Removed with NaRa" / "Removed from this PC" · "Now starts with Windows" · "No longer starts with Windows"; time, or "after {0}" if NaRa was not running.
- App still there → click or right-click opens its app menu. Gone → "Get it again" searches Get apps for the name.
- More → "Clear the diary…" with question. Below the title: since when it is kept. Empty: "Nothing has changed yet" or "No changes here". Lines are freed when the page hides.
- Tests: `T/Core/DiaryTests.cs:256 NaRas_own_work_is_marked`, `:742 Shows_what_was_asked_for_newest_day_first`.

### 11.4 Uninstall (`UninstallView`, `UninstallViewModel.cs`, `UninstallManyDialog.cs`, `ForceUninstallDialog.cs`)
- All apps for which uninstalling is offered, incl. hidden, by name in user culture; search (contains, user culture, ignoring case) in name, original name, publisher. Click anywhere on the card ticks it. Ticks survive searching, go when the page closes. Right-click: app menu. Bar: "Uninstall {0} apps", "Burn {0} apps" (ECAD), "Clear".
- One uninstallation at a time in the whole program; a second request is ignored silently.

**Burning one app** (`ForceUninstallDialog.cs:30-74`)
1. "Looking at {0}…" (progress dialogs appear only after 300 ms, cannot be closed with Esc). Refused → "{0} can't be uninstalled here" + reason.
2. Question, four variants: Store app / own uninstaller / hosted by another program (only shortcuts) / no uninstaller. Notes: the Windows entry has another name; other apps that go too. Meanwhile its size is measured; after "yes" at most 1000 ms more.
3. Its uninstaller runs. Didn't start or still installed → ask whether to go on by force. Waiting window: polls each 1000 ms, closes itself 2500 ms after the entry is gone; button "Look for leftovers".
4. List of leftovers with ticks and sizes (10 s per folder, then "more than {1}"). Un/ticking the program folder or file does the same to its shortcuts and entries, not to user data. "Remove {0} items"; **default button is Close**; 0 ticked → disabled.
5. Programs running from there: "Close these programs first?"; those that refuse → nothing is removed.
6. Files → Recycle Bin, registry → `Documents\NaRa\Removed apps`. Report: what stayed first, what went, how to restore, "Open backup folder"; the icon burns if the program itself is gone, with the space freed.
7. Finally the list refreshes: manual entries whose file is gone go too (if the drive is present), and a scan runs. Any error: "Something went wrong while uninstalling {0}. Files that NaRa removed are in the Recycle Bin.".

**Several** (`UninstallManyDialog.cs`)
1. Burn with exactly 1 → the way above. Apps that cannot go are listed as "{0} stays: {1}".
2. One after the other. Those able to run silently do (first waiting for Windows Installer to be free), others show their window. "Next app" ends the turn (ignored in the first 700 ms, against double clicks), "Stop"/closing ends all at once. Silent ones get 10 min. Poll 1000 ms, then 2500 ms for last files. No default button.
3. The dialog could not open → nothing runs, "No app was uninstalled".
4. At the end all are checked again: a slow one, or one taken along, counts as gone.
5. Burning: leftovers of Gone/Unknown, not of Store apps, in one list with headings; anything shared is offered once. Up to 5 icons burn (56 DIP).
6. Report: those not gone first. Title "{0} apps are gone" / "{0} of {1} apps are gone" / "No app was uninstalled". "To remove one by force, burn it alone.".

Tests: `T/Core/UninstallBatchTests.cs`, `T/Core/ReclaimedTests.cs:70 Only_a_program_that_goes_burns`.

### 11.5 Settings (`Views/SettingsView.xaml:18-234`, max width 860)
Each change acts at once.

| Section | Rows |
|---|---|
| Appearance | Language (As in Windows, English, العربية; "Restart now" only if the effective language differs; asks like Quit while apps install, then reopens on Settings) · Theme (Dark, Light, Follow Windows) · Accent color (9 + Windows accent + custom) · Sidebar color, Heading color (9 + Default + custom) · Sidebar and home page "Choose…" · Window material (Mica, Acrylic blur, Solid) · Icon size · Animations · Living fire · Fire on the desktop (disabled in desktop mode) |
| Opening apps | Global shortcut (recorder + switch) · The shortcut opens (Quick search, The dashboard) · Open apps in the grid with (One click, Double-click) · Hide NaRa after opening an app |
| Startup and tray | Start with Windows · Start minimized · Closing keeps NaRa in the tray · Minimizing goes to the tray |
| Desktop | Tidy desktop shortcuts ("Tidy…", "Put back" if any are stored) · Show desktop icons · Use NaRa as (A launcher, My desktop) |
| Finding apps | Rescan · Notice installs right away · Also check every (15 minutes, Hour, 6 hours, Never) · Tell me about new apps · Show Windows tools · Show manuals, web links and uninstallers · expander: sources with counts, extra folders |
| Updates | Check for updates · Your version + "Check now" / "Update" |
| Your data | Backup and transfer (Import…, Export…) · Launch history "Clear" (question) · Data folder "Open" · Removed from NaRa ({0}) with "Restore" |

- Combo index = enum value; unknown interval shows "Hour".
- Recording: "Press keys…"; held modifiers shown as `Ctrl + …`; Esc or lost focus cancels; without modifier "That needs Ctrl, Alt or Win held down as well."; key-up swallowed so the button is not pressed again.
- Start with Windows blocked in Task Manager: switch off, "Turned off in Task Manager. Switching it on here allows it again.".
- Choosing "My desktop" also switches on Start with Windows; going back does **not** switch it off.
- A whole drive as extra folder: "Pick a folder rather than a whole drive.".
- Export `NaRa yyyy-MM-dd.json`. Import: question; if the file starts anything, every command is listed and the default button is Close. A safety backup is made first. Tests `T/Core/BackupServiceTests.cs:100 An_import_shows_what_it_would_start_before_it_changes_anything`.
- Bottom: "NaRa {0} · Goes online only for its updates, for Get apps and for Packs", flame 40, "Quit NaRa".

### 11.6 Other dialogs
All: one at a time (a second request returns "nothing chosen"), radius 14, default = primary unless said otherwise, Esc = cancel.
- **Edit app** (`EditAppDialog.cs:14`): icon (.png .ico .jpg .jpeg .exe; "There is no picture in that file.", "Use original"), name (120, original as placeholder), category ("Automatic ({0})"), "How it starts": program or link, arguments, start in, always as administrator; facts. Empty field = original. Quotes around paths are trimmed.
- **Add an app** (`:104`): browse (.exe .lnk .bat .cmd .url .msc *) or type; environment variables expanded; name filled in until the user types one; links allowed; "There is no file at that path.".
- **Collection**: name (60), nine colours, 18 icons; next colour by count. Menu Edit…, Move up, Move down, Delete collection… (question). **Category** (own only): Rename…, Delete category (no question).
- **Name color / custom colour**: ring picker, no alpha, "Use this color".
- **Choose what to show**: live switches for sidebar, collections, categories, home parts; "Show everything"; "Done".
- **Tidy** (`TidyDialog.cs`): shortcuts whose apps NaRa has, all ticked; public ones may need permission; moved to `Documents\NaRa\Desktop shortcuts`; Undo; partial results named. Tests `T/Windows/DesktopTidyTests.cs`.
- **Update** (`UpdateDialog.cs`): notes, size in MB rounded, at least 1; "Update now" → progress, Cancel → installs, "Hide"; no setup → "Open download page". Setup ended without closing NaRa within 10 s → failed, "Try again". Closed meanwhile → error notice.

## 12. Tray, notifications, desktop fire

**Tray** (`W/TrayIcon.cs`, menu `Services/AppHost.cs:381-417`): left click, Enter, Space → ToggleMain: hides only if visible **and** in front and launcher mode, else shows. Icon at the exact taskbar size, reloaded on DPI change; added again after Explorer restarts; if refused, retried 20 × 1500 ms.
Menu (native, dark/light): **Open NaRa** · Quick search (+ shortcut if it works) · — up to 8 favourites (`&` doubled) — · Rescan now / Scanning… (disabled) · Show desktop icons ✓ · Settings · — · Quit NaRa.
**Balloons:** title ≤ 63, text ≤ 255 UTF-16 units, NaRa icon, respects quiet hours. Click performs the action of the latest balloon, else opens the window. Used for: new apps, finished downloads, update ready, errors while hidden.

**Desktop fire** (`Services/DesktopFire.cs`, `W/DesktopFlame.cs`, `W/DesktopFlame.Place.cs`)
- Own thread and window: layered, tool window, never activated, per-pixel alpha, directly above the desktop (same helper as 8.1). 96 DIP.
- Default place: lower corner of the main monitor, right (left in Arabic), 24 from the edge, the lowest .10 of the picture below the work area. Dragged spots are kept on the nearest monitor; the chosen spot is remembered when that monitor goes and comes back (settles 600 ms after changes).
- 50 ms frames; covered by windows nothing shines through → only looks each 500 ms; locked, display off, or animations off → stands still, no timer.
- Click → main window. Drag beyond the system threshold moves. Tooltip "CPU {0}%, graphics {1}%". Menu: Open NaRa, Quick search, —, Hide this fire. Alt+F4 ignored.
- Failure: logged, the fire is gone, NaRa goes on.
- Tests: `T/Windows/DesktopFlameTests.cs:44 Only_windows_nothing_shines_through_let_it_rest` and the rest of that file.

## 13. Accessibility

- Headings: page title level 1, sections and days 2, pack names 3 (`Views/*.xaml`). Letters, pictures, flames are hidden from readers.
- Live regions, polite: notice, status texts in Get apps, Packs, Diary, Uninstall, update, "{0} of {1}: {2}" while uninstalling, space freed.
- Buttons in lists carry the app's name: "Install {0}", "Choose {0}", "Get {0} again", "More for {0}", "Remove {0}", "Restore {0}". Colours: "{0}, {1}" (name, what it colours). Shortcut button: "Global shortcut: {0}. Change". Leftovers: kind + full path.
- Everything works by keyboard; card grids are one tab stop with arrow keys. Focus returns to the card after editing or when a bar disappears.
- High contrast: system colours, marker bar for the selection, no user colours, no accent changes.
- Text size (Windows, 100–225 %): tiles +30·(s−1), Get apps cards +56, Packs +100, Uninstall +40 high.
- Ctrl+, F2, Enter are shown in menus.

## 14. C# and .NET behaviour that Rust does differently

| Topic | C# here | In Rust |
|---|---|---|
| Sorting names | `CurrentCultureIgnoreCase` (ICU/NLS of the *Windows region*, not of NaRa's language) | `str::cmp` gives another visible order. Use `CompareStringEx` (user locale, `LINGUISTIC_IGNORECASE`) or ICU4X |
| Contains, ignoring case | user culture in Uninstall; folded text in search and diary | separate functions; do not unify |
| Stable sort | `OrderBy` is stable | use `sort_by`, not `sort_unstable_by` |
| Lengths and ranges | UTF-16 units: match ranges, 60/120/160 limits, balloon 63/255, hash of names | convert at the boundary; JavaScript also counts UTF-16 |
| First letter | first UTF-16 unit that is a letter or digit; `ToUpperInvariant` maps 1 : 1 | `to_uppercase` can give several characters (ß → SS) |
| Lower case | `ToLowerInvariant` in arguments, instance name, row ids | simple mapping; final sigma and İ differ from `to_lowercase` |
| Rounding | `Math.Round` = half to even in MonitorLayout; `AwayFromZero` in Flame | `round_ties_even` and `round` |
| Double → int/byte | truncates (Mix, HSL, tile sizes) | `as` truncates and saturates: same for valid values |
| Dates | `t` in user culture; `dddd`, `d MMM yyyy`, `d MMMM` in ar-AE or invariant | `GetTimeFormatEx` user default, ICU for the rest; ar-AE Western digits must be compared |
| Percent, numbers in Arabic | `string.Format` with values isolated | port `Arabic.Fill`, not a generic formatter |
| Paths | `GetFullPath`, `GetPathRoot`, `GetFileNameWithoutExtension`, `GetInvalidFileNameChars` | `file_stem` differs for `.name`; use Win32 or port the rules; invalid = `"<>|:*?\/` and 0–31 |
| Environment | `ExpandEnvironmentVariables` leaves unknown `%X%` | `ExpandEnvironmentStringsW` does the same |
| Links | `Uri.TryCreate` accepts and normalises more | accept http/https only, then compare a list of samples |
| Records | value equality decides whether something changed | derive `PartialEq`; lists inside C# records compare by reference |
| Events | settings events arrive on the calling thread, then go to the UI thread | keep the order; coalesce, never drop the last |
| Timer | `TickCount64`, monotonic | `Instant` |
| Errors | exceptions in event handlers are logged and swallowed after start | a panic must not end the program; catch at each command |

## 15. Quirks to keep
1. Hammering on an app never starts it twice, and each click renews the 900 ms.
2. Closing clears the search, minimising does not.
3. Quick search wraps, the main window clamps.
4. "My desktop" switches on the start with Windows for good.
5. Undo of a reordering first clears the own order, then sets the earlier one: otherwise apps the earlier order did not contain would stay in it (`LibraryViewModel.cs:439-445`).
6. First run only: other shortcuts are tried when Alt+Space is taken.
7. `--quit` with nothing running starts nothing.
8. The program works from the user's folder, not its own.
9. Follow-up scans at 15 s, 60 s, and 75 s for the diary.
10. `Post` while hidden: success and info are lost on purpose, only errors reach the tray. New apps, finished downloads and updates choose the tray themselves.
11. Dangerous questions have Close as default: leftovers, import with commands. Uninstalling several has none.
12. Collection and category menus differ: one asks before deleting, the other not.

## 16. Tests

**No C# test touches `Nexus.App`.** Its rules are proven only where they live in Core and Windows (cited above). For Rust, put these under test first, as they need no window: command line, notice and announcement texts, status and relative time, page contents and order, tile sizes and column counts, colour maths, letter plate colour, navigation history, search box and key rules, store card states, pack captions, diary lines, uninstall outcomes, shortcut recorder.

## 17. Checklist

Tick each in English and Arabic (`[en] [ar]`).

**Program**
- [ ] [ ] Starts; second start shows the first one
- [ ] [ ] Each argument of 2.2, first and second start
- [ ] [ ] Hidden start at sign-in; quits from tray, Settings, installer; question while installing
- [ ] [ ] Start failure shows a message; C# and Rust versions run side by side with separate data

**Main window**
- [ ] [ ] Remembers place, size, maximised, monitor; minimum size; compact below 820
- [ ] [ ] Close and minimise as set; desktop mode stays at the bottom and survives "Show desktop"
- [ ] [ ] Sidebar rows, counts, collections, categories, tints; hide, undo, choose what to show
- [ ] [ ] Back by Alt+Left, mouse, Esc; all keys of 8.5; typing starts a search
- [ ] [ ] Search with highlight, open, as administrator, empty result → Get apps
- [ ] [ ] Drop apps on favourites, category, collection, hidden, collection tile
- [ ] [ ] Drop programs and packs from Explorer
- [ ] [ ] Notices with action, undo, dismiss, times
- [ ] [ ] Status line and progress ring; update hint

**Library**
- [ ] [ ] Home with favourites, recent, most used, collections, applications; welcome card
- [ ] [ ] All, Favorites, Recent, Most used, Newly added, Hidden, categories, collections
- [ ] [ ] Grid and list; three icon sizes; five sort orders; own order with undo
- [ ] [ ] One click / double-click; selection of several; tooltips; star; "New"; launch ring
- [ ] [ ] Every line of the app menu, for one and for several
- [ ] [ ] Edit app, own icon, name colour; add app; collection and category dialogs
- [ ] [ ] Empty pages, first scan

**Quick search**
- [ ] [ ] Shortcut opens and closes; suggestions; results; keys; closes on focus loss; right monitor

**Get apps, Packs, Diary, Uninstall**
- [ ] [ ] Shelf, search, install one / several, progress, cancel, retry, open, Store-only
- [ ] [ ] Missing, outdated, blocked, offline
- [ ] [ ] Install question with terms, links, warnings
- [ ] [ ] Own and ready-made packs: new, edit, copy, delete, install, share, open file, collection
- [ ] [ ] Diary filters, search, app menu, get again, clear
- [ ] [ ] Uninstall and burn, one and several; next, stop; leftovers; running programs; report; backup folder; burning icon

**Settings** — every row of 11.5
- [ ] [ ] Appearance · [ ] [ ] Opening apps · [ ] [ ] Startup and tray · [ ] [ ] Desktop
- [ ] [ ] Finding apps · [ ] [ ] Updates · [ ] [ ] Your data · [ ] [ ] Restart for the language

**Windows**
- [ ] [ ] Tray icon, menu, favourites, balloons and their clicks; survives an Explorer restart
- [ ] [ ] Tidy desktop, undo, put back; desktop icons switch
- [ ] [ ] Desktop fire: place, drag, click, menu, tooltip, rest when covered or locked, several monitors
- [ ] [ ] Living fire in title, Settings; follows PC load
- [ ] [ ] Update: check, balloon, notes, download, cancel, install, result, failure

**Looks and access**
- [ ] [ ] Dark, light, follow Windows; accent presets, Windows, custom; heading and sidebar colours
- [ ] [ ] Mica, acrylic, solid; animations off
- [ ] [ ] Four high-contrast themes; text size 100, 150, 225 %; scaling 100, 125, 150, 200 %
- [ ] [ ] Narrator reads names, headings, live texts; all by keyboard
- [ ] [ ] Arabic: mirrored window, caption buttons, menus; mixed names, numbers, paths read correctly
- [ ] [ ] Memory: tray, open, after a minute away from Settings and Get apps

## 18. What the interface toolkit must offer
Tauri (WebView2) is chosen. "Win32" = NaRa must do it itself next to the web view.

| Need | For | Tauri / WebView2 |
|---|---|---|
| Transparent layered window under other windows, drawn per pixel, no activation | desktop fire | Win32 only; a second web view would cost too much memory |
| Window kept at the bottom of the z-order | My desktop, fire | Win32: subclass the window of Tauri |
| Mica, acrylic, own title bar, tall caption buttons at the left in Arabic | main window, quick search | material by API with a transparent page; caption buttons and mirroring to be tried |
| Drag from the page with own data, onto sidebar; reordering with moving neighbours | library | HTML drag and drop or pointer events. Tauri's file drop handler blocks HTML drop on Windows: decide early |
| Drop from Explorer with **full paths** | adding apps, packs | only Tauri's handler gives paths |
| Virtualised grid and list with whole columns | hundreds of apps | a library or `content-visibility`; keep keyboard and reader working |
| Bidirectional text, mirrored layout | Arabic | good: `dir`, `bdi`, logical CSS |
| Screen reader: names, headings, polite live regions, lists | all | ARIA through UI Automation |
| High contrast | all | `forced-colors`, system colours |
| Text scaling of Windows | tiles, cards | to be tried: WebView2 may fold the text scale into its rasterization scale, which would enlarge everything and not only text. Read `UISettings.TextScaleFactor` in Rust and decide once |
| Icon font | all glyphs | Segoe Fluent Icons is on Windows 11, MDL2 on 10; must not be shipped along |
| Tray, balloons, native menu in dark and right to left, global shortcut | tray | plugins cover parts; quiet time, retries, Enter key, favourites with `&` to be checked, else Win32 |
| Placement across monitors, foreground rights, no Alt+Tab entry | windows | Win32 |
| Closing the page to free memory, fast reopening | tray | destroy the web view, keep state in Rust |

## 19. Porting order
1. Leaves without a window: StartupOptions, colour maths and tokens (as CSS variables), letter plate, relative time, texts and `Arabic.Fill`, SyncTo (or keyed rendering).
2. Settings and library services, then the library view model with its tests.
3. Process: single instance, data folder, log, message window, tray, hotkey, hidden start, quit.
4. Main window: frame, material, sidebar, home, grid, search, keys, launch, notices.
5. App menu, dialogs, drag and drop. Quick search.
6. Settings.
7. Get apps → Packs (needs its queue) → Diary → Uninstall (needs diary and planner; the riskiest, last).
8. Fire in the window, desktop fire, burning icon, desktop mode.
9. Updates, own installer. Then the checklist in both languages.

## 20. Open questions
1. Names of the Rust version: instance, data folder, documents folder, Run value, `.narapack` association, `unins000` check, window title. The contract demands separate ones.
2. Both versions ask for Alt+Space, a tray icon and maybe a fire. The second gets "Another app already uses this shortcut.", or tries others on its first run. Is that wanted?
3. Which of the two opens `.narapack` files?
4. Does "Tidy" of one version know the shortcuts the other moved away?
5. Is a small visible difference allowed where WinUI draws by itself (dialogs, colour picker, moving neighbours, focus rings)? The contract allows only animation frames.
6. Memory: the trial measured Tauri open at 91–96 MB against 78 MB (docs/TRIAL.md). Accepted?
7. Interface state after the web view is destroyed: all of section 3, last row, must be restored; scroll position too?
