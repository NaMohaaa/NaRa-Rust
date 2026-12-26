use super::candidates::{SHORTCUTS, classified, leads_to_folder, with_file_facts};
use super::listing::{DEEPEST, add_files, files, is_file, join};
use super::{Found, State, go_on};
use crate::system::{
    Folder, Hive, Key, LINK_ARGUMENTS, LINK_TARGET, PACKAGE_FAMILY, PACKAGE_FOLDER, as_path,
    load_indirect, own_language, property, take,
};
use nara_core::Cancellation;
use nara_core::catalog::{AppSource, ScanOptions};
use nara_core::chars::{rest_ignoring_case, starts_ignoring_case, upper};
use nara_core::discovery::{Classification, ClassifierInput, Digest, classify, clean_publisher};
use nara_core::log;
use nara_core::model::{
    AppCandidate, EntryKind, LaunchKind, LaunchSpec, Moment, Source, looks_like_uri,
};
use std::collections::HashMap;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::ApplicationModel::Package;
use windows::Management::Deployment::{PackageManager, PackageTypes};
use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::{HSTRING, Interface, Result};

const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
/// The shell brings its list up to date a little after the files have changed.
const SHELL_DELAY: u64 = 60 * TICKS;
/// Steps of 100 nanoseconds in a second.
const TICKS: u64 = 10_000_000;
/// From 1601, where Windows begins to count, to 1970.
const TO_1970: Duration = Duration::from_secs(11_644_473_600);

/// `shell:AppsFolder`, the list behind "All apps" of Windows: every Store app and every entry of the Start menu.
pub struct AppsFolder;

impl AppSource for AppsFolder {
    fn kind(&self) -> Source {
        Source::AppsFolder
    }

    /// Listing the folder takes the shell a third of a second, however little is read. So this looks at what the list is made of: the
    /// registered packages and the shortcuts.
    fn fingerprint(&self, _: &ScanOptions, _: &Cancellation) -> State {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            + TO_1970;
        let now = u64::try_from(now.as_nanos() / 100).unwrap_or(u64::MAX);
        // A file dated 2030 is no news.
        let is_old = |changed: u64| now.abs_diff(changed) > SHELL_DELAY;
        let Some(packages) = Key::open(Hive::CurrentUser, PACKAGES) else {
            return Ok(None);
        };
        let digest = Digest::default().text(Some(&own_language()));
        let names = packages.sub_key_names();
        let mut digest = names
            .iter()
            .fold(digest, |digest, name| digest.text(Some(name)));
        let mut is_settled = is_old(packages.last_write());
        for folder in Folder::start_menus() {
            let shortcuts = files(&folder, DEEPEST, &SHORTCUTS)?;
            is_settled &= shortcuts
                .iter()
                .all(|s| is_old(s.written) && is_old(s.created));
            // These tell of shortcuts that were deleted.
            let folders = [folder.clone(), join(&folder, "Programs")];
            let written = folders
                .iter()
                .filter_map(|folder| fs::metadata(folder).ok());
            is_settled &= written.map(|details| details.last_write_time()).all(is_old);
            digest = add_files(digest, &folder, &shortcuts);
        }
        // What is read just after a change could be the old list, so it must not be remembered as the answer to this state.
        Ok(is_settled.then(|| digest.finish()))
    }

    fn scan(&self, _: &ScanOptions, cancellation: &Cancellation) -> Found {
        let items = items().map_err(|e| e.to_string())?;
        let mut packages = Packages::new();
        let mut found = Vec::new();
        while let Some(item) = next(&items) {
            go_on(cancellation)?;
            found.extend(read(&item, &mut packages));
        }
        // Every Windows has something here. None means that the shell was not ready, and that must not look like "all gone".
        if found.is_empty() {
            return Err("The shell returned an empty list of apps".into());
        }
        Ok(found)
    }
}

fn items() -> Result<IEnumShellItems> {
    // SAFETY: plain requests; the ids live as long as the calls.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        folder.BindToHandler(None, &BHID_EnumItems)
    }
}

fn next(items: &IEnumShellItems) -> Option<IShellItem> {
    let mut item = [None];
    // SAFETY: there is room for one item, and the slice says so.
    unsafe { items.Next(&mut item, None) }.ok()?;
    let [item] = item;
    item
}

fn name(item: &IShellItem, form: SIGDN) -> Option<String> {
    // SAFETY: `take` frees the text.
    take(unsafe { item.GetDisplayName(form) }.ok()?)
}

fn read(item: &IShellItem, packages: &mut Packages) -> Option<AppCandidate> {
    let shown = name(item, SIGDN_NORMALDISPLAY)?;
    let id = name(item, SIGDN_PARENTRELATIVEPARSING)?;
    // SAFETY: a plain request for an object.
    let store = item
        .cast::<IShellItem2>()
        .and_then(|item| unsafe { item.GetPropertyStore::<IPropertyStore>(GPS_DEFAULT) });
    let store = store.ok();
    let text = |key| property(store.as_ref()?, key);
    Some(match text(&PACKAGE_FAMILY) {
        Some(family) => {
            let package = packages.find(&family);
            from_package(shown, id, family, text(&PACKAGE_FOLDER), package)
        }
        None => from_shortcut(shown, id, text(&LINK_TARGET), text(&LINK_ARGUMENTS)),
    })
}

fn from_package(
    name: String,
    aumid: String,
    family: String,
    folder: Option<String>,
    package: Option<PackageDetails>,
) -> AppCandidate {
    let mut class = classify(ClassifierInput {
        name: &name,
        aumid: Some(&aumid),
        ..Default::default()
    });
    // Every game made for the Xbox app and Game Pass has this file.
    let has_game_file = || {
        let folder = folder.as_ref();
        folder.is_some_and(|folder| is_file(&join(folder, "MicrosoftGame.config")))
    };
    if class.kind == EntryKind::App && has_game_file() {
        class = Classification {
            kind: EntryKind::Game,
            reason: None,
        };
    }
    let package = package.unwrap_or_default();
    let candidate = AppCandidate {
        launch: Some(LaunchSpec::new(LaunchKind::AppsFolder, &aumid)),
        aumid: Some(aumid),
        package_family_name: Some(family),
        publisher: package.publisher,
        version: package.version,
        install_location: package.folder.or(folder),
        installed_at: package.installed_at,
        ..AppCandidate::new(Source::AppsFolder, name)
    };
    classified(candidate, class)
}

fn from_shortcut(
    name: String,
    id: String,
    target: Option<String>,
    arguments: Option<String>,
) -> AppCandidate {
    // The id is a real one, a path that may begin with a known folder, an address, or made from the shortcut.
    let id_path = as_path(&id);
    let has_path = id_path.is_some();
    let path = target.as_deref().and_then(as_path).or(id_path);
    let uri = [target, Some(id.clone())].into_iter().flatten();
    let uri = uri
        .filter(|_| path.is_none())
        .find(|text| looks_like_uri(text));
    let is_real =
        uri.is_none() && !has_path && !starts_ignoring_case(&id, "Microsoft.AutoGenerated.");
    let aumid = is_real.then(|| id.clone());
    let class = classify(ClassifierInput {
        name: &name,
        target: path.as_ref().or(uri.as_ref()).map(String::as_str),
        arguments: arguments.as_deref(),
        aumid: aumid.as_deref(),
        target_is_folder: path.as_deref().is_some_and(leads_to_folder),
    });
    let candidate = AppCandidate {
        launch: Some(LaunchSpec::new(LaunchKind::AppsFolder, id)),
        aumid,
        target_path: path.or(uri),
        arguments,
        ..AppCandidate::new(Source::AppsFolder, name)
    };
    with_file_facts(classified(candidate, class))
}

#[derive(Clone, Debug, Default)]
struct PackageDetails {
    publisher: Option<String>,
    version: Option<String>,
    folder: Option<String>,
    installed_at: Option<Moment>,
}

/// Details of the installed packages. They are read when they are asked for: the names have to be loaded, which is slow.
struct Packages {
    all: HashMap<String, Package>,
    known: HashMap<String, Option<PackageDetails>>,
}

impl Packages {
    fn new() -> Self {
        let all = list_packages().unwrap_or_else(|error| {
            log::warn(format_args!(
                "Store apps will have no publisher and version: {error}"
            ));
            HashMap::new()
        });
        Self {
            all,
            known: HashMap::new(),
        }
    }

    fn find(&mut self, family: &str) -> Option<PackageDetails> {
        let key = upper(family);
        let package = self.all.get(&key);
        let known = self.known.entry(key);
        known.or_insert_with(|| package.map(details)).clone()
    }
}

fn list_packages() -> Result<HashMap<String, Package>> {
    // An empty text means the user who asks.
    let packages = PackageManager::new()?
        .FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)?;
    let packages = packages.into_iter().filter_map(|package| {
        let family = package.Id().and_then(|id| id.FamilyName()).ok()?;
        Some((upper(&family.to_string_lossy()), package))
    });
    Ok(packages.collect())
}

/// Each of them can fail by itself, for packages that are being updated or are damaged.
fn details(package: &Package) -> PackageDetails {
    let version = package.Id().and_then(|id| id.Version()).ok();
    let installed = package.InstalledDate().ok();
    let installed = installed.and_then(|date| u64::try_from(date.UniversalTime).ok());
    let installed = installed.and_then(|ticks| {
        let since_1601 = Duration::new(ticks / TICKS, (ticks % TICKS) as u32 * 100);
        Moment::of_file(UNIX_EPOCH + since_1601.checked_sub(TO_1970)?)
    });
    PackageDetails {
        publisher: clean_publisher(publisher(package).as_deref()),
        version: version.map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision)),
        folder: text(package.InstalledPath()),
        installed_at: installed.filter(|time| time.wall().year() > 2000),
    }
}

fn text(text: Result<HSTRING>) -> Option<String> {
    let text = text.ok()?.to_string_lossy();
    (!text.is_empty()).then_some(text)
}

fn publisher(package: &Package) -> Option<String> {
    let name = text(package.PublisherDisplayName())?;
    let Some(resource) = rest_ignoring_case(&name, "ms-resource:") else {
        return Some(name);
    };
    let resource = resource.trim_start_matches('/');
    let folder = if resource.contains('/') {
        ""
    } else {
        "Resources/"
    };
    let id = package.Id().ok()?;
    let (full, short) = (text(id.FullName())?, text(id.Name())?);
    load_indirect(&format!(
        "@{{{full}?ms-resource://{short}/{folder}{resource}}}"
    ))
}
