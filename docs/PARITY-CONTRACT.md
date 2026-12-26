# Parity contract

**Draft, 2026-12-26.** The owner of NaRa decides about changes to it. Each change gets a dated line at the end.

**Source:** NaRa in C#, commit `bbc8737` of its repository (version 1.3.0, not published). Read only.

**End state:** a standalone program in Rust, with no C# in it and no bindings to it. The C# version is *not* deleted afterwards:
both exist side by side. So both must be able to run on the same PC without sharing data, a window name, a start entry or an updater.

**Units of parity**

| Unit | In | Out | Compared by |
|---|---|---|---|
| Rules | The inputs of the C# unit tests | Their expected results | The same cases as Rust tests |
| Finding apps | A PC | The JSON of `Nexus.Probe scan --json` | Both programs on the same PC, minutes apart |
| Files | A settings, library, diary or pack file | The file after reading and writing | Both programs on the same recorded files |
| Interface | A feature from `docs/behaviour/app-interface.md` | What the user sees and can do | A checklist, in English and in Arabic |

**Acceptable differences:** time taken, memory used, wording of log lines, order of keys within a JSON object, animation frames.

**Never acceptable**

- Another list of apps, another name, another category, or another order that the user can see.
- An app uninstalled, a file or a registry key removed, or anything started that the C# version would not have touched.
- A file of the C# version that this version changes. Import reads a copy.
- An input that the C# version handles and this one refuses.

**Done** means: no unacceptable difference in any of the four units, with the number of cases reported.

## Changes

- 2026-12-26: the owner chose Tauri as the interface kit. The trial is described in [TRIAL.md](TRIAL.md).
