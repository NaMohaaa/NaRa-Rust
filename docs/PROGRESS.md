# What is ported

| Part of the C# version | Here | State |
|---|---|---|
| `Nexus.Core/Search` | `core/src/search` | Done, 2026-12-26 |
| Everything else | | Not started |

## Search

- All cases of the C# `SearchEngineTests` and its keyboard tests pass, except two that have no counterpart: the one that rebuilds the index
  during a search (an index never changes here, so a test that shares one between threads stands in), and the speed limit
  (`cargo run --release -p nara-core --example speed` measures instead).
- `compare/csharp` makes random apps and queries in Latin, Arabic and eight other scripts, asks the C# version, and writes its answers down.
  `core/tests/same_as_csharp.rs` asks the Rust version the same. Same means: the same apps in the same order, the same highlighted parts,
  and scores that differ by less than a billionth.
- 592,649 searches (seeds 2, 3 and 4), of which 390,687 found something: **no difference**. A small recording of 3,155 searches (seed 1) is part of
  the tests.
- The first comparison found 3 differences in 197,548 searches: .NET orders names with emoji by character, not by UTF-16 unit. Fixed.

To compare again after a change to the C# search (needs the .NET 10 SDK and a finished build of the C# version):

```
dotnet build compare/csharp -c Release
Record.exe <file> <seed> <libraries> [names.txt]
NARA_RECORDED=<file> cargo test --release -p nara-core --test same_as_csharp
```
