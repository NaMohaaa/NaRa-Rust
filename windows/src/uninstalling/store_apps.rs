//! Apps from the Store. Windows itself removes them.

use crate::system::Folder;
use nara_core::log;
use nara_core::uninstalling::{Plan, UninstallError, is_windows_package};
use std::path::Path;
use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;
use windows::core::{HSTRING, Result};

/// The packages of this user, without what several apps share.
fn packages(manager: &PackageManager, family: &str) -> Result<Vec<Package>> {
    let family = HSTRING::from(family);
    let all = manager.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &family)?;
    let is_app = |package: &Package| {
        !package.IsFramework().unwrap_or(true) && !package.IsResourcePackage().unwrap_or(true)
    };
    Ok(all.into_iter().filter(is_app).collect())
}

pub fn remove(plan: &Plan) -> std::result::Result<(), UninstallError> {
    let family = plan.package_family.as_deref();
    let family = family.filter(|family| !is_windows_package(family));
    let family = family.ok_or(UninstallError::PartOfWindows)?;
    let name = || plan.name.clone();
    let failed = |error: windows::core::Error| {
        log::warn(format_args!("Could not remove {family}: {error}"));
        UninstallError::Failed(name())
    };
    let manager = PackageManager::new().map_err(failed)?;
    let packages = packages(&manager, family).map_err(failed)?;
    if packages.is_empty() {
        return Err(UninstallError::NotInstalled(name()));
    }
    for package in &packages {
        if package.SignatureKind().map_err(failed)? == PackageSignatureKind::System {
            return Err(UninstallError::IsPartOfWindows(name()));
        }
    }
    for package in &packages {
        let full_name = package.Id().and_then(|id| id.FullName()).map_err(failed)?;
        let result = manager.RemovePackageAsync(&full_name);
        let result = result.and_then(|work| work.join()).map_err(failed)?;
        if let Err(error) = result.ExtendedErrorCode().and_then(|code| code.ok()) {
            let text = result.ErrorText().unwrap_or_default();
            log::warn(format_args!("Could not remove {full_name}: {error} {text}"));
            return Err(UninstallError::Refused(name()));
        }
    }
    log::info(format_args!("Removed the Store app {family}"));
    Ok(())
}

/// The folders of the program and of its data.
pub fn places(family: &str) -> Vec<String> {
    let packages = PackageManager::new().and_then(|manager| packages(&manager, family));
    let folders = packages.unwrap_or_default().into_iter();
    let folders = folders.filter_map(|p| p.InstalledPath().ok().map(|path| path.to_string()));
    let mut folders: Vec<_> = folders.filter(|path| !path.is_empty()).collect();
    if !folders.is_empty()
        && let Some(local) = Folder::LocalAppData.path()
    {
        let data = format!(r"{local}\Packages\{family}");
        folders.extend(Some(data).filter(|data| Path::new(data).is_dir()));
    }
    folders
}
