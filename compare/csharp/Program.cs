// Asks the C# version and writes its answers down: Record search|rules|merge|data|diary <file> <seed> <count> [file with more input]
switch (args)
{
    case ["search", .. var rest]: Search.Record(rest); break;
    case ["rules", .. var rest]: Rules.Record(rest); break;
    case ["merge", .. var rest]: Merging.Record(rest); break;
    case ["data", .. var rest]: Data.Record(rest); break;
    case ["diary", .. var rest]: Data.RecordDiary(rest); break;
    default: throw new ArgumentException("search, rules, merge, data or diary?");
}
