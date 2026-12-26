using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Nexus.Core;
using Nexus.Core.Diary;
using Nexus.Core.Library;
using Nexus.Core.Model;
using Nexus.Core.Packs;
using Nexus.Core.Storage;

/// <summary>
/// The files with the user's choices: data &lt;file&gt; &lt;seed&gt; &lt;count&gt; [folder of NaRa]. Reads files with all kinds of mistakes in them, changes the library
/// at random, imports, and asks what is shown. With a folder also the real files in it. One line per question: its name, what was asked, the answer.
/// </summary>
internal static partial class Data
{
    [GeneratedRegex("(col|cat|man)_[0-9a-f]{12}")]
    private static partial Regex NewId();

    private static readonly DateTimeOffset Now = new(2026, 12, 26, 12, 0, 0, TimeSpan.Zero);

    public static void Record(string[] args)
    {
        var (random, count) = (new Random(int.Parse(args[1])), int.Parse(args[2]));
        using var output = new StreamWriter(args[0], false, new UTF8Encoding(false)) { NewLine = "\n" };
        var options = new JsonSerializerOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        void Ask(string rule, object? asked, object? answer) => output.WriteLine(JsonSerializer.Serialize(new object?[] { rule, asked, answer }, options));

        var folder = Path.Combine(Path.GetTempPath(), "nara-record-" + Environment.ProcessId);
        var paths = new NexusPaths(folder);
        var s = new Files(random, withLocalDates: count > 1000);
        try
        {
            if (args.Length > 3)
            {
                // Copies: the services write next to what they read.
                string? Real(string name) => File.Exists(Path.Combine(args[3], name)) ? File.ReadAllText(Path.Combine(args[3], name)) : null;
                Clear(folder, paths);
                var (mySettings, myLibrary, catalog) = (Real("settings.json"), Real("library.json"), JsonSerializer.Deserialize(Real("catalog.json")!, NexusJson.Default.Catalog)!);
                File.WriteAllText(paths.Settings, mySettings);
                File.WriteAllText(paths.Library, myLibrary);
                using var settings = new SettingsService(paths);
                using var library = new LibraryService(paths);
                Ask("settings", new[] { mySettings, null }, new { value = Say(settings.Current), beside = new[] { "settings.json" } });
                Ask("library", new[] { myLibrary, null }, new { value = Say(library.Data), beside = new[] { "library.json" } });
                library.Reconcile(catalog.Entries);
                Ask("steps", new object?[] { myLibrary, new object[] { new object[] { "reconcile", catalog.Entries.Select(e => new object[] { e.Id, e.Name, e.Keys }).ToArray() } } }, new { changes = 0, value = Named(Say(library.Data)) });
                foreach (var file in Directory.GetFiles(Path.Combine(args[3], "backups"), "*.json"))
                {
                    using var packs = new PackLibrary(paths);
                    var backup = new BackupService(paths, settings, library, packs: packs);
                    var (settingsBefore, libraryBefore, packsBefore) = (Say(settings.Current)!.ToJsonString(options), Say(library.Data)!.ToJsonString(options), Say(packs.Packs)!.ToJsonString(options));
                    var review = backup.Review(file).Select(c => new object?[] { c.AppId, c.Name, c.Command, c.AsAdmin }).ToArray();
                    backup.Import(file);
                    Ask("import", new object[] { settingsBefore, libraryBefore, File.ReadAllText(file), packsBefore, false }, new { error = (string?)null, review, settings = Say(settings.Current), library = Say(library.Data), packs = Say(packs.Packs) });
                }
                if (Real("diary.json") is { } diary)
                {
                    File.WriteAllText(paths.Diary, diary);
                    Ask("diaryFile", new[] { diary, null }, new { value = Say(new PcDiary(paths).Data), beside = new[] { "diary.json" } });
                }
                if (Real("packs.json") is { } myPacks)
                {
                    File.WriteAllText(paths.Packs, myPacks);
                    using var packs = new PackLibrary(paths);
                    Ask("packsFile", new[] { myPacks, null }, new { value = Say(packs.Packs), beside = new[] { "packs.json" } });
                }
            }
            for (var i = 0; i < count; i++)
            {
                for (var j = 0; j < 8; j++)
                {
                    var (hotkey, version) = (s.Hotkey(), s.Version());
                    Ask("hotkey", hotkey, HotkeyGesture.TryParse(hotkey, out var gesture) ? gesture.ToString() : null);
                    Ask("version", version, Nexus.Core.Updates.ReleaseFeed.ParseVersion(version)?.ToString(3));
                    var date = s.Date();
                    DateTimeOffset? moment = null;
                    try { moment = JsonSerializer.Deserialize<DateTimeOffset>(JsonSerializer.Serialize(date)); } catch (JsonException) { }
                    Ask("date", date, moment);
                }

                foreach (var isLibrary in new[] { false, true })
                {
                    Clear(folder, paths);
                    var file = isLibrary ? paths.Library : paths.Settings;
                    string Text() => s.Cut(isLibrary ? s.Library(4).ToJsonString(options) : s.Settings(4).ToJsonString(options));
                    var (main, older) = (Text(), s.Chance(3) ? Text() : null);
                    File.WriteAllText(file, main);
                    if (older is not null) File.WriteAllText(file + ".bak", older);
                    JsonNode? value;
                    if (isLibrary) { using var service = new LibraryService(paths); value = Say(service.Data); }
                    else { using var service = new SettingsService(paths); value = Say(service.Current); }
                    var beside = Directory.GetFiles(folder).Select(f => Path.GetFileName(f)!).Where(f => f.StartsWith(Path.GetFileName(file))).Order(StringComparer.Ordinal).ToArray();
                    Ask(isLibrary ? "library" : "settings", new[] { main, older }, new { value, beside });
                }

                Clear(folder, paths);
                var start = s.Library(40).ToJsonString(options);
                File.WriteAllText(paths.Library, start);
                using (var library = new LibraryService(paths))
                {
                    var changes = 0;
                    library.Changed += (_, _) => changes++;
                    var steps = Enumerable.Range(0, random.Next(1, 14)).Select(_ => s.Step()).ToArray();
                    foreach (var step in steps) Apply(library, step);
                    Ask("steps", new object?[] { start, steps }, new { changes, value = Named(Say(library.Data)) });
                }

                Clear(folder, paths);
                var minePacks = s.PackData(60).ToJsonString(options);
                File.WriteAllText(paths.Packs, minePacks);
                var (mySettings, myLibrary, export) = (s.Settings(60).ToJsonString(options), s.Library(60).ToJsonString(options), s.Cut(s.Export().ToJsonString(options)));
                File.WriteAllText(paths.Settings, mySettings);
                File.WriteAllText(paths.Library, myLibrary);
                var path = Path.Combine(folder, "import.json");
                File.WriteAllText(path, export);
                using (var settings = new SettingsService(paths))
                using (var library = new LibraryService(paths))
                using (var packs = new PackLibrary(paths))
                {
                    var backup = new BackupService(paths, settings, library, packs: packs);
                    object? review = null;
                    string? error = null;
                    try
                    {
                        review = backup.Review(path).Select(c => new object?[] { c.AppId, c.Name, c.Command, c.AsAdmin }).ToArray();
                        backup.Import(path);
                    }
                    catch (InvalidDataException ex) { error = ex.Message; }
                    var isReviewedOtherwise = false;
                    var (settingsAfter, libraryAfter) = (Say(settings.Current), Say(library.Data));
                    if (error is null)
                    {
                        // The Rust version shows what will be stored, and the C# version what is in the file. So it is asked about the cleaned one.
                        var cleaned = JsonNode.Parse(export)!;
                        (cleaned["settings"], cleaned["library"]) = (settingsAfter!.DeepClone(), libraryAfter!.DeepClone());
                        settings.Dispose();
                        library.Dispose();
                        File.WriteAllText(path, cleaned.ToJsonString(options));
                        File.WriteAllText(paths.Settings, mySettings);
                        File.WriteAllText(paths.Library, myLibrary);
                        using var settingsBefore = new SettingsService(paths);
                        using var libraryBefore = new LibraryService(paths);
                        // The Rust version shows an app that the user added in one row, with what was chosen for it.
                        bool HasChoices(JsonNode library) => library["manualApps"]!.AsArray().Any(m => library["apps"]![m!["id"]!.GetValue<string>()] is { } app
                            && ((app["target"] ?? app["arguments"] ?? app["workingDirectory"]) is not null || app["alwaysAdmin"]?.GetValue<bool>() == true));
                        isReviewedOtherwise = HasChoices(libraryAfter!) || HasChoices(Say(libraryBefore.Data)!);
                        review = new BackupService(paths, settingsBefore, libraryBefore).Review(path).Select(c => new object?[] { c.AppId, c.Name, c.Command, c.AsAdmin }).ToArray();
                    }
                    Ask("import", new object[] { mySettings, myLibrary, export, minePacks, isReviewedOtherwise }, new { error, review = isReviewedOtherwise ? null : review, settings = settingsAfter, library = libraryAfter, packs = Say(packs.Packs) });
                }

                for (var j = 0; j < 8; j++)
                {
                    var (a, b) = (s.AppVersion(), s.AppVersion());
                    Ask("appVersion", new[] { a, b }, new object?[] { AppVersions.Show(a), AppVersions.Differ(a, b) });
                    var pack = s.Cut(s.PackDocument().ToJsonString(options));
                    var packPath = Path.Combine(folder, "x.narapack");
                    File.WriteAllText(packPath, pack);
                    object? found;
                    try { found = Say([PackFile.Read(packPath)]); } catch (InvalidDataException ex) { found = ex.Message; }
                    Ask("pack", pack, found);
                }
                foreach (var isDiary in new[] { false, true })
                {
                    Clear(folder, paths);
                    var text = s.Cut((isDiary ? s.Diary(5) : s.PackData(5)).ToJsonString(options));
                    File.WriteAllText(isDiary ? paths.Diary : paths.Packs, text);
                    JsonNode? value;
                    if (isDiary) value = Say(new PcDiary(paths).Data);
                    else { using var packs = new PackLibrary(paths); value = Say(packs.Packs); }
                    var beside = Directory.GetFiles(folder).Select(f => Path.GetFileName(f)!).Where(f => f.StartsWith(isDiary ? "diary.json" : "packs.json")).Order(StringComparer.Ordinal).ToArray();
                    Ask(isDiary ? "diaryFile" : "packsFile", new[] { text, null }, new { value, beside });
                }
                if (i % 4 == 0) AskDiary(Ask, random, s, scans: 14);

                Clear(folder, paths);
                var (shown, catalog) = (s.Library(0).ToJsonString(options), s.Catalog());
                File.WriteAllText(paths.Library, shown);
                using (var library = new LibraryService(paths))
                {
                    var view = new NexusSettings { ShowHelpers = s.Chance(2), ShowSystemTools = s.Chance(2) };
                    var withHidden = s.Chance(2);
                    var apps = LibraryQuery.Resolve(catalog, library, view, withHidden);
                    var orders = Enum.GetValues<SortMode>().Select(m => LibraryQuery.Sort(apps, m, library.Data.CustomOrder, Now).Select(a => a.Id).ToArray()).ToArray();
                    var details = apps.Select(a => new object?[] { a.Id, a.Name, a.CategoryId, a.IsManual, JsonSerializer.SerializeToNode(a.EffectiveLaunch, NexusJson.Default.Catalog.Options), UsageRank.Score(a.User, Now) }).ToArray();
                    Ask("shown", new object?[] { shown, JsonSerializer.SerializeToNode(catalog, NexusJson.Default.Catalog), view.ShowHelpers, view.ShowSystemTools, withHidden }, new { orders, details });
                }
            }
        }
        finally { Directory.Delete(folder, recursive: true); }
        Console.WriteLine($"{count} rounds");
    }

    /// <summary>Only the diary of random PCs: diary &lt;file&gt; &lt;seed&gt; &lt;count&gt;.</summary>
    public static void RecordDiary(string[] args)
    {
        var random = new Random(int.Parse(args[1]));
        using var output = new StreamWriter(args[0], false, new UTF8Encoding(false)) { NewLine = "\n" };
        var options = new JsonSerializerOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        for (var i = 0; i < int.Parse(args[2]); i++)
            AskDiary((rule, asked, answer) => output.WriteLine(JsonSerializer.Serialize(new object?[] { rule, asked, answer }, options)), random, new Files(random, withLocalDates: false), scans: 40);
    }

    private static void AskDiary(Action<string, object?, object?> ask, Random random, Files s, int scans)
    {
        // Days depend on the time zone, so whoever answers has to be in the same one.
        double Offset(int month) => TimeZoneInfo.Local.GetUtcOffset(new DateTime(2026, month, 1)).TotalMinutes;
        var zone = new[] { Offset(1), Offset(7) };
        var world = new World(random, s);
        world.Live(scans);
        ask("diary", new { zone, world.Pool, scans = world.Scans }, new { world.Steps, value = Say(world.Diary) });
        for (var i = 0; i < 5; i++)
        {
            var (topic, span) = (s.Chance(2) ? DiaryTopic.All : s.Pick(Enum.GetValues<DiaryTopic>()), s.Pick(Enum.GetValues<DiarySpan>()));
            var search = s.Pick(["", "", "", "", "blender", " CHAT", "5.1", "émile", "علب"]);
            var today = world.Diary.LastScan.LocalDateTime.Date.AddDays(random.Next(-3, 40));
            ask("diaryQuery", new { zone, diary = Say(world.Diary), topic = topic.ToString(), span = span.ToString(), search, today = today.ToString("yyyy-MM-ddT00:00:00Z") },
                DiaryQuery.Select(world.Diary.Entries, topic, span, search, today).Select(e => world.Diary.Entries.ToList().FindIndex(x => ReferenceEquals(x, e))).ToArray());
        }
    }

    private static void Clear(string folder, NexusPaths paths)
    {
        if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
        paths.EnsureCreated();
    }

    private static JsonNode? Say(NexusSettings settings) => JsonSerializer.SerializeToNode(settings, NexusJson.Default.NexusSettings);
    private static JsonNode? Say(LibraryData library) => JsonSerializer.SerializeToNode(library, NexusJson.Default.LibraryData);

    /// <summary>A number that is no kind and no source stays in C#. In Rust such a line is none, and only the known sources count.</summary>
    private static JsonNode? Say(DiaryData diary) => JsonSerializer.SerializeToNode(diary with
    {
        Schema = DiaryData.CurrentSchema,
        Folders = [.. diary.Folders.OfType<string>()],
        Sources = diary.Sources & AppSources.All,
        Apps = [.. diary.Apps.Select(a => a with { Sources = a.Sources & AppSources.All })],
        Entries = [.. diary.Entries.Where(e => Enum.IsDefined(e.Kind))],
    }, NexusJson.Default.DiaryData);
    private static JsonNode? Say(IReadOnlyList<Pack> packs) => JsonSerializer.SerializeToNode(new PackData { Packs = packs }, NexusJson.Default.PackData)!["packs"]!.DeepClone();

    /// <summary>New ids are random and new apps have the time of day: both sides call them by their order.</summary>
    private static JsonNode? Named(JsonNode? library)
    {
        foreach (var app in library!["manualApps"]!.AsArray()) app!.AsObject().Remove("addedAt");
        var known = new List<string>();
        foreach (var part in new[] { "collections", "customCategories", "manualApps" })
            foreach (var item in library[part]!.AsArray())
                if (NewId().IsMatch(item!["id"]!.GetValue<string>())) known.Add(item["id"]!.GetValue<string>());
        var text = library.ToJsonString();
        for (var i = 0; i < known.Count; i++) text = text.Replace(known[i], $"new {i}");
        return JsonNode.Parse(text);
    }

    private static void Apply(LibraryService l, object?[] step)
    {
        string[] Ids(int at) => (string[])step[at]!;
        string? Text(int at) => (string?)step[at];
        string One(int at) => (string)step[at]!;
        bool Is(int at) => (bool)step[at]!;
        string Nth(IEnumerable<string> ids, int at) => ids.ToArray() is { Length: > 0 } some ? some[(int)step[at]! % some.Length] : "none";
        string Collection(int at) => Nth(l.Data.Collections.Select(c => c.Id), at);
        string Category(int at) => Nth(l.Categories.Select(c => c.Id), at);
        switch (One(0))
        {
            case "favorite": l.SetFavorite(One(1), Is(2)); break;
            case "favoriteOrder": l.SetFavoriteOrder(Ids(1)); break;
            case "hidden": l.SetHidden(One(1), Is(2)); break;
            case "removed": l.SetRemoved(One(1), Is(2)); break;
            case "edits": l.SetEdits(One(1), new AppEdits(Text(2), Text(3), Text(4), Text(5), Text(6), Text(7), Is(8))); break;
            case "nameColor": l.SetNameColor(Ids(1), Text(2)); break;
            case "category": l.SetCategory(Ids(1), Category(2)); break;
            case "customOrder": l.SetCustomOrder(Ids(1)); break;
            case "launch": l.RecordLaunch(One(1), DateTimeOffset.Parse(One(2))); break;
            case "clearHistory": l.ClearHistory(); break;
            case "createCollection": l.CreateCollection(One(1), Text(2), Text(3)); break;
            case "updateCollection": l.UpdateCollection(Collection(1), One(2), One(3), One(4)); break;
            case "deleteCollection": l.DeleteCollection(Collection(1)); break;
            case "moveCollection": l.MoveCollection(Collection(1), (int)step[2]!); break;
            case "add": l.AddToCollection(Collection(1), Ids(2)); break;
            case "take": l.RemoveFromCollection(Collection(1), Ids(2)); break;
            case "collectionOrder": l.SetCollectionOrder(Collection(1), Ids(2)); break;
            case "createCategory": l.CreateCategory(One(1), Text(2)); break;
            case "renameCategory": l.RenameCategory(Category(1), One(2), One(3)); break;
            case "deleteCategory": l.DeleteCategory(Category(1)); break;
            case "addManual": l.AddManual(One(1), One(2), Text(3), Text(4)); break;
            case "updateManual":
                if (l.Data.ManualApps.Count > 0) l.UpdateManual(l.Data.ManualApps[(int)step[1]! % l.Data.ManualApps.Count] with { Name = One(2), Target = One(3), Arguments = Text(4) });
                break;
            case "removeManual": l.RemoveManual(Nth(l.Data.ManualApps.Select(m => m.Id), 1)); break;
            case "reconcile": l.Reconcile([.. ((object[])step[1]!).Cast<object[]>().Select(e => Files.Entry((string)e[0], (string)e[1], (string[])e[2]))]); break;
            default: throw new InvalidOperationException(One(0));
        }
    }
}

/// <summary>Files as NaRa writes them, and as somebody else may have left them.</summary>
internal sealed partial class Files(Random random, bool withLocalDates)
{
    private static readonly string[] Apps = ["a", "b", "c", "d", "e", "f"];
    private static readonly string[] Keys = ["exe:a", "exe:b", "EXE:A", "aumid:c", "lnk:d", "exe:straße", "exe:e"];
    private static readonly string[] Words = ["Work", " Play ", "GAMES", "games", "ألعاب", "Größe", "  ", "", "\u200B", "3D", "work", "a\u202Eb", "x\ny", "\u200B x \u200E"];
    private static readonly string[] Paths = [@"C:\T\Tool.exe", @"D:\", "steam://run/1", @"\\nas\share\", @"C:\a.b\c", "x.exe", " ", @"//nas/x.ico", "C:/T/My Tool.EXE", ".url", "C:tool.exe"];
    private static readonly string[] Colors = ["#ff0000", " #AbCdEf ", "red", "#12345", "", "system", " SYSTEM", "#１23456"];

    public bool Chance(int one) => random.Next(one) == 0;
    public T Pick<T>(IReadOnlyList<T> from) => from[random.Next(from.Count)];
    private string[] Some(IReadOnlyList<string> from) => [.. Enumerable.Range(0, random.Next(6)).Select(_ => Pick(from))];
    private string? Maybe(IReadOnlyList<string> from) => Chance(3) ? null : Pick(from);
    private bool Bool() => Chance(2);

    public string Hotkey()
    {
        string[] parts = ["Alt", "ctrl", "Control", "SHIFT", " win ", "Windows", "K", "k", "7", "F1", "f12", "F24", "F25", "F0", "F01", "F 1", "f-1", "Space", "pageup", "`", "=", "]", "é", "Banana", "", "F123", "/", "Enter"];
        return string.Join('+', Enumerable.Range(0, random.Next(1, 5)).Select(_ => Pick(parts)));
    }

    public string Version() => Pick(["v", "", "V", " ", ""]) + string.Join('.', Enumerable.Range(0, Chance(5) ? random.Next(1, 5) : 3).Select(_ => Pick(["0", "1", "01", "12", "99999", "100000", "٣", "", "2-beta", "+1"])[..])) + Pick(["", "", "", "\n", "-x"]);

    public string Date()
    {
        var date = Pick(["2026-12-26", "2024-02-29", "2025-02-29", "0001-01-01", "9999-12-31", "2026-1-2", "2026-13-01", "0000-01-01", "+2026-01-01", "2026-06-30"]);
        var time = Pick(["", "T10:00", "T10:00:05", "T23:59:59.9999999", "T10:00:00.1234567891", "T10:00:00.5", "T24:00:00", "T10:60", "T10", " 10:00:00", "t10:00:00", "T10:00:00.", "T10:00:60", "T01:02:03.12345678901234567"]);
        var offset = Pick(["Z", "+03:00", "-05:30", "+14:00", "+14:01", "-14:00", "+3:00", "+0300", "z", "+03", "+00:60", "-00:00", "Z "]);
        if (withLocalDates && Chance(4)) offset = "";
        return date + time + (time.Length == 0 && !withLocalDates ? "x" : time.Length == 0 && Chance(2) ? "" : offset);
    }

    private string GoodDate() => new DateTimeOffset(2026, random.Next(1, 13), random.Next(1, 28), random.Next(24), random.Next(60), 0, TimeSpan.FromHours(random.Next(-3, 5))).ToString("yyyy-MM-ddTHH:mm:sszzz");

    /// <summary>One in so many files is not what NaRa writes. 0 is none.</summary>
    private int _odds;

    private JsonNode? V(object? good)
    {
        if (_odds > 0 && Chance(_odds * 6))
            return Pick<Func<JsonNode?>>([() => null, () => 5, () => "x", () => new JsonArray(), () => new JsonObject(), () => true, () => -1, () => 1.5, () => 99999999999, () => "", () => new JsonArray(null, 1, "y")])();
        return good switch { null => null, string[] list => new JsonArray([.. list.Select(t => V(t))]), JsonNode node => node, _ => JsonSerializer.SerializeToNode(good) };
    }

    private JsonObject Object(params (string Name, object? Value)[] fields)
    {
        var result = new JsonObject();
        foreach (var (name, value) in fields)
            if ((value is not null || Chance(20)) && !(_odds > 0 && Chance(_odds * 6))) result[name] = V(value);
        return result;
    }

    private JsonArray List(int most, Func<object?> item) => new([.. Enumerable.Range(0, random.Next(most + 1)).Select(_ => V(item()))]);

    private object Schema() => _odds > 0 && Chance(_odds * 3) ? Pick(new object[] { 0, 2, 7, -1, "1", 1.5 }) : 1;

    private object Choice(params string[] names)
    {
        var at = random.Next(names.Length);
        return _odds == 0 || !Chance(4) ? names[at] : Pick(new object[] { names[at].ToLowerInvariant(), at, at.ToString(), 77, " " + names[at] + " ", "77", "+1", names[at] + ",", "Neon", names[at] + ", " + names[0], "" });
    }

    public JsonObject Settings(int odds)
    {
        _odds = odds;
        return Object(
            ("schema", Schema()), ("language", Choice("System", "English", "Arabic")), ("theme", Choice("Dark", "Light", "System")), ("accent", Pick(Colors)), ("sidebarColor", Maybe(Colors)),
            ("headingColor", Maybe(Colors)), ("backdrop", Choice("Mica", "Acrylic", "Solid")), ("animations", Bool()), ("iconScale", Choice("Small", "Medium", "Large")), ("layout", Choice("Grid", "List")),
            ("sort", Choice("Custom", "Name", "MostUsed", "RecentlyUsed", "RecentlyInstalled")), ("hiddenParts", Some(["row:a", "ROW:A", " row:b ", "", new string('x', 200), new string('y', 201), "category:ß"])),
            ("flameFollowsPc", Bool()), ("gridClick", Choice("Single", "Double")), ("hotkeyEnabled", Bool()), ("hotkey", Hotkey()), ("hotkeyAction", Choice("QuickSearch", "Dashboard")), ("closeToTray", Bool()),
            ("desktopMode", Choice("Supplement", "Replace")), ("rescanMinutes", Pick([0, 60, -1, 10080, 10081, int.MaxValue])), ("sources", Pick(new object[] { "All", "None", "AppsFolder, Games", "startmenu,desktop", 3, 255, 256, 0, -1, 1048579, "3", "Moon", "All, Games", "" })),
            ("extraFolders", Some(Paths)), ("showHelpers", Bool()), ("updateCheck", Bool()), ("flameSpot", Chance(2) ? Object(("x", random.Next(-9, 9)), ("y", 5)) : null),
            ("placement", Chance(2) ? Object(("x", Pick([0, -100000, 100001])), ("y", 1), ("width", Pick([800, 0, 100000, 100001])), ("height", 600), ("maximized", Bool()), ("monitor", Maybe(["M1"])), ("dpi", Pick([96, 0, -5, 144]))) : null),
            ("firstRunDone", Bool()), ("lastUpdateCheck", Chance(2) ? GoodDate() : null), ("announcedUpdate", Chance(2) ? Version() : null), ("later", 1));
    }

    public JsonObject Library(int odds)
    {
        _odds = odds;
        var apps = new JsonObject();
        foreach (var id in Some([.. Apps, " ", "C:\\my app's.exe", "x.y[1]"]).Distinct())
            apps[id] = V(Object(
                ("favorite", Bool()), ("hidden", Chance(4)), ("removed", Chance(6)), ("name", Maybe(Words)), ("categoryId", Maybe(["games", "cat_1", "cat_gone", "", " "])), ("iconPath", Maybe(Paths)), ("nameColor", Maybe(Colors)),
                ("target", Chance(3) ? Pick(Paths) : null), ("arguments", Chance(3) ? Pick(["-x", " ", "--a b"]) : null), ("workingDirectory", Chance(4) ? Pick(Paths) : null), ("alwaysAdmin", Chance(5)), ("launchCount", random.Next(-1, 5)),
                ("lastLaunched", Chance(2) ? GoodDate() : null), ("recentLaunches", new JsonArray([.. Enumerable.Range(0, Chance(9) ? 65 : random.Next(4)).Select(_ => V(GoodDate()))])), ("keys", Some(Keys)), ("lastKnownName", Maybe(Words))));
        string[] glyphs = ["\uE001", "", " ", "x"];
        return Object(
            ("schema", Schema()), ("apps", apps), ("favoriteOrder", Some(Apps)), ("customOrder", Some([.. Apps, " "])),
            ("collections", List(3, () => Object(("id", Pick(["col_1", "col_2", "col_3", ""])), ("name", Pick(Words)), ("glyph", Pick(glyphs)), ("color", Pick(Colors)), ("appIds", Some(Apps))))),
            ("customCategories", List(3, () => Object(("id", Pick(["cat_1", "cat_2", "games", " "])), ("name", Pick(Words)), ("glyph", Pick(glyphs)), ("builtIn", Bool())))),
            ("manualApps", List(3, () => Object(("id", Pick(["man_1", "man_2", "a"])), ("name", Pick(Words)), ("target", Pick(Paths)), ("arguments", Maybe(["-x", " "])), ("workingDirectory", Maybe(Paths)), ("addedAt", GoodDate())))),
            ("archivedShortcuts", List(2, () => Object(("originalPath", Pick([@"C:\D\a.lnk", ""])), ("archivedPath", Pick([@"C:\X\a.lnk", @"\\nas\a.lnk", @"C:\Windows\win.ini"])), ("movedAt", GoodDate())))));
    }

    /// <summary>Most of them can be imported: names are never blank then, and counts not negative.</summary>
    public JsonObject Export()
    {
        var odds = Chance(3) ? 6 : 0;
        var (settings, library) = (Settings(odds), Library(odds));
        settings["schema"] = settings["schema"]?.GetValueKind() == JsonValueKind.Number && odds == 0 ? 1 : settings["schema"]?.DeepClone();
        if (!Chance(5)) Complete(library);
        _odds = odds;
        return Object(("format", "nexus-export"), ("schema", Schema()), ("exportedAt", Chance(9) ? Date() : GoodDate()), ("settings", settings), ("library", library), ("packs", Chance(3) ? null : Packs()));
    }

    private static void Complete(JsonObject library)
    {
        bool IsBlank(JsonNode? node) => node is JsonValue v && v.TryGetValue<string>(out var text) && string.IsNullOrWhiteSpace(text);
        if (library["apps"] is JsonObject apps)
        {
            apps.Remove(" ");
            foreach (var (_, app) in apps)
                if (app is JsonObject o && o["launchCount"]?.ToJsonString() == "-1") o["launchCount"] = 1;
        }
        foreach (var list in new[] { "favoriteOrder", "customOrder" })
            if (library[list] is JsonArray ids) for (var i = ids.Count - 1; i >= 0; i--) if (IsBlank(ids[i])) ids.RemoveAt(i);
        foreach (var list in new[] { "collections", "customCategories", "manualApps", "archivedShortcuts" })
            if (library[list] is JsonArray items)
                foreach (var item in items.OfType<JsonObject>())
                    foreach (var name in new[] { "id", "name", "target", "originalPath", "archivedPath" })
                        if (IsBlank(item[name])) item[name] = "filled";
    }

    /// <summary>Sometimes only the beginning of it is left.</summary>
    public string Cut(string text) => Chance(12) ? text[..random.Next(text.Length)] : Chance(40) ? Pick(["", "null", "[]", "5", "{}", "\0\0"]) : text;

    public object?[] Step()
    {
        var app = Pick(Apps);
        return random.Next(26) switch
        {
            0 or 1 => ["favorite", app, !Chance(4)],
            2 => ["favoriteOrder", Some(Apps)],
            3 or 4 => ["hidden", app, Bool()],
            5 => ["removed", app, Bool()],
            6 or 7 => ["edits", app, Maybe(Words), Maybe(["games", "cat_1", "x"]), Maybe(Paths), Maybe(Paths), Maybe(["-x", " "]), Maybe(Paths), Bool()],
            8 => ["nameColor", Some(Apps), Maybe(Colors)],
            9 => ["category", Some(Apps), random.Next(20)],
            10 => ["customOrder", Some(Apps)],
            11 => ["launch", app, GoodDate()],
            12 => Chance(3) ? ["clearHistory"] : ["launch", app, GoodDate()],
            13 => ["createCollection", Pick(Words), Maybe(["\uE002", " "]), Maybe(Colors)],
            14 => ["updateCollection", random.Next(9), Pick(Words), Pick(["", "g"]), Pick(Colors)],
            15 => ["deleteCollection", random.Next(9)],
            16 => ["moveCollection", random.Next(9), random.Next(5)],
            17 => ["add", random.Next(9), Some(Apps)],
            18 => ["take", random.Next(9), Some(Apps)],
            19 => ["collectionOrder", random.Next(9), Some(Apps)],
            20 => ["createCategory", Pick(Words), Maybe(["\uE002", " "])],
            21 => ["renameCategory", random.Next(20), Pick(Words), Pick(["", "g"])],
            22 => ["deleteCategory", random.Next(20)],
            23 => ["addManual", Pick(Words), Pick(Paths.Where(p => p != " ").ToArray()), Maybe(["-x", " "]), Maybe(Paths)],
            24 => Chance(2) ? ["updateManual", random.Next(9), Pick(Words), Pick(Paths.Where(p => p != " ").ToArray()), Maybe(["-y"])] : ["removeManual", random.Next(9)],
            _ => ["reconcile", Apps.Concat(["g", "h", "i"]).Where(_ => Bool()).Select(id => (object)new object[] { id, Pick(Words), Some(Keys) }).ToArray()],
        };
    }

    public static AppEntry Entry(string id, string name, string[] keys) => new() { Id = id, Name = name, Keys = keys, Launch = new LaunchSpec(LaunchKind.ShellItem, "x") };

    /// <summary>Names of small letters only: how others are sorted depends on the language of Windows.</summary>
    public Catalog Catalog()
    {
        string[] names = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota"];
        var entries = Apps.Concat(["g", "h", "i"]).Select((id, i) => new AppEntry
        {
            Id = id, Name = names[i], Kind = Pick(Enum.GetValues<EntryKind>()), TargetPath = Maybe([.. Paths, @"C:\NaRa.exe", @"C:\nexus.EXE"]), Arguments = Maybe(["-found"]), WorkingDirectory = Maybe([@"C:\found"]),
            Launch = new LaunchSpec(Pick(Enum.GetValues<LaunchKind>()), "started", Maybe(["-own"])), PackageFamilyName = Chance(4) ? "p" : null, Publisher = Maybe(["NaMoha", "namoha", "Other"]), AutoCategory = Pick(["games", "other"]),
            Sources = Pick([AppSources.Manual, AppSources.Games | AppSources.Manual, AppSources.Desktop]), FirstSeen = DateTimeOffset.Parse(GoodDate()), InstalledAt = Chance(2) ? DateTimeOffset.Parse(GoodDate()) : null,
        });
        return new Catalog { Entries = [.. entries.OrderBy(_ => random.Next())] };
    }
}
