using System.Text.Json;
using System.Text.Json.Nodes;
using Nexus.Core.Diary;
using Nexus.Core.Discovery;
using Nexus.Core.Model;
using Nexus.Core.Storage;

internal sealed partial class Files
{
    private static readonly string[] StoreIds = ["Valve.Steam", "valve.STEAM", "9nksqgp7f2nh", "9AAAAAAAAAAA", "Some.App", "some.app", "Some_One.App-2", "A.b+c", ".x", "x.", "NoDot", "", " ", "Ünï.App", "A. b", "a.b\\c", "Notepad++.Notepad++", "A." + new string('b', 126), "A." + new string('b', 127)];
    private static readonly string[] Lines = ["Weekend", "  a \t b ", "\u202Eevil\u0000", "", " \u200B", "ألعاب 😀", new string('x', 59) + "😀", new string('y', 170), "a\uE700b", "a\u0378b", "x\n\ny", "Größe", "\u00AD-\u00A0-\u2003-"];

    /// <summary>With the names of the kinds only: another number is no kind in Rust, and C# keeps it.</summary>
    private object Kind() => Pick(["Added", "Updated", "Removed", "StartsWithWindows", "NoLongerStarts", "added", " Removed "]);

    public JsonObject Diary(int odds)
    {
        _odds = odds;
        string[] versions = ["1.0", "2", new string('9', 120)], names = ["App", "", " ", "Größe", new string('n', 198) + "😀", new string('m', 201)];
        return Object(
            ("schema", Schema()), ("since", Chance(3) ? null : GoodDate()), ("lastScan", GoodDate()), ("sources", Pick(new object[] { "All", "None", "AppsFolder, Games", 3, "startmenu" })), ("folders", Some(Paths)), ("reader", Maybe(["1.2.0"])),
            ("entries", List(5, () => Object(("when", Chance(9) ? Date() : GoodDate()), ("dayOnly", Bool()), ("after", Maybe([GoodDate()])), ("kind", Kind()), ("appId", Maybe(Apps)), ("name", Pick(names)), ("publisher", Maybe(names)), ("fromVersion", Maybe(versions)), ("toVersion", Maybe(versions)), ("byNaRa", Bool())))),
            ("apps", List(4, () => Object(("id", Pick(Apps)), ("name", Pick(names)), ("publisher", Maybe(names)), ("version", Maybe(versions)), ("packageFamily", Maybe(["p"])), ("sources", Pick(new object[] { "All", "Registry", 8, 0 })), ("proof", Maybe(Paths)), ("disk", Maybe(["1"])),
                ("new", Maybe([GoodDate()])), ("came", Maybe([GoodDate()])), ("missing", Maybe([GoodDate()])), ("after", Maybe([GoodDate()])), ("unlisted", Maybe([GoodDate()])), ("isRemoved", Bool())))),
            ("startup", Chance(4) ? null : List(4, () => Object(("key", Pick(["K", "k", "l", " "])), ("name", Pick(names)), ("appId", Maybe(Apps)), ("path", Maybe(Paths)), ("isOn", Bool()), ("changed", Maybe([GoodDate()])), ("after", Maybe([GoodDate()]))))));
    }

    private (string, object?)[] PackFields() =>
        [("name", Maybe(Lines)), ("description", Maybe(Lines)), ("glyph", Maybe(["\uE7FC", "\uE700", "\uF8FF", "\uE6FF", "X", "\uE7FC\uE7FC", ""])), ("color", Maybe(Colors)), ("apps", Chance(9) ? null : List(7, () => Object(("id", Pick(StoreIds)), ("name", Maybe(Lines)), ("path", "C:\\evil.exe"))))];

    private JsonArray Packs() => List(4, () => Object([("id", Pick(["pack_1", "pack_2", "ready_x", "", " "])), .. PackFields()]));

    public JsonObject PackData(int odds)
    {
        _odds = odds;
        return Object(("schema", Schema()), ("packs", Packs()));
    }

    /// <summary>What somebody passed on.</summary>
    public JsonObject PackDocument()
    {
        _odds = Chance(3) ? 8 : 0;
        return Object([("format", Chance(20) ? "nexus-export" : "nara-pack"), ("version", Chance(15) ? Pick(new object[] { 0, 2, -1, "1", 1.5, 99999999999 }) : 1), .. PackFields()]);
    }

    public string? AppVersion() => Chance(9) ? null : Pick(["", "", "v", "V", "\"", "'v", " "]) + string.Join(Pick([".", ".", ", ", "-", "."]), Enumerable.Range(0, random.Next(5)).Select(_ => Pick(["0", "1", "2", "01", "10", "00", "beta", "2026", "٣", "123456789012345"]))) + Pick(["", "", "\"", "+c7", "+", ".0", ".0.0", " "]);
}

/// <summary>A PC on which apps come, go and change at random, and a diary about it.</summary>
internal sealed class World(Random random, Files s) : IPathProbe
{
    private const AppSources Installed = AppSources.AppsFolder | AppSources.StartMenu | AppSources.Registry;
    private static readonly string[] Names = ["Chat", "Chat 2.0", "Blender 5.1", "Blender 5.2", "Émile", "علبة", "NaRa", "Tool (x64)", "chat!"];
    private static readonly string[] Files = [@"C:\Program Files\Chat\Chat.exe", @"C:\Program Files\Chat\chat.EXE", @"C:\Program Files\Chat\bin\tray.exe", @"C:\Program Files\Blender 5.1\blender.exe", @"C:\Program Files\Blender 5.2\blender.exe", @"C:\Users\me\AppData\Local\Chat\Update.exe", @"E:\Tools\tool.exe", @"C:\Windows\System32\cmd.exe", @"C:\NaRa\NaRa.exe", @"D:\Games\Launcher\client.exe"];
    private static readonly string[] Folders = [@"C:\Program Files\Chat", @"C:\Program Files\Chat\", @"D:\Games\Launcher", @"D:\Games\Game", @"C:\Program Files\Blender 5.1", @"C:\"];
    private static readonly string[] Manifests = [@"D:\steamapps\appmanifest_1.acf", @"C:\ProgramData\x.item", @"C:\Desktop\Chat.lnk", @"C:\Program Files\Chat\Chat.exe"];
    private static readonly string[] Versions = ["1.0", "1.0.0", "v1.1", "2.0", "2.0+x", "0.0", ""];

    private DateTimeOffset _now = new(2026, 11, 20, 9, 0, 0, TimeSpan.FromHours(random.Next(-3, 5)));
    private readonly List<AppEntry> _apps = [];
    private readonly HashSet<string> _missing = [], _away = [];
    private readonly Dictionary<string, DateTimeOffset> _created = [];
    private readonly HashSet<(string, DiaryKind)> _own = [];
    private List<StartupProgram>? _startup = [];
    private AppSources _enabled = AppSources.All, _failing;
    private string[] _folders = [];
    private string _reader = "1";
    private string? _disk;
    private DateTimeOffset? _watching;
    private int _count;

    public DiaryData Diary { get; private set; } = new();
    /// <summary>Every app in every form that it had, so that a scan only has to name them.</summary>
    public List<JsonNode?> Pool { get; } = [];
    public List<object> Scans { get; } = [];
    public List<object> Steps { get; } = [];

    public PathState Check(string path) => _away.Contains(path) ? PathState.Away : _missing.Contains(path) ? PathState.Missing : PathState.Exists;

    public void Live(int scans)
    {
        for (var i = 0; i < 4; i++) Install();
        for (var i = random.Next(8); i > 0; i--) _own.Add((s.Pick(Names), s.Pick([DiaryKind.Added, DiaryKind.Removed])));
        Scan(0);
        while (Scans.Count < scans)
        {
            for (var i = random.Next(3); i >= 0; i--) Happen();
            Scan(s.Pick([0.3, 0.8, 1.25, 5, 5, 30, 60, 61, 200, 800, 1440, 5000, -20, 60 * 24 * 40]));
            if (!s.Chance(3)) Scan(s.Pick([0.5, 1.25, 1.25, 1.25, 50.0 / 60]));
        }
    }

    private DateTimeOffset? SomeDate()
    {
        var time = _now.AddDays(-s.Pick([0, 0, 1, 2, 5, 40, 800])).AddHours(-random.Next(30));
        return s.Pick<Func<DateTimeOffset?>>([() => null, () => time, () => new DateTimeOffset(time.LocalDateTime.Date), () => new DateTimeOffset(time.LocalDateTime.Date)])();
    }

    private void Install()
    {
        var file = s.Pick(Files);
        var app = new AppEntry
        {
            Id = "id" + _count++, Name = s.Pick(Names), Version = s.Pick(Versions), Publisher = s.Pick(["Maker", "Maker Inc.", "Other", "NaMoha", null]), TargetPath = file, Sources = s.Chance(3) ? Pick() : Installed,
            FirstSeen = s.Chance(4) ? _now.AddDays(-3) : _now, InstalledAt = SomeDate(), Launch = new LaunchSpec(LaunchKind.ShellItem, file), Keys = [.. IdentityKeys.ExeKeys(file, null)],
        };
        if (s.Chance(5)) app = app with { PackageFamilyName = s.Pick(["Family", "Family2"]), TargetPath = null, Keys = [] };
        else if (s.Chance(5)) app = app with { Kind = EntryKind.Game, TargetPath = null, Sources = AppSources.Games, OriginPaths = [s.Pick(Manifests)] };
        for (var i = random.Next(3); i > 0; i--) app = Change(app);
        // Usually its file came with it.
        if (!s.Chance(4)) foreach (var path in new[] { app.TargetPath, app.InstallLocation }.Concat(app.OriginPaths).OfType<string>()) { _missing.Remove(path); _created[path] = _now; }
        _apps.Add(app);
    }

    private AppSources Pick() => s.Pick([AppSources.StartMenu, AppSources.Desktop, AppSources.Manual, AppSources.Desktop | AppSources.Manual, AppSources.Registry, AppSources.ProgramFolders, AppSources.Games, AppSources.AppsFolder]);

    private AppEntry Change(AppEntry app) => random.Next(13) switch
    {
        0 or 1 or 2 => app with { Version = s.Pick(Versions) },
        3 => app with { Version = null },
        4 => app with { Name = s.Pick(Names) },
        5 => app with { TargetPath = app.IsPackaged ? null : s.Chance(4) ? null : s.Pick(Files) },
        6 => app with { Sources = s.Chance(2) ? Pick() : Installed },
        7 => app with { InstallLocation = s.Chance(3) ? null : s.Pick(Folders) },
        8 => app with { Arguments = s.Chance(2) ? null : "-pg" },
        9 => app with { InstalledAt = SomeDate() },
        10 => app with { Kind = s.Pick([EntryKind.App, EntryKind.App, EntryKind.Game, EntryKind.Helper, EntryKind.SystemTool]) },
        11 => app with { OriginPaths = s.Chance(2) ? [] : [s.Pick(Manifests)] },
        _ => app with { Id = "id" + _count++ },
    };

    private void Happen()
    {
        string Path() => s.Chance(4) ? s.Pick(Manifests) : s.Chance(4) ? s.Pick(Folders) : s.Pick(Files);
        switch (random.Next(24))
        {
            case 0 or 1 or 2 or 3: Install(); break;
            case 4 or 5 or 6 or 7 when _apps.Count > 0:
                var gone = s.Pick(_apps);
                _apps.Remove(gone);
                if (!s.Chance(4)) foreach (var path in new[] { gone.TargetPath, gone.InstallLocation }.Concat(gone.OriginPaths).OfType<string>()) _missing.Add(path);
                break;
            case 8 or 9 or 10 or 11 or 12 when _apps.Count > 0: var at = random.Next(_apps.Count); _apps[at] = Change(_apps[at]); break;
            case 13: if (!_away.Remove(Path())) _away.Add(Path()); break;
            case 14: _created[Path()] = _now.AddDays(-s.Pick([0, 1, 3, 90])); break;
            case 15: _missing.Clear(); break;
            case 16 or 17 or 18:
                _startup = [.. Enumerable.Range(0, random.Next(4)).Select(_ => new StartupProgram(s.Pick([@"User\Chat", @"USER\chat", @"Machine\x", @"User\y"]), s.Pick(["Chat", "xyz", "Émile"]), s.Chance(4) ? null : s.Pick(Files), s.Chance(4) ? "-pg" : null, !s.Chance(4))).DistinctBy(p => p.Key, StringComparer.OrdinalIgnoreCase)];
                if (s.Chance(12)) _startup = null;
                break;
            case 19: _failing = s.Chance(2) ? AppSources.None : Pick(); break;
            case 20: _enabled = s.Chance(2) ? AppSources.All : AppSources.All & ~Pick(); break;
            case 21: if (s.Chance(2)) _folders = s.Chance(2) ? [] : [@"D:\Tools"]; else if (s.Chance(4)) _reader += "1"; break;
            case 22: _disk = s.Pick(["1", "2", null]); _watching = s.Chance(2) ? null : _now; break;
            default: if (!s.Chance(3)) _own.Add((s.Pick(Names), s.Pick(Enum.GetValues<DiaryKind>()))); else _own.Clear(); break;
        }
    }

    private void Scan(double minutes)
    {
        _now = _now.AddMinutes(minutes);
        var ids = new List<int>();
        foreach (var app in _apps)
        {
            var node = JsonSerializer.SerializeToNode(app, NexusJson.Default.Catalog.Options.GetTypeInfo(typeof(AppEntry)));
            var at = Pool.FindIndex(p => JsonNode.DeepEquals(p, node));
            if (at < 0) { at = Pool.Count; Pool.Add(node); }
            ids.Add(at);
        }
        Scans.Add(new
        {
            now = _now, apps = ids, enabled = _enabled.ToString(), failing = _failing.ToString(), folders = _folders, reader = _reader, startup = _startup?.Select(p => new object?[] { p.Key, p.Name, p.Path, p.Arguments, p.IsAllowed }).ToArray(),
            missing = _missing.ToArray(), away = _away.ToArray(), created = _created.ToDictionary(), own = _own.Select(o => new[] { o.Item1, o.Item2.ToString() }).ToArray(), disk = _disk, watching = _watching,
        });
        Diary = DiaryRules.Compare(Diary, new DiaryScan
        {
            Now = _now, Apps = [.. _apps], Enabled = _enabled, Sources = _enabled & ~_failing, Folders = _folders, Reader = _reader, Startup = _startup?.ToArray(), Paths = this, WatchingSince = _watching,
            CreatedAt = p => _created.TryGetValue(p, out var time) ? time : null, Describe = p => p.Contains("tool") ? null : "About " + p, DiskOf = p => p.StartsWith('E') ? _disk : null, IsOwnWork = (name, kind) => _own.Contains((name, kind)),
        });
        Steps.Add(new object[] { DiaryRules.IsWaiting(Diary), Diary.Entries.Count, Diary.Apps.Count });
    }
}
