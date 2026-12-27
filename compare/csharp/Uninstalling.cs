using System.Globalization;
using System.Reflection;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using Nexus.Core.Discovery;
using Nexus.Core.Model;
using Nexus.Core.Store;
using Nexus.Core.Uninstalling;
using Nexus.Core.Updates;

/// <summary>Store, updates and uninstalling: uninstall &lt;file&gt; &lt;seed&gt; &lt;count&gt;. Single questions first, then made-up PCs from which every app is removed.</summary>
internal static class Uninstalling
{
    private const string Me = @"C:\Users\me", Local = Me + @"\AppData\Local", Roaming = Me + @"\AppData\Roaming", Files = @"C:\Program Files", Files86 = @"C:\Program Files (x86)";
    private const string Machine = @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion", User = @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion", Software = @"HKEY_CURRENT_USER\Software";
    private const string System32 = @"C:\Windows\system32", Guid = "{01234567-89AB-CDEF-0123-456789ABCDEF}", WebId = "abcdefghijklmnopabcdefghijklmnop";

    // The same as in core/tests/pc/mod.rs.
    private static readonly ProtectedPlaces Places = new()
    {
        ProgramRoots = [Files, Files86, Local + @"\Programs"], DataRoots = [Roaming, Local, Me + @"\AppData\LocalLow", @"C:\ProgramData"],
        Shared = [Files + @"\Common Files", @"D:\Games", @"D:\SteamLibrary\steamapps", @"D:\SteamLibrary\steamapps\common"],
        Sealed = [@"C:\Windows", Local + @"\Microsoft", Roaming + @"\Microsoft", Local + @"\Packages", Local + @"\Temp", Local + @"\NaRa", Local + @"\Programs\NaRa", Me + @"\Documents\NaRa"],
        Personal = [Me + @"\Desktop", Me + @"\Documents", Me + @"\OneDrive", @"D:\My Pictures"], Users = @"C:\Users", Profile = Me, AppData = Me + @"\AppData",
    };
    private static readonly RegistryPlaces Registry = new() { Uninstall = [Machine + @"\Uninstall", User + @"\Uninstall"], AppPaths = [Machine + @"\App Paths", User + @"\App Paths"], Run = [Machine + @"\Run", User + @"\Run"] };

    private sealed class Pc : IPcView
    {
        public List<string> Paths = [], Keys = [], Links = [];
        public Dictionary<string, string> Long = [], Real = [];
        public bool Exists(string path) => Paths.Any(p => PathRules.SamePath(p, path) || PathRules.IsUnder(p, path));
        public bool IsFile(string path) => Paths.Any(p => PathRules.SamePath(p, path)) && !Paths.Any(p => PathRules.IsUnder(p, path));
        public bool IsOnFixedDrive(string path) => "CD".Contains(char.ToUpperInvariant(path[0]));
        public string LongPath(string path) => Long.FirstOrDefault(l => path.StartsWith(l.Key, StringComparison.OrdinalIgnoreCase)) is { Key: { } key, Value: var value } ? value + path[key.Length..] : path;
        public string? RealPath(string path) => Real.FirstOrDefault(r => r.Key.Equals(path, StringComparison.OrdinalIgnoreCase)).Value ?? path;
        public bool HasLink(string path) => Links.Any(l => PathRules.SamePath(l, path) || PathRules.IsUnder(path, l));
        public IReadOnlyList<string> Folders(string path) => Children(Paths, path, true);
        public IReadOnlyList<string> SubKeys(string key) => Children(Keys, key, false);
        private static List<string> Children(IEnumerable<string> all, string parent, bool foldersOnly) =>
            [.. all.Where(p => p.StartsWith(parent + "\\", StringComparison.OrdinalIgnoreCase)).Select(p => (Path: p, Cut: p.IndexOf('\\', parent.Length + 1)))
                .Where(p => p.Cut > 0 || !foldersOnly).Select(p => p.Cut > 0 ? p.Path[..p.Cut] : p.Path).Distinct(StringComparer.OrdinalIgnoreCase)];
        public object Said => new { Paths, Keys, Links, Long = Long.Select(l => new[] { l.Key, l.Value }), Real = Real.Select(l => new[] { l.Key, l.Value }) };
    }

    private static object? Hidden(Type type, string name, params object?[] arguments)
    {
        try { return type.GetMethod(name, BindingFlags.Static | BindingFlags.NonPublic | BindingFlags.Public)!.Invoke(null, arguments); }
        catch (TargetInvocationException e) when (e.InnerException is UpdateException or JsonException or InvalidOperationException or FormatException) { return "error"; }
    }

    public static void Record(string[] args)
    {
        CultureInfo.CurrentCulture = CultureInfo.CurrentUICulture = CultureInfo.InvariantCulture;
        var (random, count) = (new Random(int.Parse(args[1])), int.Parse(args[2]));
        var s = new Samples(random);
        using var output = new StreamWriter(args[0], false, new UTF8Encoding(false)) { NewLine = "\n" };
        var options = new JsonSerializerOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping, IncludeFields = true };
        void Ask(string rule, object? asked, object? answer) => output.WriteLine(JsonSerializer.Serialize(new[] { rule, asked, answer }, options));
        object? Said(UninstallCommand? c) => c is null ? null : new object?[] { c.Target, c.Arguments, c.IsAddress };
        bool IsFile(string path) => path.Length % 3 != 0 || path.Contains("system32", StringComparison.OrdinalIgnoreCase);

        string[] pieces = [@"C:\", "c:/", "D:", @"\\?\", @"\\", @"\", "/", "..", ".", " ", "Program Files", "PROGRA~1", "App", "Windows", "Users", "me", "other", "AppData", "Local", "Roaming", "Desktop", "steamapps", "common", "CON", "nul.txt", "COM1", "lpt9.a", "com¹", "aux ", "%", "%a%", ":", "*", "\n", "Common Files", "Windows NT", "WindowsApps", "Programs", "Maker", "Games", "Super App", "Temp", "ProgramData", "تطبيق", "É", "x.exe"];
        string[] roots = [Files, Files86, Local, Roaming, Local + @"\Programs", @"C:\ProgramData", "D:", @"D:\Games", "C:", @"E:\X", Me, Me + @"\Desktop", @"C:\Windows", @"D:\SteamLibrary\steamapps\common", @"D:\My Pictures", @"C:\Users\other"];
        string Path() => s.Chance(3) ? string.Concat(Enumerable.Range(0, random.Next(1, 8)).Select(_ => s.Pick(pieces)))
            : s.Pick(roots) + string.Concat(Enumerable.Range(0, random.Next(0, 4)).Select(_ => "\\" + s.Pick(pieces[9..])));
        string[] commandPieces = ["\"", "\"", " ", " ", @"C:\App\u.exe", @"C:\Program Files\My App\un inst.exe", "MsiExec.exe", "msiexec", "/I", "/x", "-i ", Guid, Guid.ToLowerInvariant(), "/qn", "/S", "rundll32", " a.dll,Remove", "steam://uninstall/440", "http://x", ".exe", ".bat", ".cmd ", "..", "\t", "\n", @"\\server\u.exe", @"C:\Windows\system32\msiexec.exe", "u.exe", "/VERYSILENT", "/norestart", "."];
        string CommandText() => s.Chance(3) ? $"\"{Path()}\" {s.Pick(commandPieces)}" : string.Concat(Enumerable.Range(0, random.Next(1, 7)).Select(_ => s.Pick(commandPieces)));
        string[] companies = ["Discord Inc.", "Maker, LLC", "The Foo Company", "Foo Software GmbH", "Avast Software s.r.o.", "X Corp", "Igor Pavlov", "(c) Me", "Maker Technologies Ltd.", "Co", "NVIDIA Corporation", "S.A. Foo S.A", "Foundation", "Valve"];
        string[] markdown = ["# ", "## Install", "## New", "### ", "#", "- ", "* ", "+ ", "  - ", "1. ", "[x] ", "- [ ] ", "**", "*", "_", "__", "`", "```", "~~~", "\n", "\n", "\n\n", "\r\n", "[a](http://b)", "[", "](", ")", "![i](u)", "<b>", "</b>", "<", ">", "<!--", "-->", "&amp;", "&lt;", "&#65;", "&#x42;", "&#xD800;", "&#0;", "&#99999999;", "&nbsp;", "&", "---", "***", "===", "text", "some_file_name", " ", " ", "a", "جديد", "🚀", "\u0007", "\t", "> ", "| a | b |", "\\*", "## Is it the real file?", "http://x.y/a_b_c"];
        string[] tags = ["v1.2.0", "1.2.0", "v1.1.0", "v2.0.0", "v01.2.0", "v1.2", "v1.2.3.4", "V1.2.0", "v1.2.0 ", "v10.20.30", "v2147483647.0.0", "v2147483648.0.0", "x", ""];
        string[] statuses = ["InstallError", "DownloadError", "BlockedByPolicy", "CatalogError", "InternalError", "InvalidOptions", "NoApplicableInstallers", "PackageAgreementsNotAccepted", "ManifestError", "NoApplicableUpgrade", "Ok", "x"];
        uint[] codes = [0, 0x8A15010B, 0x8A15010C, 0x8A150105, 0x8A150008, 0x8A150011, 0x800700E1, 0x8A150056, 0x8A150006, 0x80004005, 0x80072EE7, 0x80070005, 0x800704C7, 0x8A150101, 0x8A150102, 0x8A150103, 0x8A150104, 0x8A150106, 0x8A150107, 0x8A150108, 0x8A150109, 0x8A15010A, 0x8A15010D, 0x8A15010E, 0x8A15010F, 0x8A150110, 0x8A150111, 0x8A150112, 0x8A150113, 0x8A150010, 0x8A150014, 0x8A150019, 0x80070070, 0x80070642];

        foreach (var status in statuses)
            foreach (var code in codes)
                foreach (var installer in new uint[] { 0, 1, 2, 5, 112, 740, 1223, 1602, 1603, 1618, 1641, 3010 })
                    Ask("storeError", new object[] { status, code, installer }, new object[] { StoreErrors.Explain(status, unchecked((int)code), installer), StoreErrors.IsRestart(unchecked((int)code), installer) });
        for (var i = 0; i < 1500; i++)
        {
            var code = 0x8A150000u + (uint)random.Next(0x200);
            Ask("storeError", new object[] { "InstallError", code, 0u }, new object[] { StoreErrors.Explain("InstallError", unchecked((int)code), 0), StoreErrors.IsRestart(unchecked((int)code), 0) });
        }

        var feed = typeof(ReleaseFeed);
        for (var i = 0; i < count; i++)
        {
            var path = Path();
            Ask("canonical", path, PathGuard.Canonical(path));
            var pc = new Pc { Paths = [path] };
            if (s.Chance(8)) pc.Links.Add(s.Pick(roots) + "\\App");
            if (s.Chance(8)) pc.Long[@"C:\PROGRA~1"] = Files;
            Ask("refuse", new object[] { path, pc.Links, pc.Long.Count }, new[] { PathGuard.Refuse(path, Places, pc), PathGuard.RefuseInstallFolder(path, Places, pc), PathGuard.RefuseGoneFolder(path, Places, pc), PathGuard.RefuseProgramFile(path, Places, pc), PathGuard.RefuseDataFolder(path, ["app", "superapp"], ["maker"], Places, pc) });

            var text = CommandText();
            var parsed = UninstallCommand.Parse(text, System32, IsFile);
            Ask("command", text, new[] { Said(parsed), UninstallCommand.ProductCode(text), UninstallCommand.ProgramOf(text) });
            var (visible, record) = (parsed ?? new UninstallCommand(s.Pick([@"C:\App\u.exe", System32 + @"\msiexec.exe"]), s.Maybe(() => s.Pick(commandPieces))), new UninstallRecord { Key = s.Pick([@"A\x", @"A\App_is1", @"A\App_IS1"]), QuietUninstallString = s.Chance(5) ? null : CommandText() });
            Ask("quiet", new object?[] { Said(visible), record.Key, record.QuietUninstallString }, Said(UninstallCommand.Quiet(record, visible, System32, IsFile)));

            var (a, b) = (s.Text(), s.Text());
            Ask("ownNames", new[] { a, b }, OwnNames.For(a, b));
            var (v, w) = (s.Chance(3) ? a : s.Pick(companies), s.Chance(3) ? s.Text() + s.Pick([" Inc.", ", LLC", " Ltd", " (x)"]) : s.Pick(companies));
            Ask("vendors", new[] { v, w }, OwnNames.VendorNames(v, w));
            var family = s.Pick(["Microsoft.", "Microsoft.Windows.", "windows.", "MicrosoftWindows.", "Maker."]) + s.Pick(["Photos_8", "DevHome_8", "WindowsStore_8", "UI.Xaml.2.8_8", "VCLibs.140_8", "GamingApp_8", "GamingServices_8", "Client.CBS_c", "WindowsCalculator_8", "NET.Native_8"]);
            Ask("windowsPackage", family, UninstallPlanner.IsWindowsPackage(family));

            var kind = s.Pick(Enum.GetValues<LeftoverKind>());
            var key = s.Pick([User, Machine, Software, @"HKEY_LOCAL_MACHINE\SOFTWARE"]) + s.Pick(["", @"\Uninstall", @"\App Paths", @"\Run", @"\uninstall", @"\Maker"]) + s.Pick(["", @"\", @"\App", @"\Microsoft", @"\App\Sub", @"\NaRa", @"\ ", @"\a]b", "\\a\n", @"\Classes"]);
            var value = s.Chance(2) ? null : s.Pick(["", " ", "App", "a\nb", "a\"b\\c"]);
            Ask("allows", new object?[] { kind.ToString(), key, value }, RegistryGuard.Allows(new Leftover(kind, key, value), Registry));
            Ask("regValue", new object[] { key, a, b, i % 2 == 0 }, RegFile.Value(key, a, b, i % 2 == 0));
            Ask("removal", new object?[] { kind.ToString(), key, value, a }, RegFile.Removal([new(kind, key, value), new(kind, key, a)]));

            long Bytes() => s.Pick(new long[] { 0, 1, 1023, 1024, 2000, (1 << 20) - 1, 1 << 20, 3 << 19, 5L << 28, (1L << 30) - 1, 1L << 30, 1181116006, random.NextInt64(1 << 12), random.NextInt64(1 << 22), random.NextInt64(1L << 32), random.NextInt64(1L << 42) });
            var (total, inBin) = (Bytes(), s.Chance(5) ? (long?)null : Bytes());
            if (s.Chance(4)) inBin = total - random.Next(2000);
            if (inBin > total || inBin < 0) inBin = total;
            Ask("sentence", new object?[] { total, inBin }, new Reclaimed(total, inBin).Sentence);
            string[] measured = [@"C:\A", @"C:\A\B", @"C:\C", @"c:\a\b\d", @"C:\AB"];
            var places = Enumerable.Range(0, random.Next(0, 4)).Select(_ => new MeasuredPlace(s.Pick(measured), s.Chance(9) ? null : random.Next(100), s.Chance(9) ? null : random.Next(100))).ToArray();
            var binned = Enumerable.Range(0, random.Next(0, 4)).Select(_ => new BinnedItem(s.Pick(measured), s.Chance(9) ? null : random.Next(100))).ToArray();
            var reclaimed = Reclaimed.From(places, binned);
            Ask("reclaimed", new object[] { places.Select(p => new object?[] { p.Path, p.Before, p.After }), binned.Select(p => new object?[] { p.Path, p.Bytes }) }, reclaimed is null ? null : new object?[] { reclaimed.Total, reclaimed.InBin });

            var apps = Enumerable.Range(0, random.Next(1, 9)).Select(n => new StoreApp(s.Pick(["A.B", "a.b", "C.D", $"E.{n}"]), s.Chance(3) ? s.Text() : s.Pick(["Discord", "discord", "Better Discord", "MyDiscordBot", "Discord PTB", "Chat"]))).ToArray();
            var typed = s.Chance(3) ? b : s.Pick(["discord", "Discord", "dis", "b"]);
            Ask("ranking", new object[] { apps.Select(x => new[] { x.Id, x.Name }), typed, 5 }, StoreRanking.Order(apps, typed, 5).Select(x => new[] { x.Id, x.Name }));
            var search = s.Chance(2) ? s.Text() : s.Pick(["browser", "متصفح", "واتساب", "ديسكورد", "discrod", "سفثشة", "chat", "video", "ألعاب", "فيديو", "steam", "7z", "pdf", "music", "code"]);
            Ask("shelf", search, StoreSearch.OnShelf(search));
            Ask("forWinget", search, StoreSearch.ForWinget(search));

            var notes = string.Concat(Enumerable.Range(0, random.Next(1, 25)).Select(_ => s.Pick(markdown)));
            Ask("notes", notes, ReleaseNotes.ToText(notes));
            var tag = s.Pick(tags);
            Ask("version", tag, ReleaseFeed.ParseVersion(tag)?.ToString(3));
            var name = s.Pick(["NaRa-Setup-", "nara-setup-", "NEXUS-Setup-", "Nexus-Setup-", "X-"]) + s.Pick(tags).TrimStart('v') + s.Pick([".exe", ".EXE", ".exe.part", ""]);
            Ask("fileVersion", name, (Hidden(feed, "VersionOfFile", name) as Version)?.ToString(3));
            Release(s, tag, notes, Ask, options);
        }

        for (var i = 0; i < count; i++) Whole(s, random, Ask);
        Console.WriteLine($"{count} rounds");
    }

    private static void Release(Samples s, string tag, string notes, Action<string, object?, object?> ask, JsonSerializerOptions options)
    {
        var version = tag.TrimStart('v', 'V').Trim();
        var address = $"https://github.com/NaMohaaa/NEXUS/releases/download/{tag}/NaRa-Setup-{version}.exe";
        object? Odd() => s.Pick(new object?[] { null, 5, -1, 1.5, 1e3, true, "x", "", new object[0], new Dictionary<string, int>(), 99999999999999999999.0 });
        var asset = new Dictionary<string, object?>
        {
            ["name"] = s.Chance(8) ? $"NEXUS-Setup-{version}.exe" : $"NaRa-Setup-{version}.exe", ["size"] = s.Pick(new object[] { 300, 1L, 500L * 1024 * 1024, 500L * 1024 * 1024 + 1 }),
            ["browser_download_url"] = s.Pick([address, address, address, address.Replace("github.com", "GitHub.com"), address.Replace("https", "HTTPS"), address + "?x=1", address + "#x", address.Replace(".com/", ".com:443/"), address.Replace(".com/", ".com:444/"), address.Replace("NEXUS", "nexus"), address.Replace("/v", "/%76"), " " + address, address.Replace("//github", "//me@github")]),
            ["digest"] = s.Pick(["sha256:", "sha256:", "sha256:", "SHA256:", "sha512:", ""]) + (s.Chance(4) ? new string('A', 64) : s.Chance(8) ? new string('g', 64) : new string('a', s.Pick([64, 64, 64, 63, 65]))),
        };
        var root = new Dictionary<string, object?> { ["tag_name"] = tag, ["draft"] = false, ["prerelease"] = false, ["body"] = notes, ["assets"] = s.Chance(6) ? new object?[] { Odd(), asset } : new object[] { asset } };
        if (s.Chance(4)) { var part = s.Chance(2) ? root : asset; var key = s.Pick(part.Keys.ToArray()); if (s.Chance(3)) part.Remove(key); else part[key] = Odd(); }
        var json = JsonSerializer.Serialize(root, options);
        if (s.Chance(15)) json = s.Pick(["[" + json + "]", json + " ", json + "x", json[..^3], "\uFEFF" + json, json.Replace("\"draft\"", "\"Draft\""), json.Replace("{", "{ /* c */"), json.Replace("}]", "},]")]);
        var found = Hidden(typeof(ReleaseFeed), "Parse", new ReadOnlyMemory<byte>(Encoding.UTF8.GetBytes(json)), new Version(1, 1, 0));
        ask("release", json, found is UpdateInfo u ? new object[] { u.Name, u.Notes, u.FileName, u.Address.AbsoluteUri, u.Size, u.Sha256 } : found);
    }

    // ---- Whole PCs ------------------------------------------------------------------------------

    private static void Whole(Samples s, Random random, Action<string, object?, object?> ask)
    {
        string[] names = ["Super App", "Super", "Super App Studio", "Discord", "Tool", "Game", "VLC media player", "Maker", "Office", "7-Zip", "Page", "Tools", "Super App 2.1", "My Super App (x64)", "2048"];
        string?[] makers = ["Maker Inc.", "Maker", "Discord Inc.", "VideoLAN", "Microsoft Corporation", "Igor Pavlov", null, null];
        string[] roots = [Files, Files, Files, Files86, Local + @"\Programs", Local + @"\Programs", Local, Roaming, @"C:\ProgramData", @"D:\Games", @"D:\Stuff", @"D:\SteamLibrary\steamapps\common", "C:", @"E:\X", Me + @"\Documents", Me + @"\Desktop", @"C:\Windows", Files + @"\Common Files", Files + @"\WindowsApps", @"C:\PROGRA~1"];
        string[] inner = ["", "", "", @"\bin", @"\Application", @"\x64", @"\app-1.2.3", @"\2.1", @"\Guest", @"\data"];
        string Folderish(string name) => random.Next(6) switch { 0 => name.Replace(" ", ""), 1 => name + " 2", 2 => name + " x64", 3 => s.Pick(names), _ => name };
        string MakeFolder() => s.Pick(roots) + (s.Chance(3) ? "\\" + s.Pick(["Maker", "Discord Inc", "VideoLAN", "Adobe", "Microsoft"]) : "") + "\\" + Folderish(s.Pick(names));

        var folders = Enumerable.Range(0, random.Next(1, 5)).Select(_ => MakeFolder()).ToArray();
        string Program(string folder) => folder + s.Pick(inner) + "\\" + s.Pick([Folderish(s.Pick(names)), "app", "super", "launcher", "tool", "python", "chrome", "javaw", "unins000", "update"]) + (s.Chance(15) ? s.Pick([".bat", ".docx", ".py"]) : ".exe");
        var programs = folders.SelectMany(f => Enumerable.Range(0, random.Next(1, 4)).Select(_ => Program(f))).ToArray();
        string Spelled(string path) => random.Next(12) switch { 0 => path.ToUpperInvariant(), 1 => path.Replace('\\', '/'), 2 => path + "\\", 3 => "\"" + path + "\"", 4 => path.Replace(Files, @"C:\PROGRA~1"), _ => path };

        var pc = new Pc { Paths = [System32 + @"\msiexec.exe"], Long = { [@"C:\PROGRA~1"] = Files } };
        pc.Paths.AddRange(programs.Where(_ => !s.Chance(6)).Select(p => p.Replace(@"C:\PROGRA~1", Files)));
        for (var n = random.Next(0, 4); n > 0; n--) pc.Paths.Add(s.Pick(folders).Replace(@"C:\PROGRA~1", Files) + s.Pick([@"\Saves\1", @"\data\x", @"\locales\de.pak", @"\a\b\Projects\x", @"\a\b\c\Projects\x", @"\readme.txt", @"\unins000.exe"]));
        for (var n = random.Next(0, 5); n > 0; n--) pc.Paths.Add(s.Pick([Roaming, Local, @"C:\ProgramData", Me + @"\AppData\LocalLow"]) + (s.Chance(2) ? "\\" + s.Pick(["Maker", "discord", "VideoLAN", "Microsoft"]) : "") + "\\" + Folderish(s.Pick(names)) + @"\x");
        for (var n = random.Next(0, 4); n > 0; n--) pc.Keys.Add(Software + (s.Chance(2) ? "\\" + s.Pick(["Maker", "Discord", "VideoLAN", "Microsoft"]) : "") + "\\" + Folderish(s.Pick(names)));
        if (s.Chance(10)) pc.Links.Add(s.Pick(folders));
        if (s.Chance(15)) pc.Real[s.Pick(folders)] = @"D:\Elsewhere";

        string Arguments() => s.Pick(["--app-id=" + WebId, @"C:\Work\script.py", "-jar \"D:\\x\\y.jar\"", "--from-menu", "--launch-product=game --live", "--processStart app.exe", "/x", "script.py"]);
        string Lnk() => @"C:\ProgramData\Menu\" + s.Pick(["a", "b", "c", "d"]) + ".lnk";
        var keys = new[] { "Super App", "SuperApp_is1", Guid, "Discord", "Steam App 440", "page", "Office" }.Select(k => s.Pick([Machine, User]) + @"\Uninstall\" + k).ToArray();
        UninstallRecord MakeRecord()
        {
            var (folder, program) = (s.Pick(folders), s.Pick(programs));
            return new UninstallRecord
            {
                Key = s.Pick(keys), Name = s.Chance(12) ? null : Folderish(s.Pick(names)), Publisher = s.Pick(makers), IsHidden = s.Chance(12), NoRemove = s.Chance(25),
                InstallLocation = random.Next(8) switch { 0 => null, 1 => PathRules.Folder(folder), 2 => PathRules.Folder(program), 3 => s.Pick(["", " ", "%ProgramFiles%", @"C:\", "x", Files, @"X:\Gone\App"]), _ => Spelled(folder) },
                Icon = s.Chance(3) ? null : Spelled(program),
                UninstallString = random.Next(9) switch
                {
                    0 => null, 1 => "MsiExec.exe /I" + Guid, 2 => $"\"{program}\" --uninstall-app-id={WebId}", 3 => "steam://uninstall/440", 4 => $"\"{program}\" --uninstall-product=game",
                    5 => folder + @"\unins000.exe /S", 6 => "\"" + folder + "\\unins000.exe\"", _ => $"\"{program}\" /uninstall",
                },
            };
        }
        var records = Enumerable.Range(0, random.Next(0, 5)).Select(_ => MakeRecord()).DistinctBy(r => r.Key).ToList();
        if (records.Count > 0 && s.Chance(5)) records.Add(records[0] with { Key = records[0].Key + "2", IsHidden = false });

        var number = 0;
        AppEntry MakeEntry()
        {
            var (target, record) = (s.Chance(12) ? null : s.Chance(10) ? Spelled(s.Pick(programs)) : s.Pick(programs), records.Count > 0 ? s.Pick(records) : null);
            var steam = s.Chance(10);
            if (steam) target = null;
            return new AppEntry
            {
                Id = "e" + number++, Name = record?.Name is { Length: > 0 } same && s.Chance(2) ? same : Folderish(s.Pick(names)), Publisher = record is not null && s.Chance(2) ? record.Publisher : s.Pick(makers), Launch = new LaunchSpec(LaunchKind.ShellItem, "x"), TargetPath = target,
                Arguments = s.Chance(4) ? Arguments() : null, Sources = s.Pick([AppSources.StartMenu, AppSources.StartMenu | AppSources.Registry, AppSources.Manual, AppSources.Desktop, AppSources.Manual | AppSources.Desktop]),
                OriginPaths = [.. new[] { s.Chance(4) ? null : Lnk(), record is not null && s.Chance(3) ? record.Key : null }.OfType<string>()], Keys = steam ? ["steam:440"] : s.Chance(30) ? ["steam:x"] : [],
                Kind = s.Chance(10) ? EntryKind.Helper : s.Chance(25) ? EntryKind.SystemTool : steam ? EntryKind.Game : EntryKind.App, InstallLocation = s.Chance(3) ? null : steam && !s.Chance(3) ? @"D:\SteamLibrary\steamapps\common\" + s.Pick(names) : s.Pick(folders),
                PackageFamilyName = s.Chance(25) ? s.Pick(["Maker.App_1", "maker.app_1", "Microsoft.WindowsStore_8"]) : null,
            };
        }
        var facts = new PcFacts
        {
            Entries = [.. Enumerable.Range(0, random.Next(1, 6)).Select(_ => MakeEntry())], Records = records,
            AppPaths = [.. Enumerable.Range(0, random.Next(0, 3)).Select(n => new RegisteredProgram(Machine + $@"\App Paths\{n}.exe", null, Spelled(s.Pick(programs))))],
            RunEntries = [.. Enumerable.Range(0, random.Next(0, 3)).Select(n => new RegisteredProgram(User + @"\Run", s.Pick(["A", "B", "a"]), Spelled(s.Pick(programs))))],
            Shortcuts = [.. Enumerable.Range(0, random.Next(0, 5)).Select(_ => new ShortcutFact(Lnk(), s.Chance(8) ? null : s.Chance(8) ? "steam://rungameid/440" : s.Pick(programs), s.Chance(4) ? Arguments() : null, s.Chance(4) ? Guid : null))],
        };
        // Later, when the uninstaller did some of its work.
        var gone = s.Pick(folders).Replace(@"C:\PROGRA~1", Files);
        var laterPc = new Pc { Paths = [.. pc.Paths.Where(p => s.Chance(8) || !PathRules.IsUnder(p, gone))], Keys = pc.Keys, Links = pc.Links, Long = pc.Long, Real = pc.Real };
        var later = facts with { Records = [.. records.Where(_ => !s.Chance(3))], Shortcuts = [.. facts.Shortcuts.Where(_ => !s.Chance(3))] };

        var (now, then) = (new UninstallPlanner(Places, Registry, pc, System32), new UninstallPlanner(Places, Registry, laterPc, System32));
        object?[] Left(UninstallPlanner planner, UninstallPlan plan, PcFacts at)
        {
            var left = planner.Leftovers(plan, at);
            return [left.Items.Select(i => new object?[] { i.Kind.ToString(), i.Path, i.ValueName, i.Ticked, i.MayHoldUserData, planner.RefuseNow(i, plan) }), left.Notes];
        }
        var answers = facts.Entries.Select(e =>
        {
            var p = now.Plan(e, e.Name, facts);
            return new object?[]
            {
                UninstallPlanner.Offers(e), p.Refusal, p.Program, p.Records.Select(r => r.Key), p.Command is null ? null : new object?[] { p.Command.Target, p.Command.Arguments, p.Command.IsAddress }, p.PackageFamily, p.Folder, p.FolderConfirmed, p.FolderNote,
                new[] { p.IsLoose, p.IsHosted, p.IsWebApp, p.IsGame }, p.Names, p.Vendors, p.Others.Select(o => new object[] { o.Name, o.Paths, o.Names, o.Vendors, o.Origins }), p.Together.Order(StringComparer.Ordinal), p.Namesake,
                Left(now, p, facts), Left(then, p, later), then.IsStillInstalled(p, later.Records),
            };
        }).ToArray();
        var plans = facts.Entries.Select(e => now.Plan(e, e.Name, facts)).ToArray();
        var batches = new[] { false, true }.Select(burn => UninstallBatch.From(plans, burn)).Select(b => new object[] { b.Plans.Select(p => p.Entry.Id), b.Kept.Select(k => new[] { k.Name, k.Why }) }).ToArray();
        ask("pc", new
        {
            pc = pc.Said, facts = Say(facts), laterPaths = laterPc.Paths, later = Say(later),
        }, new object[] { answers, batches });
    }

    private static object Say(PcFacts f) => new
    {
        entries = f.Entries.Select(e => new { id = e.Id, name = e.Name, publisher = e.Publisher, target = e.TargetPath, arguments = e.Arguments, sources = e.Sources.ToString(), origins = e.OriginPaths, keys = e.Keys, kind = e.Kind.ToString(), location = e.InstallLocation, family = e.PackageFamilyName }),
        records = f.Records.Select(r => new object?[] { r.Key, r.Name, r.Publisher, r.InstallLocation, r.Icon, r.UninstallString, r.IsHidden, r.NoRemove }),
        appPaths = f.AppPaths.Select(p => new[] { p.Key, p.ValueName, p.Program }), runEntries = f.RunEntries.Select(p => new[] { p.Key, p.ValueName, p.Program }),
        shortcuts = f.Shortcuts.Select(p => new[] { p.Path, p.Target, p.Arguments, p.ProductCode }),
    };
}
