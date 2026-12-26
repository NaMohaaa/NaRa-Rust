//! Packs to start from, with apps from the shelf only. "Make it mine" turns one into a pack of the user.

use super::{Pack, PackApp};
use crate::language::Language;
use crate::store;

struct Template {
    id: &'static str,
    /// The names and descriptions are shown through `Language::text`.
    name: &'static str,
    description: &'static str,
    glyph: &'static str,
    color: &'static str,
    apps: &'static [&'static str],
}

const TEMPLATES: &[Template] = &[
    Template {
        id: "ready_everyday",
        name: "Everyday",
        description: "What most people want on a new PC",
        glyph: "\u{E80F}",
        color: "#22B8DB",
        apps: &[
            "Google.Chrome",
            "9NKSQGP7F2NH",
            "VideoLAN.VLC",
            "Spotify.Spotify",
            "7zip.7zip",
            "Bitwarden.Bitwarden",
        ],
    },
    Template {
        id: "ready_gaming",
        name: "Gaming",
        description: "The big game stores, voice chat and streaming",
        glyph: "\u{E7FC}",
        color: "#9A7BF5",
        apps: &[
            "Valve.Steam",
            "EpicGames.EpicGamesLauncher",
            "ElectronicArts.EADesktop",
            "Discord.Discord",
            "OBSProject.OBSStudio",
        ],
    },
    Template {
        id: "ready_school",
        name: "School",
        description: "Write, learn and join your classes",
        glyph: "\u{E7BE}",
        color: "#2FBF93",
        apps: &[
            "TheDocumentFoundation.LibreOffice",
            "Adobe.Acrobat.Reader.64-bit",
            "Microsoft.Teams",
            "Zoom.Zoom",
            "Anki.Anki",
            "GeoGebra.Classic",
            "Notion.Notion",
        ],
    },
    Template {
        id: "ready_creator",
        name: "Creator",
        description: "Pictures, drawings, video and sound",
        glyph: "\u{E790}",
        color: "#E86AA6",
        apps: &[
            "Canva.Canva",
            "GIMP.GIMP.3",
            "KDE.Krita",
            "ByteDance.CapCut",
            "Audacity.Audacity",
            "BlenderFoundation.Blender",
            "OBSProject.OBSStudio",
        ],
    },
    Template {
        id: "ready_developer",
        name: "Developer",
        description: "Write code, keep its history and try it out",
        glyph: "\u{E943}",
        color: "#5B8CFF",
        apps: &[
            "Microsoft.VisualStudioCode",
            "Git.Git",
            "GitHub.GitHubDesktop",
            "Python.Python.3.15",
            "OpenJS.NodeJS.LTS",
            "Notepad++.Notepad++",
        ],
    },
];

pub fn create(language: Language) -> Vec<Pack> {
    let create = |t: &Template| Pack {
        id: t.id.into(),
        name: language.text(t.name).into(),
        description: language.text(t.description).into(),
        glyph: t.glyph.into(),
        color: t.color.into(),
        apps: t
            .apps
            .iter()
            .filter_map(|id| store::find(id))
            .map(PackApp::from)
            .collect(),
    };
    TEMPLATES.iter().map(create).collect()
}
