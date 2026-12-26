// Asks the C# version and writes its answers down: Record search|rules|merge <file> <seed> <count> [file with more input]
switch (args)
{
    case ["search", .. var rest]: Search.Record(rest); break;
    case ["rules", .. var rest]: Rules.Record(rest); break;
    case ["merge", .. var rest]: Merging.Record(rest); break;
    default: throw new ArgumentException("search, rules or merge?");
}
