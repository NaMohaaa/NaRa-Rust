//! Searches the shelf by what its apps do, in English and Arabic. WinGet only knows names and tags in Latin letters: "browser" finds
//! neither Chrome nor Firefox there, and an Arabic word finds nothing.

use super::SHELF;
use crate::language::Language;
use crate::search::{Document, Index, keyboard};
use std::sync::LazyLock;

const MOST_ON_SHELF: usize = 12;

/// What people type in Arabic, and in English besides the name and the text on the card. By the id of the app.
pub const WORDS: &[(&str, &str)] = &[
    ("Google.Chrome", "كروم|قوقل|جوجل|متصفح"),
    ("Mozilla.Firefox", "فايرفوكس|فيرفوكس|متصفح"),
    ("Vivaldi.Vivaldi", "فيفالدي|متصفح"),
    (
        "Bitwarden.Bitwarden",
        "password manager|كلمات المرور|كلمة السر",
    ),
    ("Google.GoogleDrive", "cloud|قوقل درايف|جوجل درايف"),
    ("Discord.Discord", "دسكورد|ديسكورد"),
    ("9NKSQGP7F2NH", "واتساب|واتس اب|وتساب"),
    (
        "Telegram.TelegramDesktop",
        "تيليجرام|تلجرام|تليقرام|تيليغرام",
    ),
    ("Zoom.Zoom", "زوم"),
    ("Microsoft.Teams", "ms teams|تيمز"),
    ("OpenWhisperSystems.Signal", "سيجنال|سيغنال"),
    ("SlackTechnologies.Slack", "سلاك"),
    ("Mozilla.Thunderbird", "mail|بريد|ايميل"),
    ("Valve.Steam", "ستيم|العاب"),
    ("EpicGames.EpicGamesLauncher", "فورتنايت|ايبك|ابيك|العاب"),
    ("Mojang.MinecraftLauncher", "ماينكرافت|ماين كرافت"),
    ("ElectronicArts.EADesktop", "fifa|فيفا"),
    ("Ubisoft.Connect", "uplay|يوبيسوفت"),
    ("Spotify.Spotify", "سبوتيفاي|موسيقى|اغاني"),
    ("VideoLAN.VLC", "video player|مشغل فيديو"),
    ("Apple.iTunes", "ايتونز|ايفون"),
    (
        "OBSProject.OBSStudio",
        "screen recorder|streaming|تصوير الشاشة|بث",
    ),
    ("HandBrake.HandBrake", "video converter|تحويل فيديو"),
    (
        "TheDocumentFoundation.LibreOffice",
        "office|word|excel|powerpoint|وورد|اكسل|بوربوينت|اوفيس",
    ),
    ("Adobe.Acrobat.Reader.64-bit", "pdf reader|ادوبي|بي دي اف"),
    ("Notion.Notion", "نوشن|ملاحظات"),
    ("Obsidian.Obsidian", "notes|ملاحظات"),
    ("Canva.Canva", "كانفا|تصميم"),
    ("dotPDN.PaintDotNet", "رسام|تعديل صور"),
    ("GIMP.GIMP.3", "photoshop|فوتوشوب|تعديل صور"),
    ("KDE.Krita", "drawing|رسم"),
    ("Inkscape.Inkscape", "illustrator|vector|شعار"),
    ("BlenderFoundation.Blender", "بلندر"),
    ("Audacity.Audacity", "audio editor|تسجيل صوت"),
    ("ByteDance.CapCut", "video editor|كاب كات|كابكات|مونتاج"),
    ("7zip.7zip", "winrar|unzip|extract|وينرار|فك الضغط"),
    ("ShareX.ShareX", "screenshot|لقطة شاشة|تصوير الشاشة"),
    ("Microsoft.VisualStudioCode", "vscode|برمجة"),
    ("Python.Python.3.15", "بايثون|برمجة"),
    ("ArduinoSA.IDE.stable", "اردوينو"),
];

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let arabic = Language::Arabic;
    let words_for = |id| WORDS.iter().filter(move |(of, _)| *of == id);
    let documents = SHELF.iter().flat_map(|section| {
        section.offers.iter().map(move |offer| Document {
            id: offer.id.into(),
            name: offer.name.into(),
            category: Some(section.name.into()),
            keywords: [
                offer.text,
                arabic.text(offer.text),
                arabic.text(section.name),
            ]
            .into_iter()
            .chain(words_for(offer.id).flat_map(|(_, words)| words.split('|')))
            .map(String::from)
            .collect(),
            ..Document::default()
        })
    });
    Index::new(documents)
});

/// The ids of the offers that fit, best first.
pub fn on_shelf(text: &str) -> Vec<&'static str> {
    let hits = INDEX.search(text, MOST_ON_SHELF);
    hits.into_iter().map(|hit| hit.id).collect()
}

/// What to ask WinGet for: names there are in Latin letters, so Arabic letters mean the wrong keyboard layout.
pub fn for_winget(text: &str) -> String {
    let latin = keyboard::has_arabic(text).then(|| keyboard::to_latin(text).swap_remove(0));
    latin.unwrap_or_else(|| text.to_owned())
}
