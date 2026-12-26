# Trial: what does Tauri cost in memory?

Measured on 2026-12-26 on Windows 11 (build 26300), WebView2 159, Tauri 2.13.1, Rust 1.101. Memory of the program **and everything it
started**. "In RAM" is the private working set, which Task Manager shows; "reserved" is what Windows has promised it.

| | Processes | In RAM | Reserved |
|---|---:|---:|---:|
| C# NaRa 1.2.0, just started, home page, 211 apps | 1 | 78 MB | 198 MB |
| Trial, window open, 200 apps, English | 7 | 96 MB | 198 MB |
| Trial, window open, 200 apps, Arabic | 7 | 91 MB | 192 MB |
| C# NaRa 1.2.0, closed to the notification area for 20 s | 1 | 5 MB | 190 MB |
| Trial, closed to the notification area | 1 | 5 MB | 8 MB |

One run each, so a few MB either way mean nothing.

- **The trial can do almost nothing yet**: list, filter, search, change the language. The C# program is complete. The real one will need more.
- **With the window open, Tauri needs more**, because the engine of Edge comes with it. The Rust part is 5 MB of the 96.
- **Closed, everything of the window is really gone.** The C# version only lets Windows take the memory back and still has 190 MB reserved.
- Not measured: hours of use, the living fire, a high-resolution screen, and a PC without a graphics card.

Arabic: mirrored layout, mixed text and plural forms are right at 1180 and at 640 pixels.
