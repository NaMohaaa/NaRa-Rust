using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using Nexus.Core.Categorization;
using Nexus.Core.Discovery;
using Nexus.Core.Model;
using Nexus.Core.Storage;

/// <summary>What becomes of the findings of whole PCs: merge &lt;file&gt; &lt;seed&gt; &lt;PCs&gt; [scan-cache.json]. With a scan of a real PC, parts of it are mixed in.</summary>
internal static class Merging
{
    private sealed class FakePaths(HashSet<string> missing, HashSet<string> away) : IPathProbe
    {
        public PathState Check(string path) => missing.Contains(path) ? PathState.Missing : away.Contains(path) ? PathState.Away : PathState.Exists;
    }

    public static void Record(string[] args)
    {
        var (random, count) = (new Random(int.Parse(args[1])), int.Parse(args[2]));
        var s = new Samples(random);
        var json = new NexusJson(new JsonSerializerOptions(NexusJson.Default.Options) { WriteIndented = false, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping });
        var real = args.Length > 3 ? JsonSerializer.Deserialize(File.ReadAllText(args[3]), NexusJson.Default.ScanCache)!.Snapshots.SelectMany(x => x.Candidates).ToArray() : [];
        using var output = new StreamWriter(args[0], false, new UTF8Encoding(false)) { NewLine = "\n" };
        var start = new DateTimeOffset(2026, 1, 2, 3, 4, 5, TimeSpan.Zero);
        var (merges, found) = (0, 0);

        for (var pc = 0; pc < count; pc++)
        {
            // A few products that share vendors, folders and names, so that a lot of it looks alike.
            string[] vendors = [s.Pick(["Vendor", "Mozilla", "Microsoft", "Google"]), s.Pick(["Vendor", "Valve", "شركة"])];
            string[] bases = [.. Enumerable.Range(0, random.Next(1, 5)).Select(_ => Samples.Whole(s.Pick(["Tool", "Firefox", "Cheat Engine", "Discord", "Blender", "LGHUB", "Office", "حاسبة", s.Text()])).Replace("\"", "").Replace("\\", "").Replace("/", "").Replace(":", ""))];
            string Name() => s.Pick(bases) + s.Pick(["", "", "", "", " 5.0", " 5.1", " (64-bit)", " (32-bit)", " 7.3.3.0", " - Shortcut", " Help", " Deluxe", " x64"]);
            string Dir() => s.Pick([@"C:\Program Files\", @"C:\Program Files (x86)\", @"D:\", @"C:\Users\me\AppData\Local\", @"D:\Tools\"]) + s.Pick(["", vendors[0] + "\\"]) + s.Pick(bases) + s.Pick(["", "", @"\bin", @"\1.0.0", @"\app-2.0.1", @"\x64"]);
            string Exe() => s.Chance(12) ? s.FilePath() : s.Chance(10) ? @"C:\Windows\System32\" + s.Pick(["cmd.exe", "charmap.exe"]) : Dir() + "\\" + s.Pick([s.Pick(bases) + ".exe", s.Pick(bases) + ".exe", "Update.exe", "launcher.exe", "uninst.exe", "chrome_proxy.exe", "steam.exe"]);
            string Uri() => s.Pick(["steam://rungameid/", "steam://run/", "battlenet://game/", "com.epicgames.launcher://apps/"]) + random.Next(3) + s.Pick(["", "", "?action=launch"]);
            string Aumid() => s.Pick(bases).Replace(" ", "") + s.Pick(["_x!App", "_x!App", "", ".Sample"]);
            var exes = Enumerable.Range(0, random.Next(1, 7)).Select(_ => Exe()).ToArray();
            string Program() => s.Chance(8) ? s.Pick(exes).ToUpperInvariant() : s.Pick(exes);
            var origins = 0;

            AppCandidate One()
            {
                var source = s.Pick([AppSources.StartMenu, AppSources.StartMenu, AppSources.StartMenu, AppSources.Desktop, AppSources.Desktop, AppSources.AppsFolder, AppSources.AppsFolder, AppSources.Registry, AppSources.Registry, AppSources.Registry, AppSources.AppPaths, AppSources.ProgramFolders, AppSources.ProgramFolders, AppSources.Games, AppSources.Manual]);
                var (name, target, n) = (Name(), Program(), origins++);
                var arguments = s.Chance(5) ? s.Chance(4) ? s.Arguments() : s.Pick(["--processStart Discord.exe", "/all", "-applaunch 1", "--app-id=" + new string('a', 32), "--app-id=" + new string('b', 32), "--source-shortcut-location=desktop"]) : null;
                var c = new AppCandidate
                {
                    Source = source, Name = name, TargetPath = target, Arguments = arguments, WorkingDirectory = s.Chance(4) ? Dir() : null,
                    Publisher = s.Maybe(() => s.Pick(vendors) + s.Pick(["", " Corporation", ", Inc."])), Version = s.Maybe(() => s.Pick(["5.0.1", "5.1", "2"])), Description = s.Chance(3) ? s.Pick([name, s.Pick(bases), "A music player"]) : null,
                    InstalledAt = s.Chance(3) ? start.AddDays(-random.Next(40)).ToOffset(TimeSpan.FromHours(random.Next(-3, 4))) : null, IconPath = s.Chance(3) ? target : null, IconIndex = random.Next(3) - 1,
                    Kind = s.Chance(12) ? s.Pick([EntryKind.WebLink, EntryKind.Uninstaller, EntryKind.Helper, EntryKind.SystemTool, EntryKind.Game]) : EntryKind.App,
                };
                var file = new LaunchSpec(LaunchKind.ShellItem, target);
                switch (source)
                {
                    case AppSources.StartMenu:
                    case AppSources.Desktop:
                        if (source == AppSources.Desktop && s.Chance(4)) return c with { OriginPath = target, Launch = file };
                        var link = (source == AppSources.Desktop ? @"C:\Users\me\Desktop\" : @"C:\Start\") + s.Pick(["", n + "\\"]) + name + ".lnk";
                        return c with { OriginPath = link, Launch = new LaunchSpec(LaunchKind.ShellItem, link), TargetPath = s.Chance(6) ? Uri() : target, Aumid = s.Chance(5) ? Aumid() : null };
                    case AppSources.AppsFolder:
                        if (s.Chance(2)) return c with { TargetPath = s.Chance(3) ? null : target, Launch = new LaunchSpec(LaunchKind.AppsFolder, s.Chance(6) ? Uri() : target), Aumid = s.Maybe(Aumid) };
                        var aumid = Aumid();
                        return c with { TargetPath = null, Arguments = null, Aumid = aumid, PackageFamilyName = aumid.Split('!')[0], Launch = new LaunchSpec(LaunchKind.AppsFolder, aumid) };
                    case AppSources.Registry:
                        var creates = s.Chance(3);
                        return c with { OriginPath = $@"HKEY_LOCAL_MACHINE\Uninstall\{n}", TargetPath = s.Chance(4) && !creates ? null : target, EnrichOnly = !creates, Launch = creates ? file : null, Kind = EntryKind.App,
                            InstallLocation = s.Chance(2) ? s.Chance(4) ? s.Pick([@"C:\Program Files", @"D:\", ""]) : PathRules.Folder(target) : null, UninstallKey = s.Chance(4) ? IdentityKeys.ExeKeys(Program(), arguments).First() : null };
                    case AppSources.AppPaths: return c with { OriginPath = $@"HKEY_LOCAL_MACHINE\App Paths\{n}\{PathRules.FileName(target)}", Launch = file, Arguments = null };
                    case AppSources.ProgramFolders: return c with { OriginPath = target, Launch = file, Arguments = null, InstallLocation = s.Maybe(() => PathRules.InstallRoot(target) ?? Dir()) };
                    case AppSources.Games: return c with { Kind = EntryKind.Game, TargetPath = null, Arguments = null, OriginPath = $@"C:\Steam\{n}.acf", InstallLocation = Dir(), Launch = new LaunchSpec(LaunchKind.Uri, Uri()) };
                    default:
                        // Places whose name .NET sees in its own way: whole shares, long and relative paths.
                        if (s.Chance(4)) target = s.Pick([@"\\nas\games", "//nas/games", @"\\nas\games\", @"\\nas\games\tool.exe", @"\\nas", @"\\?\C:\Tools\tool.exe", @"\\?\C:", @"\\?\UNC\nas\games", @"\??\UNC\nas\games", @"\\.\UNC\nas\games\x.y.exe", "C:tool.exe", @"\games", "games"]);
                        file = new LaunchSpec(LaunchKind.ShellItem, target);
                        return c with { Name = s.Chance(3) ? PathRules.FileStem(target) : name, TargetPath = target, OriginPath = "manual:" + n, Launch = file, Kind = EntryKind.App };
                }
            }

            List<AppCandidate> all = [.. Enumerable.Range(0, random.Next(2, 22)).Select(_ => One())];
            if (real.Length > 0)
            {
                var from = random.Next(real.Length);
                all = [.. s.Chance(4) ? real : real.Where(_ => s.Chance(4)), .. all.Where(_ => s.Chance(3))];
            }
            var previous = Catalog.Empty;
            for (var scan = 0; scan < 3; scan++)
            {
                // Between two scans something is installed, updated or removed.
                if (scan > 0)
                {
                    all = [.. all.Where(_ => !s.Chance(8)), One()];
                    if (s.Chance(2)) all = all.ConvertAll(c => s.Chance(4) ? c with { TargetPath = c.TargetPath?.Replace("1.0.0", "1.1.0").Replace("5.0", "5.1"), Version = "9" } : c);
                    var shuffled = all.ToArray();
                    random.Shuffle(shuffled);
                    all = [.. shuffled];
                }
                // Findings that are equal in all the merger sorts by come out in any order, and no PC has them.
                all = [.. all.DistinctBy(c => (c.Source, c.PackageFamilyName is null, c.OriginPath, c.Launch?.Target, IdentityKeys.FilePath(c) is { } f ? PathRules.Normalize(f) : null, c.Arguments, c.Name))];
                var places = all.SelectMany(c => new[] { c.TargetPath, c.Launch?.Target, c.InstallLocation }).OfType<string>().Distinct().ToArray();
                HashSet<string> Some(int oneIn) => [.. places.Where(_ => s.Chance(oneIn))];
                var (missing, away, now) = (s.Chance(3) ? Some(6) : [], s.Chance(3) ? Some(8) : [], start.AddDays(scan));
                string[] extra = s.Chance(4) ? [@"D:\Tools"] : [];
                var entries = CatalogMerger.Merge(all, previous, new MergeContext { Now = now, ExtraFolders = extra, Paths = new FakePaths(missing, away), Categorizer = new RuleBasedCategorizer() });
                var result = new Catalog { LastScan = now, Entries = entries };

                var candidates = JsonSerializer.Serialize(new ScanCache { Snapshots = [new SourceSnapshot(AppSources.All, null, all)] }, json.ScanCache);
                output.WriteLine($"{JsonSerializer.Serialize(new { missing, away, extra })}\t{candidates}\t{JsonSerializer.Serialize(previous, json.Catalog)}\t{JsonSerializer.Serialize(result, json.Catalog)}");
                (previous, merges, found) = (result, merges + 1, found + entries.Count);
            }
        }
        Console.WriteLine($"{count} PCs, {merges} merges, {found} apps");
    }
}
