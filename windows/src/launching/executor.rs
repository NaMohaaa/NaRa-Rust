use super::environment;
use crate::system::ItemList;
use nara_core::chars::is_blank;
use std::ffi::c_void;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{E_NOINTERFACE, ERROR_FILE_NOT_FOUND, HINSTANCE, HWND};
use windows::Win32::System::Com::{IServiceProvider, IServiceProvider_Impl};
use windows::Win32::System::JobObjects::{
    IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOBOBJECT_BASIC_LIMIT_INFORMATION,
    JobObjectBasicLimitInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, GetCurrentProcess, GetCurrentProcessId,
};
use windows::Win32::UI::Shell::{
    ICreateProcessInputs, ICreatingProcess, ICreatingProcess_Impl, SEE_MASK_FLAG_HINST_IS_SITE,
    SEE_MASK_FLAG_LOG_USAGE, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
    SEE_MASK_NOCLOSEPROCESS, SEE_MASK_UNICODE, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId,
    SHOW_WINDOW_CMD,
};
use windows::core::{
    BOOL, GUID, HSTRING, IUnknownImpl, Interface, PCWSTR, Ref, Result, implement, w,
};

pub enum What<'a> {
    /// A path, an address, or a name that Windows looks up.
    Name(&'a str),
    Item(&'a ItemList),
}

pub struct Request<'a> {
    pub what: What<'a>,
    pub arguments: Option<&'a str>,
    pub folder: Option<&'a str>,
    pub as_admin: bool,
    pub window: SHOW_WINDOW_CMD,
}

/// Opens something through the same door as Explorer, so that UAC, SmartScreen, file types and Store apps all work.
pub fn execute(request: &Request<'_>) -> Result<()> {
    open(request, false).map(drop)
}

/// The same for somebody who wants to wait for the end. `None` when Windows gave it to a program that already runs.
pub fn start(request: &Request<'_>) -> Result<Option<OwnedHandle>> {
    open(request, true)
}

fn open(request: &Request<'_>, wants_process: bool) -> Result<Option<OwnedHandle>> {
    // SAFETY: a plain call. The new window may only come to the front when whoever is there allows it.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    environment::tidy();

    let text = |text: Option<&str>| {
        text.filter(|text| !is_blank(Some(text)))
            .map(HSTRING::from)
            .unwrap_or_default()
    };
    let (arguments, folder) = (text(request.arguments), text(request.folder));
    // No text at all is not the same as an empty one.
    let pointer = |text: &HSTRING| {
        if text.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(text.as_ptr())
        }
    };
    let name = match request.what {
        What::Name(name) => HSTRING::from(name),
        What::Item(_) => HSTRING::new(),
    };
    // This thread ends right afterwards, so nothing may be left running on it.
    let mut how =
        SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_UNICODE | SEE_MASK_FLAG_LOG_USAGE;
    if wants_process {
        how |= SEE_MASK_NOCLOSEPROCESS;
    }
    let mut item = std::ptr::null_mut::<c_void>();
    if let What::Item(list) = request.what {
        how |= SEE_MASK_INVOKEIDLIST;
        item = list.as_ptr().cast_mut().cast();
    }
    let site: Option<IServiceProvider> = is_in_open_job().then(|| Site.into());
    if site.is_some() {
        how |= SEE_MASK_FLAG_HINST_IS_SITE;
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: how,
        hwnd: own_window_in_front(),
        lpVerb: if request.as_admin {
            w!("runas")
        } else {
            PCWSTR::null()
        },
        lpFile: pointer(&name),
        lpParameters: pointer(&arguments),
        lpDirectory: pointer(&folder),
        nShow: request.window.0,
        hInstApp: HINSTANCE(
            site.as_ref()
                .map_or(std::ptr::null_mut(), Interface::as_raw),
        ),
        lpIDList: item,
        ..Default::default()
    };
    // SAFETY: the size is right, and every text, the list and the site live longer than the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|error| {
        // It can fail without saying why.
        if error.code().is_ok() {
            ERROR_FILE_NOT_FOUND.into()
        } else {
            error
        }
    })?;
    let process = info.hProcess.0;
    // SAFETY: Windows only gives a handle when it was asked for, and then it is ours to close.
    let process = (wants_process && !process.is_null())
        .then(|| unsafe { OwnedHandle::from_raw_handle(process) });
    Ok(process)
}

/// The owner of a question by Windows. Without one it can open in the taskbar, which looks as if nothing had happened. A window of
/// another program would freeze that one.
fn own_window_in_front() -> HWND {
    let mut process = 0;
    // SAFETY: plain questions about a window, which may be gone in the meantime.
    let window = unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&mut process));
        window
    };
    // SAFETY: a plain question.
    if process == unsafe { GetCurrentProcessId() } {
        window
    } else {
        HWND::default()
    }
}

/// Whether NaRa was started by something that takes everything it started with it when it ends, but lets go of what wants to stay.
pub fn is_in_open_job() -> bool {
    let mut is_in_job = BOOL(0);
    let mut limits = JOBOBJECT_BASIC_LIMIT_INFORMATION::default();
    let size = size_of_val(&limits) as u32;
    // SAFETY: there is room for both answers, as the size says.
    unsafe {
        IsProcessInJob(GetCurrentProcess(), None, &mut is_in_job).is_ok()
            && is_in_job.as_bool()
            && QueryInformationJobObject(
                None,
                JobObjectBasicLimitInformation,
                (&raw mut limits).cast(),
                size,
                None,
            )
            .is_ok()
            && limits.LimitFlags.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK)
    }
}

/// The shell asks this how to create a process, because nothing else can tell it that the new one shall outlive whatever started NaRa.
#[implement(IServiceProvider, ICreatingProcess)]
struct Site;

impl IServiceProvider_Impl for Site_Impl {
    fn QueryService(
        &self,
        service: *const GUID,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        // SAFETY: the shell passes the address of an id.
        if unsafe { service.as_ref() } != Some(&ICreatingProcess::IID) {
            return Err(E_NOINTERFACE.into());
        }
        let this: ICreatingProcess = self.to_interface();
        // SAFETY: both come from the shell, as this interface demands.
        unsafe { this.query(interface, object) }.ok()
    }
}

impl ICreatingProcess_Impl for Site_Impl {
    fn OnCreating(&self, inputs: Ref<'_, ICreateProcessInputs>) -> Result<()> {
        if let Some(inputs) = inputs.as_ref() {
            // An error would cancel the start, and it is not worth that.
            // SAFETY: the shell keeps it alive for this call.
            let _ = unsafe { inputs.AddCreateFlags(CREATE_BREAKAWAY_FROM_JOB.0) };
        }
        Ok(())
    }
}
