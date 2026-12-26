use super::links::LINK_TARGET;
use super::text::take;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IShellItem2, SHCNE_CREATE, SHCNF_PATHW, SHChangeNotify, SHCreateItemFromIDList,
    SHGetNameFromIDList, SHOpenFolderAndSelectItems, SHParseDisplayName, SIGDN_NORMALDISPLAY,
};
use windows::core::{HSTRING, Result};

/// The place of something in the world of the shell, which also has things that are no files. Needs an
/// [`Apartment`](super::Apartment).
pub struct ItemList(*mut ITEMIDLIST);

// SAFETY: plain data that nobody changes, and every thread may free it.
unsafe impl Send for ItemList {}
// SAFETY: as above.
unsafe impl Sync for ItemList {}

impl Drop for ItemList {
    fn drop(&mut self) {
        // SAFETY: made for us by `parse`.
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

impl ItemList {
    /// A path, or a name like `shell:AppsFolder\…`. An error when there is no such thing.
    pub fn parse(name: &str) -> Result<Self> {
        let mut list = std::ptr::null_mut();
        // SAFETY: the name lives as long as the call, and there is room for the answer.
        unsafe { SHParseDisplayName(&HSTRING::from(name), None::<&IBindCtx>, &mut list, 0, None) }?;
        Ok(Self(list))
    }

    pub(crate) fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0
    }

    /// The program that an item of the Apps folder starts. `None` for apps from the Store.
    pub fn link_target(&self) -> Option<String> {
        // SAFETY: the list is a whole one, and `take` frees the text.
        take(unsafe {
            let item: IShellItem2 = SHCreateItemFromIDList(self.0).ok()?;
            item.GetString(&LINK_TARGET).ok()?
        })
    }

    pub fn display_name(&self) -> Option<String> {
        // SAFETY: as above.
        take(unsafe { SHGetNameFromIDList(self.0, SIGDN_NORMALDISPLAY) }.ok()?)
    }

    /// Opens the folder it is in, and selects it.
    pub fn select_in_explorer(&self) -> Result<()> {
        // SAFETY: the list is a whole one.
        unsafe { SHOpenFolderAndSelectItems(self.0, None, 0) }
    }
}

/// So that Explorer shows it at once.
pub(crate) fn tell_of_new_file(path: &str) {
    let path = HSTRING::from(path);
    // SAFETY: the flag says that this is the address of a text, which lives as long as the call.
    unsafe { SHChangeNotify(SHCNE_CREATE, SHCNF_PATHW, Some(path.as_ptr().cast()), None) }
}
