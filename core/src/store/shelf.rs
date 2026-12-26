//! The apps that NaRa offers to install without a search.

/// `name` and `text` are shown through `Language::text`, names of apps as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// In WinGet, or in the Microsoft Store when there is a page there.
    pub id: &'static str,
    pub name: &'static str,
    pub text: &'static str,
    /// Of the tile while there is no icon, with a white letter on it.
    pub color: &'static str,
    /// For an app that only the Microsoft Store has: its page there. NaRa opens it and installs nothing itself.
    pub store_page: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub name: &'static str,
    pub offers: &'static [Offer],
}

/// The offer with this id, in any case.
pub fn find(id: &str) -> Option<&'static Offer> {
    let mut offers = SHELF.iter().flat_map(|section| section.offers);
    offers.find(|offer| offer.id.eq_ignore_ascii_case(id))
}

const fn offer(
    id: &'static str,
    name: &'static str,
    text: &'static str,
    color: &'static str,
) -> Offer {
    Offer {
        id,
        name,
        text,
        color,
        store_page: None,
    }
}

/// What a new PC usually needs. Before an app is added: its entry in WinGet has a setup that runs without questions (not "portable", no
/// InstallLocationRequired), and no agreements.
pub const SHELF: &[Section] = &[
    Section {
        name: "The first things",
        offers: &[
            offer(
                "Google.Chrome",
                "Google Chrome",
                "Browser that syncs with your Google account",
                "#4285F4",
            ),
            offer(
                "Mozilla.Firefox",
                "Firefox",
                "Independent browser that blocks trackers",
                "#E3560B",
            ),
            offer(
                "Vivaldi.Vivaldi",
                "Vivaldi",
                "Browser you can arrange your own way",
                "#EF3939",
            ),
            offer(
                "Bitwarden.Bitwarden",
                "Bitwarden",
                "Keeps all your passwords in one safe place",
                "#175DDC",
            ),
            offer(
                "Google.GoogleDrive",
                "Google Drive",
                "Your Google Drive files in File Explorer",
                "#188038",
            ),
        ],
    },
    Section {
        name: "Talk",
        offers: &[
            offer(
                "Discord.Discord",
                "Discord",
                "Talk, chat and share your screen",
                "#5865F2",
            ),
            // Searching for it in WinGet only finds other makers' apps with its name.
            Offer {
                store_page: Some("ms-windows-store://pdp/?ProductId=9NKSQGP7F2NH"),
                ..offer(
                    "9NKSQGP7F2NH",
                    "WhatsApp",
                    "Your chats and calls, linked to your phone",
                    "#128C7E",
                )
            },
            offer(
                "Telegram.TelegramDesktop",
                "Telegram",
                "Messages, groups and channels",
                "#1E88C7",
            ),
            offer(
                "Zoom.Zoom",
                "Zoom",
                "Video meetings and online classes",
                "#0B5CFF",
            ),
            offer(
                "Microsoft.Teams",
                "Microsoft Teams",
                "Meetings and chat for school and work",
                "#5B5FC7",
            ),
            offer(
                "OpenWhisperSystems.Signal",
                "Signal",
                "Private messages and calls",
                "#3A76F0",
            ),
            offer(
                "SlackTechnologies.Slack",
                "Slack",
                "Chat for teams, sorted by topic",
                "#611F69",
            ),
            offer(
                "Mozilla.Thunderbird",
                "Thunderbird",
                "All your email accounts in one place",
                "#0A73D9",
            ),
        ],
    },
    Section {
        name: "Games",
        offers: &[
            offer(
                "Valve.Steam",
                "Steam",
                "The biggest store for PC games",
                "#1B4F72",
            ),
            // WinGet calls it "Legacy": Epic's new launcher is still a preview and is not in WinGet.
            offer(
                "EpicGames.EpicGamesLauncher",
                "Epic Games Launcher",
                "Fortnite, and free games to collect",
                "#3A3A3A",
            ),
            offer(
                "Mojang.MinecraftLauncher",
                "Minecraft Launcher",
                "Build and explore worlds made of blocks",
                "#4A8B2C",
            ),
            offer(
                "ElectronicArts.EADesktop",
                "EA app",
                "EA games such as EA SPORTS FC and The Sims",
                "#E8383D",
            ),
            offer(
                "Ubisoft.Connect",
                "Ubisoft Connect",
                "Ubisoft games such as Assassin's Creed",
                "#0070D1",
            ),
            offer(
                "GOG.Galaxy",
                "GOG GALAXY",
                "New games and classics without copy locks",
                "#86328A",
            ),
        ],
    },
    Section {
        name: "Music and video",
        offers: &[
            offer(
                "Spotify.Spotify",
                "Spotify",
                "Music and podcasts to stream",
                "#169C46",
            ),
            offer(
                "VideoLAN.VLC",
                "VLC media player",
                "Plays almost any video or audio file",
                "#D96A00",
            ),
            offer(
                "Apple.iTunes",
                "iTunes",
                "Your music, and backups of your iPhone",
                "#D83B7D",
            ),
            offer(
                "OBSProject.OBSStudio",
                "OBS Studio",
                "Record your screen or stream live",
                "#464A54",
            ),
            offer(
                "HandBrake.HandBrake",
                "HandBrake",
                "Makes videos smaller or converts them",
                "#C2410C",
            ),
        ],
    },
    Section {
        name: "Work and study",
        offers: &[
            offer(
                "TheDocumentFoundation.LibreOffice",
                "LibreOffice",
                "Free documents, sheets and presentations",
                "#18A303",
            ),
            offer(
                "Adobe.Acrobat.Reader.64-bit",
                "Adobe Acrobat Reader",
                "Read, sign and comment on PDF files",
                "#D7261E",
            ),
            offer(
                "Notion.Notion",
                "Notion",
                "Notes, plans and tasks, alone or together",
                "#37352F",
            ),
            offer(
                "Obsidian.Obsidian",
                "Obsidian",
                "Linked notes that stay on your PC",
                "#7C3AED",
            ),
            offer(
                "Anki.Anki",
                "Anki",
                "Flashcards that help you remember",
                "#2F7FB8",
            ),
            offer(
                "GeoGebra.Classic",
                "GeoGebra Classic",
                "Graphs, geometry and algebra for school",
                "#6557D2",
            ),
            offer(
                "DigitalScholar.Zotero",
                "Zotero",
                "Collects your sources and cites them",
                "#CC2936",
            ),
        ],
    },
    // Not "Create": that is the text of a button already, and Arabic has another word for it.
    Section {
        name: "Make and design",
        offers: &[
            offer(
                "Canva.Canva",
                "Canva",
                "Posters, posts and slides from templates",
                "#7D2AE8",
            ),
            offer(
                "dotPDN.PaintDotNet",
                "paint.net",
                "Quick and simple photo editing",
                "#2B6CB0",
            ),
            offer(
                "GIMP.GIMP.3",
                "GIMP",
                "Photo editing with every tool you need",
                "#6B5B4B",
            ),
            offer(
                "KDE.Krita",
                "Krita",
                "Digital painting, comics and animation",
                "#C026A3",
            ),
            offer(
                "Inkscape.Inkscape",
                "Inkscape",
                "Logos and drawings that scale to any size",
                "#404854",
            ),
            offer(
                "BlenderFoundation.Blender",
                "Blender",
                "3D models, animation and effects",
                "#D9650B",
            ),
            offer(
                "Audacity.Audacity",
                "Audacity",
                "Record and edit sound",
                "#3B4BC8",
            ),
            offer(
                "ByteDance.CapCut",
                "CapCut",
                "Edit short videos with captions and effects",
                "#1F2430",
            ),
        ],
    },
    Section {
        name: "Handy tools",
        offers: &[
            offer(
                "7zip.7zip",
                "7-Zip",
                "Opens ZIP, RAR and other compressed files",
                "#4B5563",
            ),
            offer(
                "Microsoft.PowerToys",
                "PowerToys",
                "Extra tools for Windows, by Microsoft",
                "#0F6CBD",
            ),
            offer(
                "voidtools.Everything",
                "Everything",
                "Finds any file by name as you type",
                "#E06A00",
            ),
            offer(
                "ShareX.ShareX",
                "ShareX",
                "Screenshots and screen recordings",
                "#2A7DE1",
            ),
            offer(
                "QL-Win.QuickLook",
                "QuickLook",
                "Preview a file by pressing the space bar",
                "#3F7CAC",
            ),
            offer(
                "LocalSend.LocalSend",
                "LocalSend",
                "Send files to your phone over Wi-Fi",
                "#0D8A7F",
            ),
            offer(
                "WinDirStat.WinDirStat",
                "WinDirStat",
                "Shows what fills up your drive",
                "#A16207",
            ),
        ],
    },
    Section {
        name: "Build",
        offers: &[
            offer(
                "Microsoft.VisualStudioCode",
                "Visual Studio Code",
                "Write code in any language",
                "#0078D4",
            ),
            offer(
                "Git.Git",
                "Git",
                "Keeps every version of your code",
                "#E04E2F",
            ),
            offer(
                "GitHub.GitHubDesktop",
                "GitHub Desktop",
                "Use GitHub without typing commands",
                "#6E40C9",
            ),
            offer(
                "Python.Python.3.15",
                "Python 3",
                "A good first programming language",
                "#3776AB",
            ),
            offer(
                "OpenJS.NodeJS.LTS",
                "Node.js LTS",
                "Runs JavaScript outside the browser",
                "#3C873A",
            ),
            offer(
                "Notepad++.Notepad++",
                "Notepad++",
                "Light editor for text and code",
                "#5A8F29",
            ),
            offer(
                "ArduinoSA.IDE.stable",
                "Arduino IDE",
                "Program Arduino and ESP32 boards",
                "#00878F",
            ),
        ],
    },
];
