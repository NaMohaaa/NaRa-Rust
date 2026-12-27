//! "Burn it": reads what belongs to an app, runs its own uninstaller, and removes what is left and was chosen. The rules are in
//! `nara_core::uninstalling`; everything here only does what they allow.

mod folder_size;
mod installer;
mod mentions;
mod pc_reader;
mod pc_view;
mod places;
mod recycler;
mod registry_remover;
mod running;
mod space_meter;
mod store_apps;
#[cfg(test)]
mod tests;

pub use folder_size::measure as folder_size;
pub use pc_view::WindowsPc;
pub use places::UninstallPlaces;
pub use running::RunningProgram;
pub use space_meter::SpaceMeter;

use crate::launching;
use crate::launching::executor::{Request, What, execute};
use crate::system::{compare_names, is_gone_for_good, on_shell_thread, parent, system_folder};
use nara_core::chars::same_ignoring_case;
use nara_core::discovery::{is_under, same_path};
use nara_core::launching::LaunchError;
use nara_core::model::{AppEntry, Moment};
use nara_core::storage::Paths;
use nara_core::uninstalling::{
    Command, Leftover, LeftoverKind, Leftovers, PcView, Plan, Planner, Reason, Removal,
    RemovedItem, UninstallError, WhyStayed,
};
use nara_core::{Cancellation, log};
use recycler::Fate;
use registry_remover::RegistryRemover;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use time::macros::format_description;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Every call waits until it is done, so none belongs on the thread of the window.
#[derive(Clone)]
pub struct Uninstaller(Arc<Inner>);

struct Inner {
    places: UninstallPlaces,
    registry: RegistryRemover,
    pc: Box<dyn PcView + Send + Sync>,
    system_folder: String,
}

impl Inner {
    fn planner(&self) -> Planner<'_> {
        Planner {
            places: &self.places.folders,
            registry: &self.places.registry,
            pc: &*self.pc,
            system_folder: &self.system_folder,
            names: &compare_names,
        }
    }

    /// Asked for each file and folder immediately before it goes.
    fn check(&self, item: &Leftover, plan: &Plan) -> Option<WhyStayed> {
        if item.kind != LeftoverKind::Shortcut {
            return self
                .planner()
                .refuse_now(item, plan)
                .map(WhyStayed::Refused);
        }
        let places = &self.places;
        let is_below = |folder: &String| is_under(&item.path, folder);
        let is_in = |folder: &String| parent(&item.path).is_some_and(|f| same_path(&f, folder));
        let is_known = places.shortcut_folders.iter().any(is_below)
            || places.flat_shortcut_folders.iter().any(is_in);
        let is_shortcut = is_known && pc_reader::shortcut(&item.path).is_some();
        (!is_shortcut).then_some(WhyStayed::Refused(Reason::Unclear))
    }
}

fn is_gone(item: &Leftover) -> bool {
    if item.kind.is_registry() {
        !registry_remover::exists(item)
    } else {
        is_gone_for_good(&item.path)
    }
}

impl Uninstaller {
    pub fn new(paths: &Paths) -> Self {
        let places = UninstallPlaces::of_this_pc(paths);
        let registry = RegistryRemover::new(places.registry.clone());
        Self::with(places, registry)
    }

    fn with(places: UninstallPlaces, registry: RegistryRemover) -> Self {
        Self(Arc::new(Inner {
            places,
            registry,
            pc: Box::new(WindowsPc),
            system_folder: system_folder(),
        }))
    }

    // ---- Only reading -----------------------------------------------------------------------------

    /// Several apps from one reading of the PC, in the same order. Each comes with the name that the user gave it.
    pub fn plans(&self, which: &[(&AppEntry, &str)], all: &[AppEntry]) -> Vec<Plan> {
        on_shell_thread(|| {
            let facts = pc_reader::read(&self.0.places, all.to_vec());
            let planner = self.0.planner();
            let plans = which.iter();
            plans
                .map(|(entry, name)| planner.plan(entry, name, &facts))
                .collect()
        })
    }

    /// The same, with what would be offered if the app were removed now.
    pub fn previews(
        &self,
        which: &[(&AppEntry, &str)],
        all: &[AppEntry],
    ) -> Vec<(Plan, Leftovers)> {
        on_shell_thread(|| {
            let facts = pc_reader::read(&self.0.places, all.to_vec());
            let planner = self.0.planner();
            let plans = which
                .iter()
                .map(|(entry, name)| planner.plan(entry, name, &facts));
            plans
                .map(|plan| {
                    let leftovers = planner.leftovers(&plan, &facts);
                    (plan, leftovers)
                })
                .collect()
        })
    }

    /// What would be offered if the app were removed now.
    pub fn leftovers(&self, plan: &Plan) -> Leftovers {
        on_shell_thread(|| self.leftovers_now(plan))
    }

    fn leftovers_now(&self, plan: &Plan) -> Leftovers {
        let facts = pc_reader::read(&self.0.places, Vec::new());
        self.0.planner().leftovers(plan, &facts)
    }

    pub fn is_still_installed(&self, plan: &Plan) -> bool {
        let records = pc_reader::records(&self.0.places);
        self.0.planner().is_still_installed(plan, &records)
    }

    // ---- The app's own uninstaller ----------------------------------------------------------------

    /// Starts it the way Windows would, and does not wait for it: many hand over to a copy of themselves, so its end says nothing.
    pub fn start_uninstaller(&self, plan: &Plan, is_quiet: bool) -> Result<(), UninstallError> {
        let command = plan.command.as_ref();
        let command = command.ok_or_else(|| UninstallError::NoUninstaller(plan.name.clone()))?;
        let quiet = is_quiet.then(|| self.quiet_command(plan)).flatten();
        let command = quiet.as_ref().unwrap_or(command);
        let target = &command.target;
        let scheme = target.split(':').next().unwrap_or("");
        if command.is_address && !launching::has_handler(scheme) {
            return Err(UninstallError::NoInstaller(plan.name.clone()));
        }
        let arguments = command.arguments.as_deref();
        log::info(format_args!(
            "Uninstalling {}: {target} {}",
            plan.name,
            arguments.unwrap_or("")
        ));
        let folder = parent(target).filter(|_| !command.is_address);
        let result = on_shell_thread(|| {
            // It asks for administrator rights itself when it needs them.
            execute(&Request {
                what: What::Name(target),
                arguments,
                folder: folder.as_deref(),
                as_admin: false,
                window: SW_SHOWNORMAL,
            })
            .map_err(|error| launching::failure(&error, target, false))
        });
        result.map_err(|error: LaunchError| {
            log::warn(format_args!("It did not start: {error:?}"));
            UninstallError::NotStarted(error)
        })
    }

    /// `None` when it cannot do its work without asking anything.
    fn quiet_command(&self, plan: &Plan) -> Option<Command> {
        let (visible, record) = (plan.command.as_ref()?, plan.records.first()?);
        let is_file = |path: &str| self.0.pc.is_file(path);
        let quiet = Command::quiet(visible, record, &self.0.system_folder, &is_file);
        (quiet != *visible).then_some(quiet)
    }

    pub fn runs_by_itself(&self, plan: &Plan) -> bool {
        self.quiet_command(plan).is_some()
    }

    /// Removes an app from the Store for this user, as the Start menu does.
    pub fn remove_store_app(&self, plan: &Plan) -> Result<(), UninstallError> {
        store_apps::remove(plan)
    }

    // ---- Leftovers --------------------------------------------------------------------------------

    /// Programs that run from what is about to be removed.
    pub fn running(&self, chosen: &[Leftover]) -> Vec<RunningProgram> {
        let mut found: Vec<RunningProgram> = Vec::new();
        for program in homes(chosen).flat_map(running::from) {
            if !found.iter().any(|known| known.id == program.id) {
                found.push(program);
            }
        }
        found
    }

    /// Asks them to close, waits, and ends those that do not. Returns what still runs.
    pub fn close(&self, chosen: &[Leftover], patience: Duration) -> Vec<RunningProgram> {
        homes(chosen)
            .flat_map(|home| running::close(home, patience))
            .collect()
    }

    /// Files and folders go to the Recycle Bin; entries of the registry are saved and then deleted. Nothing goes that the rules do
    /// not allow at that moment. `is_attended` tells whether somebody is there to answer questions of Windows.
    pub fn remove(
        &self,
        plan: &Plan,
        chosen: &[Leftover],
        owner: Option<isize>,
        is_attended: bool,
    ) -> Removal {
        on_shell_thread(|| self.remove_now(plan, chosen, owner, is_attended))
    }

    fn remove_now(
        &self,
        plan: &Plan,
        chosen: &[Leftover],
        owner: Option<isize>,
        is_attended: bool,
    ) -> Removal {
        // The list that the user saw may be minutes old. So it is made again, and only what is still on it can go.
        let allowed = self.leftovers_now(plan).items;
        let is_allowed = |item: &Leftover| allowed.iter().any(|a| a.is_same_thing(item));
        let mut fates: Vec<Option<Fate>> = chosen
            .iter()
            .map(|item| match item {
                item if is_allowed(item) => None,
                item if is_gone(item) => Some(Fate::Gone(None)),
                _ => Some(Fate::Stays(WhyStayed::Changed)),
            })
            .collect();

        self.recycle(plan, chosen, &mut fates, owner, is_attended);
        let has_folder_stayed = chosen
            .iter()
            .zip(&fates)
            .any(|(item, fate)| is_home(item) && matches!(fate, Some(Fate::Stays(_))));
        if has_folder_stayed {
            for (item, fate) in chosen.iter().zip(&mut fates) {
                if fate.is_none() && item.kind != LeftoverKind::SoftwareKey {
                    *fate = Some(Fate::Stays(WhyStayed::FolderStays));
                }
            }
        }
        let entries: Vec<_> = (0..chosen.len()).filter(|&i| fates[i].is_none()).collect();
        let backup = (!entries.is_empty()).then(|| self.new_backup_folder(&plan.name));
        if let Some(backup) = &backup {
            let items: Vec<_> = entries.iter().map(|&i| &chosen[i]).collect();
            let results = self.0.registry.remove(&items, backup);
            for (index, why) in entries.into_iter().zip(results) {
                fates[index] = Some(why.map_or(Fate::Gone(None), Fate::Stays));
            }
        }

        let items: Vec<_> = chosen
            .iter()
            .zip(fates)
            .map(|(item, fate)| {
                let (why_stayed, in_bin) = match fate {
                    Some(Fate::Gone(place)) => (None, place),
                    Some(Fate::Stays(why)) => (Some(why), None),
                    None => (Some(WhyStayed::NotAllowed), None),
                };
                log::info(format_args!(
                    "Uninstall {}: {:?} {} {} {}",
                    plan.name,
                    item.kind,
                    item.path,
                    item.value_name.as_deref().unwrap_or(""),
                    why_stayed.map_or("removed", |why| why
                        .text(nara_core::language::Language::English)),
                ));
                RemovedItem {
                    item: item.clone(),
                    why_stayed,
                    in_bin,
                }
            })
            .collect();
        let home = items.iter().find(|removed| {
            removed.item.kind == LeftoverKind::InstallFolder && removed.why_stayed.is_none()
        });
        Removal {
            mentions: home.map_or_else(Vec::new, |home| mentions::of(&home.item.path)),
            backup_folder: backup.filter(|folder| has_saved(folder, &items)),
            items,
        }
    }

    /// Settles what is a file or folder and has no fate yet.
    fn recycle(
        &self,
        plan: &Plan,
        chosen: &[Leftover],
        fates: &mut [Option<Fate>],
        owner: Option<isize>,
        is_attended: bool,
    ) {
        let is_open =
            |(item, fate): &(&Leftover, &Option<Fate>)| fate.is_none() && !item.kind.is_registry();
        let files = chosen.iter().zip(fates.iter()).filter(is_open);
        let files: Vec<Leftover> = files.map(|(item, _)| item.clone()).collect();
        let paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
        let (inner, plan) = (Arc::clone(&self.0), plan.clone());
        let check: recycler::Check = Rc::new(move |path| {
            let file = files.iter().find(|f| same_ignoring_case(&f.path, path));
            match file {
                Some(file) => inner.check(file, &plan),
                None => Some(WhyStayed::Refused(Reason::Unclear)),
            }
        });
        let mut results = recycler::recycle(&paths, &check, owner, is_attended);
        for (item, fate) in chosen.iter().zip(fates) {
            if fate.is_none() && !item.kind.is_registry() {
                *fate = Some(results.take(&item.path));
            }
        }
    }

    fn new_backup_folder(&self, app: &str) -> String {
        let form = format_description!("[year]-[month]-[day] [hour][minute]");
        let now = Moment::now().on_this_pc().wall().format(&form);
        let name = format!(
            r"{}\{} {}",
            self.0.places.backup_folder,
            registry_remover::file_name(app),
            now.unwrap_or_default()
        );
        let numbered = (2..).map(|number| format!("{name} ({number})"));
        let mut names = std::iter::once(name.clone()).chain(numbered);
        // Here an answer that cannot be had counts as free: Documents can be on a server that is away, and then every name would be
        // taken. Making the folder fails after that, and nothing is removed.
        names
            .find(|name| std::fs::symlink_metadata(name).is_err())
            .unwrap_or(name)
    }
}

/// Two uninstallers of Windows Installer at once do not work, and one that runs by itself would not say so. False when it was cancelled.
pub fn wait_for_windows_installer(cancellation: &Cancellation) -> bool {
    installer::wait(Duration::from_secs(120), cancellation)
}

/// Something was saved if an entry could go. Without that there may be an empty folder, which nobody needs.
fn has_saved(folder: &str, items: &[RemovedItem]) -> bool {
    let is_entry =
        |removed: &RemovedItem| removed.item.kind.is_registry() && removed.why_stayed.is_none();
    if !std::path::Path::new(folder).is_dir() {
        return false;
    }
    // An empty folder goes; one with something in it stays, because this never removes more than that.
    items.iter().any(is_entry) || {
        let _ = std::fs::remove_dir(folder);
        false
    }
}

/// Without it, shortcuts and entries lead nowhere.
fn is_home(item: &Leftover) -> bool {
    matches!(
        item.kind,
        LeftoverKind::InstallFolder | LeftoverKind::ProgramFile
    )
}

/// Where programs would run from.
fn homes(chosen: &[Leftover]) -> impl Iterator<Item = &str> {
    let programs = chosen.iter().filter(|item| is_home(item));
    programs.map(|item| item.path.as_str())
}
