use super::items::ItemList;
use super::text::{Buffer, as_path, expand, load_indirect, take};
use crate::launching::is_packaged;
use nara_core::chars::rest_ignoring_case;
use nara_core::log;
use nara_core::model::looks_like_uri;
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_LOCAL, MsiGetComponentPathW, MsiGetShortcutTargetW,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::{VT_BSTR, VT_LPWSTR};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    IShellLinkDataList, IShellLinkW, SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING,
    SLDF_HAS_DARWINID, SLGP_RAWPATH, SLR_NO_UI, SLR_NOUPDATE, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface, Result};

const ROOM: usize = 4096;
/// The Apps folder, as it is written in the name of an item in it.
const APPS_FOLDER: &str = r"::{4234D49B-0245-4DF3-B780-3893943456E1}\";

const fn key(fmtid: u128, pid: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(fmtid),
        pid,
    }
}

const APP_USER_MODEL: u128 = 0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3;
pub(crate) const APP_ID: PROPERTYKEY = key(APP_USER_MODEL, 5);
pub(crate) const PACKAGE_FOLDER: PROPERTYKEY = key(APP_USER_MODEL, 15);
pub(crate) const PACKAGE_FAMILY: PROPERTYKEY = key(APP_USER_MODEL, 17);
pub(crate) const LINK_TARGET: PROPERTYKEY = key(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25, 2);
pub(crate) const LINK_ARGUMENTS: PROPERTYKEY = key(0x436F2667_14E2_4FEB_B30A_146C53B5B674, 100);

/// What a shortcut says, with its variables filled in. Nothing here was looked up on the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    /// The full path of a file or folder.
    pub target: Option<String>,
    /// Instead of a path, when it opens an address.
    pub uri: Option<String>,
    /// Instead of both, the name of a place of the shell: `::{26EE0668-…}`.
    pub shell_target: Option<String>,
    pub arguments: Option<String>,
    pub working_directory: Option<String>,
    pub description: Option<String>,
    pub icon_path: Option<String>,
    pub icon_index: i32,
    pub aumid: Option<String>,
    /// From Windows Installer, which knows the program; the shortcut itself names only an icon.
    pub is_advertised: bool,
}

/// Reads a shortcut with the help of the shell, so that paths in every script work. It is never "resolved": that can search the
/// disk, sign in to a server or show a window. Needs an [`Apartment`](super::Apartment). `None` when it cannot be read.
pub fn read_link(path: &str) -> Option<Link> {
    open_link(path)
        .and_then(|link| read(path, &link))
        .inspect_err(|e| log::warn(format_args!("Unreadable shortcut {path}: {e}")))
        .ok()
}

fn open_link(path: &str) -> Result<IShellLinkW> {
    // SAFETY: a plain request for an object; on a thread without an apartment it fails.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
    let file: IPersistFile = link.cast()?;
    // SAFETY: the path lives as long as the call.
    unsafe { file.Load(&HSTRING::from(path), STGM_READ) }?;
    Ok(link)
}

fn read(path: &str, link: &IShellLinkW) -> Result<Link> {
    // SAFETY: a call without arguments.
    let flags = unsafe { link.cast::<IShellLinkDataList>()?.GetFlags() }.unwrap_or(0);
    let is_advertised = flags & SLDF_HAS_DARWINID.0.cast_unsigned() != 0;
    let advertised = is_advertised.then(|| advertised_target(path)).flatten();

    let ask = |question: &dyn Fn(&mut [u16]) -> Result<()>| {
        let mut buffer = Buffer::new(ROOM);
        let result = question(buffer.space());
        buffer.after(result)
    };
    let store: IPropertyStore = link.cast()?;
    let raw_path = SLGP_RAWPATH.0.cast_unsigned();
    let nowhere = std::ptr::null_mut::<WIN32_FIND_DATAW>();
    // SAFETY: the buffer knows its length, and the details of the file may be left out.
    let written = ask(&|to| unsafe { link.GetPath(to, nowhere, raw_path) });
    let mut target = advertised
        .or_else(|| written.and_then(|path| expand(&path)))
        .or_else(|| as_path(&property(&store, &LINK_TARGET)?));
    let mut aumid = property(&store, &APP_ID);
    let (mut uri, mut shell_target) = (None, None);
    if let (None, Some(name)) = (&target, name_of_item(link)) {
        // Shortcuts made from the id itself give back the bare id.
        let app = rest_ignoring_case(&name, APPS_FOLDER);
        if let Some(app) = app.or_else(|| is_packaged(&name).then_some(&name)) {
            aumid.get_or_insert_with(|| app.to_owned());
        } else if let Some(file) = as_path(&name) {
            target = Some(file);
        } else if looks_like_uri(&name) {
            uri = Some(name);
        } else {
            shell_target = Some(name);
        }
    }

    let mut icon_index = 0;
    let mut icon = Buffer::new(ROOM);
    // SAFETY: the buffer knows its length.
    let result = unsafe { link.GetIconLocation(icon.space(), &mut icon_index) };
    let icon_path = icon.after(result).and_then(|icon| path_or_text(&icon));
    // SAFETY: the buffers know their length.
    let description = ask(&|to| unsafe { link.GetDescription(to) });
    // SAFETY: as above.
    let folder = ask(&|to| unsafe { link.GetWorkingDirectory(to) });
    Ok(Link {
        target,
        uri,
        shell_target,
        // SAFETY: as above.
        arguments: ask(&|to| unsafe { link.GetArguments(to) }),
        working_directory: folder.and_then(|folder| path_or_text(&folder)),
        description: description.and_then(|text| {
            if text.starts_with('@') {
                load_indirect(&text)
            } else {
                Some(text)
            }
        }),
        icon_index: if icon_path.is_some() { icon_index } else { 0 },
        icon_path,
        aumid,
        is_advertised,
    })
}

/// Some installers write slashes the wrong way round.
fn path_or_text(text: &str) -> Option<String> {
    as_path(text).or_else(|| expand(text))
}

/// The full name of the item that a shortcut leads to, also when it is not a file.
fn name_of_item(link: &IShellLinkW) -> Option<String> {
    // SAFETY: the list is ours to free, which happens below.
    let list = unsafe { link.GetIDList() }.ok().filter(|l| !l.is_null())?;
    // SAFETY: the list was just made; `take` frees the name.
    let name = unsafe { SHGetNameFromIDList(list, SIGDN_DESKTOPABSOLUTEPARSING) };
    // SAFETY: not used any more.
    unsafe { CoTaskMemFree(Some(list.cast())) };
    take(name.ok()?)
}

/// The code of the product that such a shortcut belongs to. `None` when Windows Installer did not make it.
pub(crate) fn installer_product(shortcut: &str) -> Option<String> {
    installer_ids(shortcut).map(|(product, _)| product)
}

/// Its product and component.
fn installer_ids(shortcut: &str) -> Option<(String, String)> {
    let (mut product, mut feature, mut component) =
        (Buffer::new(39), Buffer::new(39), Buffer::new(39));
    // SAFETY: the function wants room for 39 characters each.
    let result = unsafe {
        let (product, feature) = (Some(product.pointer()), Some(feature.pointer()));
        let shortcut = HSTRING::from(shortcut);
        MsiGetShortcutTargetW(&shortcut, product, feature, Some(component.pointer()))
    };
    if result != 0 {
        return None;
    }
    Some((product.text()?, component.text()?))
}

/// Asks Windows Installer which file such a shortcut starts. Only looks into its list, and never starts a repair.
fn advertised_target(shortcut: &str) -> Option<String> {
    let (product, component) = installer_ids(shortcut)?;
    let mut path = Buffer::new(1024);
    let mut length = path.length();
    // SAFETY: the buffer is as long as `length` says.
    let state = unsafe {
        let (product, component) = (HSTRING::from(product), HSTRING::from(component));
        MsiGetComponentPathW(
            &product,
            &component,
            Some(path.pointer()),
            Some(&mut length),
        )
    };
    (state == INSTALLSTATE_LOCAL)
        .then(|| as_path(&path.text()?))
        .flatten()
}

/// A text among the properties of something. `None` when it is missing or is no text.
pub(crate) fn property(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the key lives as long as the call.
    let value: PROPVARIANT = unsafe { store.GetValue(key) }.ok()?;
    if !matches!(value.vt(), VT_LPWSTR | VT_BSTR) {
        return None;
    }
    // SAFETY: it reads the value and makes a copy, which `take` frees.
    take(unsafe { PropVariantToStringAlloc(&value) }.ok()?)
}

/// Lets Windows look for a program that was moved, for a second at most and without showing anything. The shortcut stays as it is.
pub(crate) fn resolve_link(path: &str) -> Option<String> {
    const LIMIT: u32 = 1000;
    let link = open_link(path).ok()?;
    let how = SLR_NO_UI.0.cast_unsigned() | SLR_NOUPDATE.0.cast_unsigned() | LIMIT << 16;
    let mut found = Buffer::new(ROOM);
    // SAFETY: no window is needed when none may be shown, and the buffer knows its length.
    let result = unsafe {
        // It also "succeeds" when it found nothing.
        link.Resolve(HWND::default(), how).ok()?;
        link.GetPath(found.space(), std::ptr::null_mut(), 0)
    };
    found.after(result)
}

/// Where a shortcut leads.
pub enum LinkTarget<'a> {
    Path(&'a str),
    Item(&'a ItemList),
}

/// A shortcut to be written.
pub struct LinkWriter<'a> {
    pub target: LinkTarget<'a>,
    pub arguments: Option<&'a str>,
    pub working_directory: Option<&'a str>,
    pub description: Option<&'a str>,
    pub icon: Option<(&'a str, i32)>,
}

impl LinkWriter<'_> {
    /// Needs an [`Apartment`](super::Apartment).
    pub fn save(&self, path: &str) -> Result<()> {
        // SAFETY: a plain request for an object.
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
        let text = |text: &str| HSTRING::from(text);
        // SAFETY: every text lives as long as the call that gets it.
        unsafe {
            match self.target {
                LinkTarget::Path(path) => link.SetPath(&text(path))?,
                LinkTarget::Item(item) => link.SetIDList(item.as_ptr())?,
            }
            if let Some(arguments) = self.arguments {
                link.SetArguments(&text(arguments))?;
            }
            if let Some(folder) = self.working_directory {
                link.SetWorkingDirectory(&text(folder))?;
            }
            if let Some(description) = self.description {
                // The shell refuses more.
                link.SetDescription(&text(nara_core::chars::first(description, 250)))?;
            }
            if let Some((icon, index)) = self.icon {
                link.SetIconLocation(&text(icon), index)?;
            }
            link.cast::<IPersistFile>()?.Save(&text(path), true)
        }
    }
}
