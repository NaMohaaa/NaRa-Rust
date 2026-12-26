using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using Nexus.Core.Discovery;

/// <summary>Random texts that the patterns of the C# version match, or just miss.</summary>
internal sealed class Samples(Random random)
{
    public static readonly string[] Names =
    [
        "Visual Studio Code", "Discord", "Dead Space 2", "Call of Duty®: Modern Warfare® II", "7-Zip 25.01 (x64)", "Blender 5.1", "Notepad++", "OBS Studio (64bit)", "NVIDIA App™",
        "Mozilla Firefox (x64 ar)", "Foto, версия 1.2", "القرآن الكريم", "الآلة الحاسبة", "Übung (Äd)", "メモ帳", "ﾒﾓ 2.0", "QQ音乐", "한글 메모", "Node.js", "🚀 Rocket League", "İstanbul ısı",
        "RivaTuner Statistics Server 7.3.7", "Microsoft Office", "Logitech G HUB", "Uninstall Tool", "Revo Uninstaller", "Ｆｕｌｌ Ｗｉｄｔｈ 1.2.3", "steam", "x², ﬁne", "Προβολή", "Телеграм", "",
    ];

    private readonly (Func<string> Make, bool Used)[] _patterns = typeof(AppNames).Assembly.GetTypes().Where(t => t.Namespace == "Nexus.Core.Discovery")
        .SelectMany(t => t.GetMethods(BindingFlags.NonPublic | BindingFlags.Static | BindingFlags.Public))
        .Select(m => m.GetCustomAttribute<GeneratedRegexAttribute>()).OfType<GeneratedRegexAttribute>().OrderBy(p => p.Pattern, StringComparer.Ordinal)
        .Select(p => (new Reader(p.Pattern, p.Options.HasFlag(RegexOptions.IgnorePatternWhitespace), random).All(), true)).ToArray();

    public int Patterns => _patterns.Length;

    public T Pick<T>(IReadOnlyList<T> from) => from[random.Next(from.Count)];
    public bool Chance(int oneIn) => random.Next(oneIn) == 0;
    public T? Maybe<T>(Func<T> make) where T : class => Chance(2) ? make() : null;

    public string Text()
    {
        var text = random.Next(8) switch
        {
            0 => Pick(Names),
            1 => Sample() + Sample(),
            2 or 3 => Pick(Names) + Pick(Between) + Sample(),
            4 => Sample() + Pick(Between) + Pick(Names),
            5 => Pick(Names) + Pick(Between) + Sample() + Pick(Between) + Sample(),
            _ => Sample(),
        };
        return Whole(Chance(3) ? Damage(text) : text);
    }

    private static readonly string[] Between = [" ", " ", " ", "", "-", " - ", "_", ", ", "  "];

    private string Sample() => Pick(_patterns).Make();

    private string Damage(string text)
    {
        var typed = new StringBuilder(text);
        for (var n = random.Next(1, 3); n > 0 && typed.Length > 0; n--)
        {
            var at = random.Next(typed.Length);
            switch (random.Next(4))
            {
                case 0: typed.Remove(at, 1); break;
                case 1: typed.Insert(at, Pick(Between)); break;
                case 2: typed[at] = char.IsUpper(typed[at]) ? char.ToLowerInvariant(typed[at]) : char.ToUpperInvariant(typed[at]); break;
                default: typed.Insert(at, Pick("a1.-_ ()/\\\"xZ™é".ToCharArray())); break;
            }
        }
        return typed.ToString();
    }

    /// <summary>Half a character cannot be written to a file, and Rust has no such text.</summary>
    public static string Whole(string text) => string.Concat(text.EnumerateRunes().Where(r => r != Rune.ReplacementChar));

    private static readonly string[] Roots = ["C:", "C:", "C:", "c:", "D:", "G:", @"\\Server\Share", ""];
    private static readonly string[] Folders =
    [
        "Program Files", "Program Files", "Program Files (x86)", "ProgramData", "Windows", "System32", "SysWOW64", "Users", "me", "AppData", "Local", "Roaming", "Programs", "Temp", "Desktop",
        "OneDrive - Firma", "Documents", "Games", "steamapps", "common", "SteamLibrary", "XboxGames", "Epic Games", "Launcher", "UE_5.6", "GOG Galaxy", "scoop", "apps", "Microsoft", "WindowsApps", "Vendor", "Product",
        "Mozilla Firefox", "Logitech G HUB", "bin", "x64", "app-1.0.9001", "10.0", "v2.1", "6a0c9611291d45bb9226980209917c3d", "Package Cache", "{1}", "..", ".", "Straße", "مجلد", "Tool",
    ];
    private static readonly string[] Files =
    [
        "Discord.exe", "Update.exe", "steam.exe", "firefox.exe", "chrome.exe", "chrome_proxy.exe", "msedge_proxy.exe", "cmd.exe", "powershell.exe", "notepad.exe", "explorer.exe", "msiexec.exe", "rundll32.exe",
        "setup.exe", "unins000.exe", "uninstall.exe", "Tool.exe", "tool64.exe", "lghub_agent.exe", "app.exe", "readme.txt", "help.chm", "site.url", "services.msc", "regedit.exe", "x.lnk", "run.bat", "Agent.exe", ".exe", "noext",
    ];

    public string FilePath()
    {
        var parts = new List<string> { Pick(Roots) };
        if (Chance(3)) parts.AddRange(["Users", "me", "AppData", Pick(["Local", "Roaming"])]);
        for (var n = random.Next(5); n > 0; n--) parts.Add(Pick(Folders));
        parts.Add(Chance(4) ? Text().Replace("\"", "") + ".exe" : Pick(Files));
        var text = string.Join(Chance(12) ? "/" : Chance(30) ? @"\\" : @"\", parts);
        return Whole(random.Next(24) switch { 0 => "\"" + text + "\"", 1 => text + "\\", 2 => text.ToUpperInvariant(), 3 => " " + text, _ => text });
    }

    public string Target() => random.Next(12) switch
    {
        0 => Pick(["steam://rungameid/381210", "steam://run/1", "battlenet://game/auks", "https://example.com/", "com.epicgames.launcher://apps/abc?action=launch", "ms-settings:about", "shell:x", "file:///c:/x", "HTTP://X", "x:y"]),
        1 => Pick(["::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}", "::{26EE0668-A00A-44D7-9371-BEB064C98683}", "Microsoft.AutoGenerated.{1}", "A_b!C", " "]),
        2 => Text(),
        _ => FilePath(),
    };

    public string Arguments() => random.Next(5) switch
    {
        0 => Text(),
        1 => $"\"{FilePath()}\"",
        2 => Pick(["/k ", "/c ", "", "-x "]) + FilePath() + " " + Text(),
        3 => Pick(["--processStart Discord.exe", "--processStart \"Mail.exe\"", "-applaunch 381210", "https://example.com", "/x {1}", "--uninstall", "--app-id=" + new string('a', 32), "--app-id=" + new string('b', 32), "\"\" a \"\" b", "shell:AppsFolder\\x"]),
        _ => string.Join(' ', Enumerable.Range(0, random.Next(1, 4)).Select(_ => Pick(["--profile-directory=Default", "--profile-directory=\"Profile 2\"", "/prefetch:1", "--source-shortcut-location=desktop", "-silent", "\"a b\"", "--app-id=" + new string('a', 32), "--processStart", "Discord.exe"]))),
    };

    /// <summary>Reads as much of the pattern language as the C# version uses.</summary>
    private sealed class Reader(string pattern, bool skipsSpace, Random random)
    {
        private const string Alphabet = "abcdefxyzABCXYZ0123456789 -_.,()'\\/:äñيж字";
        private int _at;

        public Func<string> All()
        {
            var all = Choice();
            return _at == pattern.Length ? all : throw new FormatException($"{pattern} at {_at}");
        }

        private bool Take(string text)
        {
            if (string.CompareOrdinal(pattern, _at, text, 0, text.Length) != 0) return false;
            _at += text.Length;
            return true;
        }

        private Func<string> Choice()
        {
            var ways = new List<Func<string>>();
            do ways.Add(Sequence()); while (Take("|"));
            return () => ways[random.Next(ways.Count)]();
        }

        private Func<string> Sequence()
        {
            var parts = new List<Func<string>>();
            while (_at < pattern.Length && pattern[_at] is not ('|' or ')'))
            {
                if (skipsSpace && char.IsWhiteSpace(pattern[_at])) { _at++; continue; }
                parts.Add(Repeated(Atom()));
            }
            return () => string.Concat(parts.Select(p => p()));
        }

        private Func<string> Repeated(Func<string> atom)
        {
            var (least, most) = (1, 1);
            if (Take("?")) least = 0;
            else if (Take("*")) (least, most) = (0, 3);
            else if (Take("+")) most = 3;
            else if (_at < pattern.Length && pattern[_at] == '{')
            {
                var end = pattern.IndexOf('}', _at);
                var numbers = pattern[(_at + 1)..end].Split(',');
                least = int.Parse(numbers[0]);
                most = numbers.Length == 1 ? least : numbers[1].Length == 0 ? least + 2 : int.Parse(numbers[1]);
                _at = end + 1;
            }
            else return atom;
            return () => string.Concat(Enumerable.Range(0, random.Next(least, most + 1)).Select(_ => atom()));
        }

        private Func<string> Atom()
        {
            if (Take("(?:")) return Group();
            foreach (var look in new[] { "(?<=", "(?<!", "(?=", "(?!" })
                if (Take(look)) { Group(); return () => ""; }
            if (Take("(")) return Group();
            if (Take("[")) return Class();
            var c = pattern[_at++];
            if (c is '^' or '$') return () => "";
            if (c == '.') return () => Any(_ => true);
            if (c != '\\') return () => c.ToString();
            var escaped = pattern[_at++];
            if (escaped == 'b') return () => "";
            var set = Set(escaped);
            return set is null ? () => escaped.ToString() : () => Any(set);
        }

        private Func<string> Group()
        {
            var inside = Choice();
            return Take(")") ? inside : throw new FormatException(pattern);
        }

        private string Any(Func<char, bool> fits)
        {
            var fitting = Alphabet.Where(fits).ToArray();
            return fitting.Length == 0 ? "" : fitting[random.Next(fitting.Length)].ToString();
        }

        private static Func<char, bool>? Set(char escaped) => escaped switch
        {
            's' => char.IsWhiteSpace,
            'S' => c => !char.IsWhiteSpace(c),
            'd' => char.IsDigit,
            'w' => c => char.IsLetterOrDigit(c) || c == '_',
            'W' => c => !char.IsLetterOrDigit(c) && c != '_',
            _ => null,
        };

        private Func<string> Class()
        {
            var not = Take("^");
            var (singles, sets) = (new List<char>(), new List<Func<char, bool>>());
            while (!Take("]"))
            {
                var c = pattern[_at++];
                if (c == '\\')
                {
                    c = pattern[_at++];
                    if (Set(c) is { } set) { sets.Add(set); continue; }
                }
                if (_at + 1 < pattern.Length && pattern[_at] == '-' && pattern[_at + 1] != ']')
                {
                    var last = pattern[_at + 1];
                    _at += 2;
                    for (var x = c; x <= last; x++) singles.Add(x);
                }
                else singles.Add(c);
            }
            if (not) return () => Any(c => !singles.Contains(c) && !sets.Exists(s => s(c)));
            return () => singles.Count > 0 && (sets.Count == 0 || random.Next(2) == 0) ? singles[random.Next(singles.Count)].ToString() : Any(c => sets.Exists(s => s(c)));
        }
    }
}
