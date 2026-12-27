//! The Windows Package Manager. It runs in a process of its own, which Windows starts when NaRa asks for it, and knows how to get and
//! install each app: the address comes from Microsoft's public list, the file from the maker, and a file with another SHA-256 is
//! refused.

#[expect(
    warnings,
    clippy::undocumented_unsafe_blocks,
    reason = "generated, see winget/README.md"
)]
#[rustfmt::skip]
mod bindings;
#[cfg(test)]
mod tests;
mod work;

use crate::system::{KeepMta, compare_names, on_plain_thread};
use bindings::{
    CatalogPackage, CatalogPackageMetadata, CompositeSearchBehavior, ConnectResult,
    ConnectResultStatus, CreateCompositePackageCatalogOptions, ElevationRequirement,
    FindPackagesOptions, FindPackagesResultStatus, InstallOptions, InstallProgress,
    InstallResultStatus, MatchResult, PackageCatalog, PackageFieldMatchOption, PackageInstallMode,
    PackageInstallProgressState, PackageInstallScope, PackageInstallerScope, PackageManager,
    PackageMatchField, PackageMatchFilter, PredefinedPackageCatalog,
};
use nara_core::chars::upper;
use nara_core::store::{
    AppStore, StoreApp, StoreDetails, StoreError, StoreProgress, StoreResult, StoreState,
    StoreTerms, is_restart, order,
};
use nara_core::{Cancellation, lock, log};
use std::collections::{HashMap, HashSet};
use std::env;
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_FAIL, E_NOINTERFACE, REGDB_E_CLASSNOTREG, RPC_E_DISCONNECTED};
use windows::Win32::System::Com::{CLSCTX, CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::{Error, GUID, HRESULT, HSTRING, IInspectable, Interface, Result};
use windows_collections::IVectorView;
use work::Work;

const MOST_RESULTS: usize = 40;
/// How long a question may take.
const PATIENCE: Duration = Duration::from_secs(2 * 60);
/// On a new PC, WinGet downloads its list while connecting, and not every line is fast.
const FIRST_PATIENCE: Duration = Duration::from_secs(5 * 60);
/// What is installed is read when connecting, and never again on the same connection.
const FRESH: Duration = Duration::from_secs(50);

const SERVER_UNAVAILABLE: HRESULT = HRESULT::from_win32(1722);
const CALL_FAILED: HRESULT = HRESULT::from_win32(1726);
const BY_POLICY: HRESULT = HRESULT(0x8A15_003A_u32.cast_signed());

const MANAGER: GUID = GUID::from_u128(0xC53A4F16_787E_42A4_B304_29EFFB4BF597);
const CATALOG_OPTIONS: GUID = GUID::from_u128(0x526534B8_7E46_47C8_8416_B1685C327D37);
const FIND_OPTIONS: GUID = GUID::from_u128(0x572DED96_9C60_4526_8F92_EE7D91D38C1A);
const FILTER: GUID = GUID::from_u128(0xD02C9DAF_99DC_429C_B503_4E504E4AB000);
const INSTALL_OPTIONS: GUID = GUID::from_u128(0x1095F097_EB96_453B_B4E6_1613637F3B14);

/// Has to lie beside the program, or Windows cannot hand anything over between it and WinGet. See `winget/README.md`.
pub const DESCRIPTION: &str = "Microsoft.Management.Deployment.winmd";

pub struct WingetStore {
    current: Mutex<Current>,
    /// Held while somebody connects, so that the others wait and then have it as well. That can take minutes, so nobody needs it to
    /// let go of a connection.
    connecting: Mutex<()>,
    /// By id in capitals.
    packages: Mutex<HashMap<String, CatalogPackage>>,
    /// Goes last: nothing of WinGet can be used without it.
    #[expect(dead_code, reason = "only has to be there")]
    keep: Option<KeepMta>,
}

#[derive(Default)]
struct Current {
    connection: Option<Connection>,
    /// Goes up when a connection is dropped. One that was begun before that is not kept.
    generation: u64,
}

#[derive(Clone)]
struct Connection {
    manager: PackageManager,
    catalog: PackageCatalog,
    since: Instant,
}

impl Default for WingetStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WingetStore {
    /// Asks nobody anything yet.
    pub fn new() -> Self {
        let keep = KeepMta::new();
        if let Err(error) = &keep {
            log::warn(format_args!("WinGet: {error}"));
        }
        let program = env::current_exe().unwrap_or_default();
        if !program.with_file_name(DESCRIPTION).is_file() {
            log::warn(format_args!("{DESCRIPTION} is not beside the program"));
        }
        Self {
            current: Mutex::default(),
            connecting: Mutex::default(),
            packages: Mutex::default(),
            keep: keep.ok(),
        }
    }

    fn fresh(&self) -> Option<Connection> {
        let connection = lock(&self.current).connection.clone();
        connection.filter(|c| c.since.elapsed() < FRESH)
    }

    /// `None` when it was cancelled while somebody else connects.
    fn wait_to_connect(&self, cancellation: &Cancellation) -> Option<MutexGuard<'_, ()>> {
        loop {
            match self.connecting.try_lock() {
                Ok(guard) => return Some(guard),
                Err(TryLockError::Poisoned(guard)) => return Some(guard.into_inner()),
                Err(TryLockError::WouldBlock) if cancellation.is_cancelled() => return None,
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn connect(&self, cancellation: &Cancellation) -> std::result::Result<Connection, StoreState> {
        if let Some(connection) = self.fresh() {
            return Ok(connection);
        }
        let _connecting = self
            .wait_to_connect(cancellation)
            .ok_or(StoreState::Offline)?;
        if let Some(connection) = self.fresh() {
            return Ok(connection);
        }
        let generation = lock(&self.current).generation;
        let connected = self.new_connection();
        let mut current = lock(&self.current);
        if current.generation == generation {
            current.connection = connected.as_ref().ok().cloned();
        }
        connected
    }

    fn new_connection(&self) -> std::result::Result<Connection, StoreState> {
        let start = Instant::now();
        let connected = || -> Result<(PackageManager, ConnectResult)> {
            let manager: PackageManager = create(&MANAGER)?;
            // Came with WinGet 1.5, like everything about details and terms. Older ones answer searches as well, but nothing could
            // be installed.
            install_options()?.SetAcceptPackageAgreements(false)?;
            let behavior = CompositeSearchBehavior::RemotePackagesFromAllCatalogs;
            let connected = connect_to_list(&manager, behavior)?;
            Ok((manager, connected))
        };
        let (manager, connected) = connected().map_err(|error| {
            log::warn(format_args!("WinGet: {error}"));
            state_after(error.code())
        })?;
        lock(&self.packages).clear();
        if start.elapsed().as_secs() >= 5 {
            let seconds = start.elapsed().as_secs();
            log::info(format_args!("WinGet took {seconds} s to connect"));
        }
        let status = connected
            .Status()
            .unwrap_or(ConnectResultStatus::CatalogError);
        match (status, connected.PackageCatalog()) {
            (ConnectResultStatus::Ok, Ok(catalog)) => Ok(Connection {
                manager,
                catalog,
                since: Instant::now(),
            }),
            _ => {
                let error = connected.ExtendedErrorCode().unwrap_or_default();
                log::warn(format_args!(
                    "WinGet did not connect: {status:?}, {error:?}"
                ));
                // The terms of Microsoft's list. The one used here has none; should that change, they have to be shown before.
                Err(match status {
                    ConnectResultStatus::SourceAgreementsNotAccepted => StoreState::Blocked,
                    _ => StoreState::Offline,
                })
            }
        }
    }

    fn drop_connection(&self) {
        let mut current = lock(&self.current);
        current.connection = None;
        current.generation += 1;
    }

    /// True when the process of WinGet has ended, which it does when idle. Then nothing that came from it can be used any more.
    fn forget(&self, error: &Error) -> bool {
        let lost = [SERVER_UNAVAILABLE, CALL_FAILED, RPC_E_DISCONNECTED];
        let is_lost = lost.contains(&error.code());
        if is_lost {
            self.drop_connection();
            lock(&self.packages).clear();
        }
        is_lost
    }

    /// When the process of WinGet has ended meanwhile, everything is asked again once.
    fn ask<T: Send>(
        &self,
        question: impl Fn(&Connection) -> Result<T> + Send + Sync,
    ) -> std::result::Result<T, StoreError> {
        on_plain_thread(|| {
            for is_last in [false, true] {
                let Ok(connection) = self.connect(&Cancellation::default()) else {
                    break;
                };
                let start = Instant::now();
                let answer = question(&connection);
                if start.elapsed().as_secs() >= 5 {
                    let seconds = start.elapsed().as_secs();
                    log::info(format_args!("WinGet took {seconds} s to answer"));
                }
                match answer {
                    Ok(answer) => return Ok(answer),
                    Err(error) => {
                        log::warn(format_args!("WinGet: {error}"));
                        if !self.forget(&error) || is_last {
                            break;
                        }
                    }
                }
            }
            Err(StoreError::Unreachable)
        })
    }

    fn matches(
        &self,
        catalog: &PackageCatalog,
        options: &FindPackagesOptions,
    ) -> Result<IVectorView<MatchResult>> {
        let result = catalog.FindPackagesAsync(options)?.wait(Some(PATIENCE))?;
        match result.Status()? {
            FindPackagesResultStatus::Ok => result.Matches(),
            status => {
                self.drop_connection();
                Err(Error::new(E_FAIL, format!("could not search: {status:?}")))
            }
        }
    }

    /// Lists have no working enumerator across the border of the process, so they are read by index.
    fn packages(
        &self,
        catalog: &PackageCatalog,
        options: &FindPackagesOptions,
    ) -> Result<Vec<CatalogPackage>> {
        let matches = self.matches(catalog, options)?;
        let mut packages = Vec::new();
        for index in 0..matches.Size()? {
            let package = matches.GetAt(index)?.CatalogPackage()?;
            let id = package.Id()?.to_string();
            lock(&self.packages).insert(upper(&id), package.clone());
            packages.push(package);
        }
        Ok(packages)
    }

    fn apps(
        &self,
        catalog: &PackageCatalog,
        options: &FindPackagesOptions,
    ) -> Result<Vec<StoreApp>> {
        let packages = self.packages(catalog, options)?;
        packages.iter().map(describe).collect()
    }

    fn package(&self, catalog: &PackageCatalog, id: &str) -> Result<Option<CatalogPackage>> {
        let known = lock(&self.packages).get(&upper(id)).cloned();
        if known.is_some() {
            return Ok(known);
        }
        let options: FindPackagesOptions = create(&FIND_OPTIONS)?;
        select(&options, PackageMatchField::Id, id)?;
        for package in self.packages(catalog, &options)? {
            if upper(&package.Id()?.to_string()) == upper(id) {
                return Ok(Some(package));
            }
        }
        Ok(None)
    }

    fn installed_apps(&self, connection: &Connection) -> Result<Vec<StoreApp>> {
        let behavior = CompositeSearchBehavior::LocalCatalogs;
        let connected = connect_to_list(&connection.manager, behavior)?;
        let status = connected.Status()?;
        if status != ConnectResultStatus::Ok {
            return Err(Error::new(E_FAIL, format!("did not connect: {status:?}")));
        }
        let here = self.matches(&connected.PackageCatalog()?, &create(&FIND_OPTIONS)?)?;
        let mut found = Vec::new();
        // From this side it misses some that it does recognize from the other one, such as Discord. So the names of the rest are
        // looked up there.
        let rest: FindPackagesOptions = create(&FIND_OPTIONS)?;
        for index in 0..here.Size()? {
            let app = describe(&here.GetAt(index)?.CatalogPackage()?)?;
            // Without a counterpart in the public list the id is made from the place in the registry, "ARP\Machine\…", or from the
            // package, "MSIX\…".
            if !app.id.contains('\\') {
                found.push(app);
            } else if app.id.starts_with("ARP")
                && let Some(name) = clean(&app.name)
            {
                select(&rest, PackageMatchField::Name, &name)?;
            }
        }
        if rest.Selectors()?.Size()? > 0 {
            let there = self.apps(&connection.catalog, &rest)?.into_iter();
            found.extend(there.filter(|app| app.installed.is_some()));
        }
        let mut seen = HashSet::new();
        found.retain(|app| seen.insert(upper(&app.id)));
        found.sort_by(|a, b| compare_names(&a.name, &b.name));
        Ok(found)
    }

    fn try_install(
        &self,
        id: &str,
        accepted: &[StoreTerms],
        tell: &dyn Fn(StoreProgress),
        cancellation: &Cancellation,
    ) -> Result<StoreResult> {
        let Ok(Connection {
            manager, catalog, ..
        }) = self.connect(cancellation)
        else {
            return Ok(if cancellation.is_cancelled() {
                StoreResult::Cancelled
            } else {
                StoreResult::Failed(StoreError::Unreachable)
            });
        };
        let package = self.package(&catalog, id)?;
        let version = package
            .as_ref()
            .map(|p| optional(p.DefaultInstallVersion()));
        let (Some(package), Some(version)) = (&package, version.transpose()?.flatten()) else {
            return Ok(StoreResult::Failed(StoreError::Gone));
        };
        if terms(&version.GetCatalogPackageMetadata()?)? != accepted {
            return Ok(StoreResult::Failed(StoreError::TermsNotAccepted));
        }
        if cancellation.is_cancelled() {
            return Ok(StoreResult::Cancelled);
        }
        let options = install_options()?;
        options.SetAcceptPackageAgreements(!accepted.is_empty())?;
        log::info(format_args!("Installing {id} {}", version.Version()?));
        let work = manager.InstallPackageAsync(package, &options)?;
        let result = work::watch(&work, translate, tell, cancellation);
        // The next question should see the new app.
        self.drop_connection();
        let result = result?;
        let (status, installer) = (result.Status()?, result.InstallerErrorCode()?);
        let error = result.ExtendedErrorCode()?.0.cast_unsigned();
        log::info(format_args!(
            "Installing {id}: {status:?}, installer {installer}, 0x{error:08X}"
        ));
        let needs_restart = result.RebootRequired()? || is_restart(error, installer);
        Ok(if status == InstallResultStatus::Ok || needs_restart {
            StoreResult::Installed { needs_restart }
        } else {
            StoreResult::Failed(StoreError::explain(name_of(status), error, installer))
        })
    }
}

impl AppStore for WingetStore {
    fn open(&self) -> StoreState {
        on_plain_thread(|| {
            self.connect(&Cancellation::default())
                .map_or_else(|state| state, |_| StoreState::Ready)
        })
    }

    fn find(&self, ids: &[String]) -> std::result::Result<Vec<StoreApp>, StoreError> {
        self.ask(|connection| {
            let options: FindPackagesOptions = create(&FIND_OPTIONS)?;
            for id in ids {
                select(&options, PackageMatchField::Id, id)?;
            }
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            let found = self.apps(&connection.catalog, &options)?.into_iter();
            let mut found: HashMap<_, _> = found.map(|app| (upper(&app.id), app)).collect();
            Ok(ids
                .iter()
                .filter_map(|id| found.remove(&upper(id)))
                .collect())
        })
    }

    fn search(&self, text: &str) -> std::result::Result<Vec<StoreApp>, StoreError> {
        let text = text.trim();
        self.ask(|connection| {
            // WinGet sorts by id, and its list is cut off somewhere. So names are asked for first, and everything else fills up.
            let mut found = Vec::new();
            for field in [PackageMatchField::Name, PackageMatchField::CatalogDefault] {
                let options: FindPackagesOptions = create(&FIND_OPTIONS)?;
                let filter = filter(
                    field,
                    PackageFieldMatchOption::ContainsCaseInsensitive,
                    text,
                )?;
                options.Selectors()?.Append(&filter)?;
                options.SetResultLimit(100)?;
                found.extend(self.apps(&connection.catalog, &options)?);
            }
            Ok(order(found, text, MOST_RESULTS))
        })
    }

    fn installed(&self) -> std::result::Result<Vec<StoreApp>, StoreError> {
        self.ask(|connection| self.installed_apps(connection))
    }

    fn details(&self, id: &str) -> std::result::Result<Option<StoreDetails>, StoreError> {
        self.ask(|connection| {
            let Some(package) = self.package(&connection.catalog, id)? else {
                return Ok(None);
            };
            let Some(version) = optional(package.DefaultInstallVersion())? else {
                return Ok(None);
            };
            let about = version.GetCatalogPackageMetadata()?;
            let installer = optional(version.GetApplicableInstaller(&install_options()?))?;
            let Some(installer) = installer else {
                return Ok(None);
            };
            let id = package.Id()?.to_string();
            let text = |text: Result<HSTRING>| text.map(|text| clean(&text.to_string()));
            let website = text(about.PackageUrl())?;
            Ok(Some(StoreDetails {
                name: package.Name()?.to_string(),
                publisher: text(version.Publisher())?
                    .unwrap_or_else(|| id.split('.').next().unwrap_or(&id).to_owned()),
                version: version.Version()?.to_string(),
                description: text(about.ShortDescription())?,
                website: website.or(text(about.PublisherUrl())?),
                license: text(about.License())?,
                license_url: text(about.LicenseUrl())?,
                needs_admin: matches!(
                    installer.ElevationRequirement()?,
                    ElevationRequirement::ElevationRequired | ElevationRequirement::ElevatesSelf
                ) || installer.Scope()? == PackageInstallerScope::System,
                terms: terms(&about)?,
                id,
            }))
        })
    }

    fn install(
        &self,
        id: &str,
        accepted: &[StoreTerms],
        progress: &dyn Fn(StoreProgress),
        cancellation: &Cancellation,
    ) -> StoreResult {
        // The work goes on when a step was heard of, and not before.
        let (sender, steps) = mpsc::sync_channel(0);
        let (heard, was_heard) = mpsc::sync_channel(0);
        let result = thread::scope(|scope| {
            let work = scope.spawn(move || {
                let tell = |step| {
                    let _ = sender.send(step);
                    let _ = was_heard.recv();
                };
                self.try_install(id, accepted, &tell, cancellation)
            });
            for step in steps {
                progress(step);
                let _ = heard.send(());
            }
            work.join()
        });
        match result {
            Ok(Ok(result)) => result,
            Ok(Err(error)) => {
                self.forget(&error);
                if cancellation.is_cancelled() {
                    return StoreResult::Cancelled;
                }
                log::error(format_args!("Installing {id}: {error}"));
                let code = error.code().0.cast_unsigned();
                StoreResult::Failed(StoreError::explain("", code, 0))
            }
            Err(_) => StoreResult::Failed(StoreError::Unknown),
        }
    }

    fn set_up(&self) -> bool {
        use windows::Management::Deployment::{DeploymentOptions, PackageManager};
        let result = on_plain_thread(|| {
            let family = HSTRING::from("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
            let work = PackageManager::new()?.RegisterPackageByFamilyNameAndOptionalPackagesAsync(
                &family,
                None,
                DeploymentOptions::None,
                None,
                None,
            )?;
            let result = work.join()?;
            Ok::<_, Error>((result.IsRegistered()?, result.ErrorText()?))
        });
        match result {
            Ok((true, _)) => {
                log::info(format_args!("WinGet was set up"));
                true
            }
            Ok((false, text)) => {
                log::warn(format_args!("Setting up WinGet: {text}"));
                false
            }
            Err(error) => {
                log::warn(format_args!("Setting up WinGet: {error}"));
                false
            }
        }
    }
}

/// Windows does not find these classes by name for a program that is no package.
fn create<T: Interface>(class: &GUID) -> Result<T> {
    // A process with administrator rights is only given the WinGet of the user if it says that this is all right.
    const ALLOW_USER: CLSCTX = CLSCTX(0x0400_0000);
    // SAFETY: plain calls without anything to keep.
    let object: IInspectable = unsafe {
        let context = match IsUserAnAdmin().as_bool() {
            true => CLSCTX_LOCAL_SERVER | ALLOW_USER,
            false => CLSCTX_LOCAL_SERVER,
        };
        CoCreateInstance(class, None, context)?
    };
    object.cast()
}

/// The public list together with what is installed, so that every app also says whether it is already here.
fn connect_to_list(
    manager: &PackageManager,
    behavior: CompositeSearchBehavior,
) -> Result<ConnectResult> {
    let both: CreateCompositePackageCatalogOptions = create(&CATALOG_OPTIONS)?;
    let list = manager.GetPredefinedPackageCatalog(PredefinedPackageCatalog::OpenWindowsCatalog)?;
    both.Catalogs()?.Append(&list)?;
    both.SetCompositeSearchBehavior(behavior)?;
    let catalog = manager.CreateCompositePackageCatalog(&both)?;
    catalog.ConnectAsync()?.wait(Some(FIRST_PATIENCE))
}

/// The setup of the app shows its progress at most; it asks nothing, because nobody expects its window.
fn install_options() -> Result<InstallOptions> {
    let options: InstallOptions = create(&INSTALL_OPTIONS)?;
    options.SetPackageInstallMode(PackageInstallMode::Silent)?;
    options.SetPackageInstallScope(PackageInstallScope::Any)?;
    Ok(options)
}

fn filter(
    field: PackageMatchField,
    option: PackageFieldMatchOption,
    value: &str,
) -> Result<PackageMatchFilter> {
    let filter: PackageMatchFilter = create(&FILTER)?;
    filter.SetField(field)?;
    filter.SetOption(option)?;
    filter.SetValue(&HSTRING::from(value))?;
    Ok(filter)
}

/// Adds everything whose field is exactly this.
fn select(options: &FindPackagesOptions, field: PackageMatchField, value: &str) -> Result<()> {
    let option = PackageFieldMatchOption::EqualsCaseInsensitive;
    options.Selectors()?.Append(&filter(field, option, value)?)
}

/// Not the version that would be installed: WinGet downloads a file per app to know it, which takes up to a second each.
fn describe(package: &CatalogPackage) -> Result<StoreApp> {
    let installed = optional(package.InstalledVersion())?;
    let installed = installed.map(|version| version.Version()).transpose()?;
    Ok(StoreApp {
        id: package.Id()?.to_string(),
        name: package.Name()?.to_string(),
        installed: installed.map(|version| version.to_string()),
    })
}

/// Nothing arrives as an error that says all is well.
fn optional<T>(answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code().is_ok() => Ok(None),
        Err(error) => Err(error),
    }
}

fn terms(about: &CatalogPackageMetadata) -> Result<Vec<StoreTerms>> {
    let agreements = about.Agreements()?;
    let agreements = (0..agreements.Size()?).map(|index| agreements.GetAt(index));
    let terms = agreements.map(|agreement| {
        let agreement = agreement?;
        Ok(StoreTerms {
            title: clean(&agreement.Label()?.to_string()),
            text: clean(&agreement.Text()?.to_string()),
            url: clean(&agreement.Url()?.to_string()),
        })
    });
    terms.collect()
}

fn clean(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn state_after(error: HRESULT) -> StoreState {
    match error {
        REGDB_E_CLASSNOTREG => StoreState::Missing,
        E_NOINTERFACE => StoreState::Outdated,
        BY_POLICY => StoreState::Blocked,
        _ => StoreState::Offline,
    }
}

fn translate(progress: InstallProgress) -> StoreProgress {
    match progress.State {
        PackageInstallProgressState::Queued => StoreProgress::Waiting,
        PackageInstallProgressState::Downloading => {
            #[expect(clippy::cast_precision_loss, reason = "only for a bar")]
            let share = progress.BytesDownloaded as f64 / progress.BytesRequired as f64;
            // Without a total nobody knows.
            let share = (progress.BytesRequired > 0).then(|| share.clamp(0.0, 1.0));
            StoreProgress::Downloading(share.map(|share| (share * 100.0).round() / 100.0))
        }
        PackageInstallProgressState::Installing => StoreProgress::Installing,
        _ => StoreProgress::Finishing,
    }
}

/// As the rules for the errors know them.
fn name_of(status: InstallResultStatus) -> &'static str {
    match status {
        InstallResultStatus::BlockedByPolicy => "BlockedByPolicy",
        InstallResultStatus::DownloadError => "DownloadError",
        InstallResultStatus::NoApplicableInstallers => "NoApplicableInstallers",
        InstallResultStatus::NoApplicableUpgrade => "NoApplicableUpgrade",
        InstallResultStatus::PackageAgreementsNotAccepted => "PackageAgreementsNotAccepted",
        _ => "",
    }
}
