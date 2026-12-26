using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using Nexus.Core;
using Nexus.Core.Search;

/// <summary>What the search answers: search &lt;file&gt; &lt;seed&gt; &lt;libraries&gt; [names.txt]</summary>
internal static class Search
{
    public static void Record(string[] args)
    {
        var (file, random, libraries) = (args[0], new Random(int.Parse(args[1])), int.Parse(args[2]));
        string[] names =
        [
            "Visual Studio Code", "Visual Studio 2022", "Discord", "Dead by Daylight", "Dead Space", "Call of Duty: Black Ops 6", "Call of Duty®: Modern Warfare® II",
            "Spotify", "Steam", "SteelSeries GG", "OBS Studio (64bit)", "Google Chrome", "Microsoft Edge", "Adobe Photoshop 2025", "DaVinciResolve", "7-Zip File Manager",
            "PotPlayer 64 bit", "Battle.net", "Notepad++", "OneNote", "Tom Clancy's Rainbow Six® Siege", "WhatsApp", "NVIDIA App", "GitHub Desktop", "Team Fortress 2",
            "Pokémon TCG Live", "القرآن الكريم", "مُذكّرة أحمد", "الآلة الحاسبة", "مكتبة", "لوحة التحكم", "Телеграм", "Відео", "Λογισμικό", "מחשבון", "メモ帳", "ﾒﾓ", "お絵描き",
            "QQ音乐", "网易云音乐", "Große Straße", "Æon Flux", "Übung (Äd)", "Łódź Ðoðo Þor", "Ｆｕｌｌ Ｗｉｄｔｈ", "ﬁne ﬂow", "٣ أرقام", "🚀 Rocket League", "C# Studio — Pro/Lite", "İstanbul ısı",
            "ﷺ", "Ⅷ Final", "x²", "한글 메모", "ไทย แอป", "हिन्दी", "Node.js", "obs64", "GTA V", "Windows 11", "A/B", "O'Reilly", "ΟΔΟΣ", "I ❤ NY", "a\u200Fb\u00A0c",
        ];
        if (args.Length > 3) names = File.ReadAllLines(args[3]);
        string[] publishers = ["Microsoft Corporation", "Valve", "Adobe Inc.", "شركة", "Sony", "NVIDIA Corporation"];
        string[] categories = ["Games", "Internet", "Productivity", "ألعاب"];
        string[] keywords = ["browser", "متصفح", "music", "ms word", "video player", "chrome", "unzip", "صور"];
        const string letters = "abcdeéISTZ'- .:+#(/19٣شلاأُةىйіσςבﬁ音メ🚀ß";

        T Pick<T>(IReadOnlyList<T> from) => from[random.Next(from.Count)];
        var runes = letters.EnumerateRunes().Select(r => r.ToString()).ToArray();
        string Noise(int max) => string.Concat(Enumerable.Range(0, random.Next(1, max)).Select(_ => Pick(runes)));
        string Name() => random.Next(5) switch { 0 => Noise(20), 1 => Pick(names) + " " + Pick(names), _ => Pick(names) };
        var toLatin = typeof(SearchEngine).Assembly.GetType("Nexus.Core.Search.KeyboardLayout")!;
        string Retype(string text) => (string)toLatin.GetMethod("ToArabic")!.Invoke(null, [text])!;

        string Query(string name)
        {
            var words = name.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            var text = random.Next(10) switch
            {
                0 => Noise(8),
                1 => string.Concat(words.Select(w => w[..1])),
                2 => Pick(keywords.Concat(publishers).ToArray()),
                3 => string.Join(' ', words.Reverse()),
                4 => words.Length == 0 ? "" : Pick(words),
                5 => Retype(words.Length == 0 ? "" : Pick(words).ToLowerInvariant()),
                6 => string.Concat(name.Where(_ => random.Next(4) > 0)),
                _ => name[..random.Next(1, name.Length + 1)],
            };
            var typed = new StringBuilder(text);
            for (var errors = random.Next(4) - 1; errors > 0 && typed.Length > 1; errors--)
            {
                var at = random.Next(typed.Length - 1);
                if (random.Next(3) is var kind && kind == 0) typed.Remove(at, 1);
                else if (kind == 1) (typed[at], typed[at + 1]) = (typed[at + 1], typed[at]);
                else typed.Insert(at, (char)random.Next('a', 'z' + 1));
            }
            return typed.ToString();
        }
        // Half a character cannot be written to a file, and Rust has no such text.
        static bool IsWhole(string text) => !text.EnumerateRunes().Any(r => r == Rune.ReplacementChar);

        using var output = new StreamWriter(file, false, new UTF8Encoding(false)) { NewLine = "\n" };
        var options = new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.CamelCase, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
        var queries = 0;
        for (var library = 0; library < libraries; library++)
        {
            var documents = Enumerable.Range(0, random.Next(1, 14)).Select(i => new SearchDocument(
                $"{random.Next(100)}-{i}", Name(), random.Next(2) == 0 ? Pick(publishers) : null, random.Next(2) == 0 ? Pick(categories) : null,
                Enumerable.Range(0, random.Next(3)).Select(_ => Pick(keywords)).ToArray(), random.Next(3) == 0 ? Math.Round(random.NextDouble(), 3) : 0)).ToArray();
            var engine = new SearchEngine();
            engine.Rebuild(documents);
            var searches = Enumerable.Range(0, 8).Select(_ => Query(Pick(documents).Name)).Where(IsWhole).Select(query => new
            {
                query,
                hits = engine.Search(query).Select(h => new { h.Id, h.Score, ranges = h.NameMatches.Select(r => new[] { r.Start, r.Length }) }),
            }).ToArray();
            queries += searches.Length;
            output.WriteLine(JsonSerializer.Serialize(new { documents, searches }, options));
        }
        Console.WriteLine($"{libraries} libraries, {queries} searches");
    }
}
