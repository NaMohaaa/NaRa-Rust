//! What people type for well-known apps besides their names: what the app does, short forms and Arabic spellings.

/// What is known about an app that can tell which one it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppIdentity<'a> {
    pub name: &'a str,
    pub target_path: Option<&'a str>,
    pub arguments: Option<&'a str>,
    pub aumid: Option<&'a str>,
    pub package_family_name: Option<&'a str>,
}

/// Program file without ".exe", package name, or whole app name; then the words.
#[rustfmt::skip]
const KNOWN: &[(&str, &[&str])] = &[
    ("chrome", &["browser", "كروم", "قوقل", "جوجل", "متصفح"]),
    ("msedge", &["browser", "ايدج", "متصفح"]),
    ("firefox", &["browser", "فايرفوكس", "فيرفوكس", "متصفح"]),
    ("brave", &["browser", "بريف", "متصفح"]),
    ("opera", &["browser", "اوبرا", "متصفح"]),
    ("comet", &["browser", "perplexity", "متصفح"]),
    ("outlook", &["mail", "email", "اوتلوك", "بريد", "ايميل"]),
    ("Microsoft.OutlookForWindows", &["mail", "email", "اوتلوك", "بريد", "ايميل"]),
    ("winword", &["ms word", "وورد"]),
    ("excel", &["ms excel", "spreadsheet", "اكسل"]),
    ("powerpnt", &["ms powerpoint", "ppt", "presentation", "slides", "بوربوينت"]),
    ("MSTeams", &["ms teams", "تيمز"]),
    ("whatsapp", &["واتساب", "واتس اب", "وتساب"]),
    ("5319275A.WhatsAppDesktop", &["واتساب", "واتس اب", "وتساب"]),
    ("discord", &["دسكورد", "ديسكورد"]),
    ("spotify", &["music", "سبوتيفاي", "موسيقى"]),
    ("steam", &["ستيم"]),
    ("telegram", &["تيليجرام", "تلجرام", "تليقرام"]),
    ("BytedancePte.Ltd.TikTok", &["تيك توك"]),
    ("vlc", &["video player", "مشغل فيديو"]),
    ("potplayermini64", &["video player", "بوت بلاير", "مشغل فيديو"]),
    ("winrar", &["unzip", "extract", "archive", "وينرار", "فك الضغط"]),
    ("7zfm", &["unzip", "extract", "archive", "rar", "فك الضغط"]),
    ("Microsoft.ScreenSketch", &["screenshot", "screen capture", "لقطة شاشة", "تصوير الشاشة"]),
    ("Microsoft.WindowsAlarms", &["alarm", "timer", "stopwatch", "الساعة", "منبه", "مؤقت"]),
    ("Microsoft.WindowsCalculator", &["حاسبة", "الالة الحاسبة"]),
    ("Microsoft.WindowsCamera", &["webcam", "كاميرا"]),
    ("Microsoft.WindowsNotepad", &["text editor", "مفكرة", "المفكرة"]),
    ("Microsoft.Paint", &["رسام", "الرسام"]),
    ("Microsoft.OneDrive.Photos", &["pictures", "gallery", "صور", "الصور"]),
    ("Microsoft.Windows.Photos", &["pictures", "gallery", "صور", "الصور"]),
    ("Microsoft.WindowsStore", &["متجر", "المتجر"]),
    ("Microsoft.BingWeather", &["الطقس"]),
    ("windows.immersivecontrolpanel", &["options", "preferences", "wifi", "bluetooth", "اعدادات", "الاعدادات", "ضبط"]),
    ("file explorer", &["this pc", "my computer", "folders", "documents", "downloads", "ملفات", "الكمبيوتر", "مستكشف الملفات"]),
    ("control panel", &["لوحة التحكم"]),
    // The same two under the id Windows gives them, because their names are in the language of Windows.
    ("Microsoft.Windows.Explorer", &["file explorer", "this pc", "my computer", "folders", "documents", "downloads", "ملفات", "الكمبيوتر", "مستكشف الملفات"]),
    ("Microsoft.Windows.ControlPanel", &["control panel", "لوحة التحكم"]),
    ("taskmgr", &["مدير المهام"]),
];

pub fn aliases_for(app: &AppIdentity) -> &'static [&'static str] {
    // A web app runs inside a browser without being one.
    let is_web_app = app
        .arguments
        .is_some_and(|a| a.to_ascii_lowercase().contains("--app"));
    let program = app.target_path.filter(|_| !is_web_app).map(file_stem);
    let is = |known: &str| {
        let names = [program, Some(app.name), app.aumid];
        names
            .into_iter()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case(known))
            || app
                .package_family_name
                .is_some_and(|family| is_package(family, known))
    };
    KNOWN
        .iter()
        .find(|(known, _)| is(known))
        .map_or(&[], |(_, words)| words)
}

/// A family name is the package name, "_" and the publisher.
fn is_package(family: &str, name: &str) -> bool {
    family
        .split_at_checked(name.len())
        .is_some_and(|(start, rest)| start.eq_ignore_ascii_case(name) && rest.starts_with('_'))
}

/// By the rules of Windows paths, wherever this runs.
fn file_stem(path: &str) -> &str {
    let file = path.rsplit(['\\', '/', ':']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}
