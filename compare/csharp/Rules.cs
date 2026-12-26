using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using Nexus.Core.Categorization;
using Nexus.Core.Discovery;
using Nexus.Core.Model;

/// <summary>What the single rules answer: rules &lt;file&gt; &lt;seed&gt; &lt;count&gt;. One line per question: its name, what was asked, the answer.</summary>
internal static class Rules
{
    public static void Record(string[] args)
    {
        var (random, count) = (new Random(int.Parse(args[1])), int.Parse(args[2]));
        var s = new Samples(random);
        using var output = new StreamWriter(args[0], false, new UTF8Encoding(false)) { NewLine = "\n" };
        var options = new JsonSerializerOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        void Ask(string rule, object?[] asked, object? answer) => output.WriteLine(JsonSerializer.Serialize(new object?[] { rule, asked, answer }, options));

        string[] versions = ["5.0", "5.1", "10.0", "10.0.1", "05.0", "1", "", "1.02"];
        string[] publishers = ["Mozilla", "Mozilla Corporation", "The Foo Company", "foo", "www.foo.com", "CN=x", "\"Quoted\"", "  ", "Todo: x", new string('x', 101), "Größe AG", "GRÖSSE", "شركة", "{12345678-aaaa}"];
        ExeFacts Exe()
        {
            var names = new[] { "Tool", "Tool Suite", "Unrelated", "Microsoft Office", "Microsoft Excel", "RivaTuner Statistics Server" };
            string Say() => s.Chance(4) ? s.Text() : s.Pick(names);
            return new ExeFacts
            {
                Path = s.Chance(3) ? s.FilePath() : @"C:\X\" + s.Pick(["Tool", "tool64", "ToolBox", "RTSS", "excel", "app", "Big Tool", "main", "tl", "7zFM"]) + ".exe", Size = random.Next(5),
                IsGui = !s.Chance(6), HasIcon = !s.Chance(3), ProductName = s.Maybe(Say), FileDescription = s.Maybe(Say), CompanyName = s.Maybe(() => s.Pick(publishers)),
            };
        }
        object[] Say(ExeFacts e) => [e.Path, e.Size, e.IsGui, e.HasIcon, e.ProductName!, e.FileDescription!, e.CompanyName!];
        string Folder() => s.Pick(["Tool", "Tool", "bin", "RivaTuner Statistics Server", "Microsoft Office", "My Tool 2.0", "x64", "Größe", s.Text()]);

        for (var i = 0; i < count; i++)
        {
            var (a, b) = (s.Text(), s.Text());
            Ask("strip", [a], AppNames.StripDecorations(a));
            Ask("clean", [a], AppNames.Clean(a));
            Ask("cleanAll", [a], AppNames.Clean(a, allVersions: true));
            var key = AppNames.Key(a);
            Ask("key", [a], new[] { key.Base, key.Version, key.Architecture });
            Ask("fold", [a], AppNames.Fold(a));
            var initials = string.Concat(b.Split(' ', StringSplitOptions.RemoveEmptyEntries).Select(w => w[0]));
            Ask("acronym", [Samples.Whole(initials), b], AppNames.IsAcronym(Samples.Whole(initials), b));
            var (v, w) = (s.Maybe(() => s.Pick(versions)), s.Maybe(() => s.Pick(versions)));
            Ask("conflict", [v, w], AppNames.VersionsConflict(v, w));

            var (p, q) = (s.FilePath(), s.Chance(2) ? s.FilePath() : null);
            q ??= PathRules.Folder(p) ?? p;
            Ask("normalize", [p], PathRules.Normalize(p));
            Ask("under", [p, q], PathRules.IsUnder(p, q));
            Ask("windows", [p], PathRules.IsWindowsPath(p));
            Ask("root", [p], PathRules.InstallRoot(p));
            Ask("product", [p], PathRules.ProductFolder(p));
            Ask("versioned", [p], PathRules.IsVersioned(p));

            var (x, y) = (s.Chance(2) ? s.Pick(publishers) : a, s.Pick(publishers));
            Ask("publisher", [x], Publishers.Clean(x));
            Ask("samePublisher", [x, y], Publishers.Same(x, y));
            var arguments = s.Maybe(s.Arguments);
            Ask("arguments", [arguments, "Discord.exe"], IdentityKeys.MeaningfulArguments(arguments, "Discord.exe"));
            Ask("exeKeys", [p, arguments], IdentityKeys.ExeKeys(p, arguments).ToArray());

            var (target, aumid, isFolder) = (s.Maybe(s.Target), s.Chance(5) ? s.Pick(["Microsoft.Windows.Explorer", "MicrosoftWindows.Client.CBS_x!y", "A_b!C", ""]) : null, s.Chance(20));
            foreach (var name in new[] { a, b })
            {
                var kind = EntryClassifier.Classify(new ClassifierInput(name, target, arguments, aumid, isFolder));
                Ask("classify", [name, target, arguments, aumid, isFolder], new[] { kind.Kind.ToString(), kind.Reason });
            }
            var file = s.Chance(2) ? a + ".exe" : PathRules.FileName(p);
            Ask("neverAnApp", [file], ExeRules.IsNeverAnApp(file));

            var (exe, folder) = (Exe(), Folder());
            Ask("score", [Say(exe), new[] { folder, "Tool" }], ExeRules.Score(exe, [folder, "Tool"]));
            Ask("displayName", [Say(exe), folder], ExeRules.DisplayName(exe, folder));
            var programs = Enumerable.Range(0, random.Next(1, 7)).Select(_ => Exe()).DistinctBy(e => PathRules.Normalize(e.Path)).ToArray();
            var (threshold, needName) = (s.Pick([0.0, 6, 8]), s.Chance(3));
            var best = ExeRules.PickBest(programs.Select(e => new ProgramFile(e.Path, e.Size, [folder])), path => programs.First(e => e.Path == path), threshold, needName);
            Ask("best", [programs.Select(Say).ToArray(), folder, threshold, needName], best?.Path);

            Ask("shortId", [a], Digest.ShortId(a));
            Ask("digest", [a, i], new Digest().Add(a).Add((string?)null).Add(i).Finish());

            string[] tokens = ["\"AppState\"", "\"appid\" \"381210\"", "\"appid\" \"431960\"", $"\"name\" \"{a.Replace("\\", "").Replace("\"", "")}\"", "\"installdir\" \"X\"", "\"StateFlags\" \"4\"", "\"StateFlags\" \"1026\"", "{", "{", "}", "// note\n", "\"x", "\\", "libraryfolders", "\"path\" \"C:\\\\A\"", "\"1\" \"D:\\\\B\"", "\"2\"", "\uFEFF"];
            var vdf = s.Chance(2)
                ? string.Join(s.Pick([" ", "\n", "\t"]), Enumerable.Range(0, random.Next(3, 14)).Select(_ => s.Pick(tokens)))
                : $"\"appstate\" {{ {tokens[random.Next(1, 3)]} {tokens[3]} {tokens[4]} {tokens[random.Next(5, 7)]} }}";
            var steam = GameManifests.Steam(vdf);
            Ask("steam", [vdf], steam is null ? null : new[] { steam.Id, steam.Name, steam.InstallFolder, steam.LaunchUri, steam.Kind.ToString() });
            string Library(int n) => s.Pick([$"\"{n}\" {{ \"path\" \"C:\\\\A{n}\" \"apps\" {{ \"1\" \"2\" }} }}", $"\"{n}\" \"D:\\\\B{n}\"", $"\"{n}\" {{ \"Path\" \"{s.Pick(["", "c:\\\\a1", "E:/x"])}\" }}"]);
            var libraries = "\"LibraryFolders\" { " + (s.Chance(2) ? vdf : string.Join(' ', Enumerable.Range(0, random.Next(1, 5)).Select(Library)) + s.Pick([" }", "", " } }"]));
            Ask("libraries", [libraries], GameManifests.SteamLibraries(libraries).ToArray());
            var item = new Dictionary<string, object?> { ["AppName"] = "Eel", ["DisplayName"] = a, ["InstallLocation"] = "D:/Epic/Kena", ["LaunchExecutable"] = "Kena/Kena.exe", ["CatalogNamespace"] = "ns", ["CatalogItemId"] = "cat", ["MainGameAppName"] = "Eel", ["AppCategories"] = s.Chance(6) ? new object?[] { s.Pick(new object?[] { 1, null, true, "" }) } : new object[] { "public", s.Pick(["games", "Games", "engines", "addons"]) } };
            if (s.Chance(2)) item.Remove(s.Pick(item.Keys.ToArray()));
            if (s.Chance(6)) item[s.Pick(["MainGameAppName", "bIsIncompleteInstall"])] = s.Pick(new object[] { "Other", true, false, 1 });
            var epicJson = JsonSerializer.Serialize(item, options);
            var epic = GameManifests.Epic(epicJson);
            Ask("epic", [epicJson], epic is null ? null : new[] { epic.Id, epic.Name, epic.InstallFolder, epic.LaunchUri, epic.Kind.ToString(), epic.Executable });
        }

        // Every single category rule as a name, then some of them as each of the things they could be about.
        var categorizer = new RuleBasedCategorizer();
        var table = (IEnumerable<(string Category, string Rules)>)typeof(RuleBasedCategorizer).Assembly.GetType("Nexus.Core.Categorization.CategoryRules")!.GetField("All")!.GetValue(null)!;
        var values = table.SelectMany(t => t.Rules.Split('\n')).Where(l => l.Contains(':')).SelectMany(l => l[(l.IndexOf(':') + 1)..].Split(", ")).Select(v => v.Trim().TrimEnd('*')).Where(v => v.Length > 0).ToArray();
        void AskName(string name) => Ask("category", [name, null, "ShellItem", "x", null, null, null, null, null, null, "App"], categorizer.Categorize(new AppEntry { Id = "x", Name = name, Launch = new LaunchSpec(LaunchKind.ShellItem, "x") }));
        foreach (var value in values) AskName(value);
        for (var i = 0; i < count; i++)
        {
            var value = s.Pick(values);
            string Phrase() => random.Next(6) switch { 0 => s.Text(), 1 => s.Pick(values), 2 => value + " " + s.Pick(["2025", "x64", "(User)", "pro", "for Windows", "v2", "Studio"]), 3 => s.Pick(["Microsoft ", "My ", "The "]) + value, 4 => value + s.Pick(values), _ => value };
            string Path() => random.Next(4) switch { 0 => $@"C:\Program Files\{value}\x.exe", 1 => $@"C:\Program Files\X\{value}.exe", 2 => $@"C:\Users\{value}\x\{s.Pick(values)}.exe", _ => s.FilePath() };
            var target = s.Maybe(Path);
            var entry = new AppEntry
            {
                Id = "x", Name = Phrase(), TargetPath = target, Launch = new LaunchSpec(s.Pick([LaunchKind.ShellItem, LaunchKind.AppsFolder, LaunchKind.Uri]), target ?? s.Target()), Arguments = s.Maybe(s.Arguments),
                Aumid = s.Maybe(() => s.Chance(2) ? value + "_x!App" : s.Target()), PackageFamilyName = s.Chance(4) ? value + "_8wekyb3d8bbwe" : null, Publisher = s.Maybe(Phrase), InstallLocation = s.Maybe(() => PathRules.Folder(Path()) ?? ""),
                Description = s.Maybe(Phrase), Kind = s.Chance(30) ? EntryKind.SystemTool : EntryKind.App,
            };
            Ask("category", [entry.Name, entry.TargetPath, entry.Launch.Kind.ToString(), entry.Launch.Target, entry.Arguments, entry.Aumid, entry.PackageFamilyName, entry.Publisher, entry.InstallLocation, entry.Description, entry.Kind.ToString()], categorizer.Categorize(entry));
        }
        Console.WriteLine($"{count} rounds, {s.Patterns} patterns, {values.Length} category rules");
    }
}
