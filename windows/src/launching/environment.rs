use nara_core::chars::{starts_ignoring_case, upper};
use nara_core::{lock, log};
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, Result};

/// Settings that are meant for NaRa, for whatever started it, or for the parts it is made of. Another app would take them for its own.
const PRIVATE: [&str; 6] = [
    "NARA_",
    "NEXUS_",
    "DOTNET_",
    "COMPLUS_",
    "MICROSOFT_WINDOWSAPPRUNTIME_",
    "WEBVIEW2_",
];

/// What `tidy` took away from this process. The setup of an update and NaRa itself still need it: it says which data they work with.
static OWN: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn is_own(name: &str) -> bool {
    ["NARA_", "NEXUS_"]
        .iter()
        .any(|start| starts_ignoring_case(name, start))
}

/// The variables that are meant for NaRa itself.
pub fn own() -> BTreeMap<String, String> {
    let mut own = lock(&OWN).clone();
    let now = env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    own.extend(now.filter(|(name, _)| is_own(name)));
    own
}

/// Makes the variables of this process those that a program started by Explorer would get now. NaRa runs for weeks, and a terminal that
/// it opens would otherwise not find a tool installed in the meantime. Private ones go, unless the user set them up in Windows.
pub fn tidy() {
    for (name, value) in changes_now() {
        if value.is_none()
            && is_own(&name)
            && let Ok(own) = env::var(&name)
        {
            lock(&OWN).insert(name.clone(), own);
        }
        // SAFETY: on Windows these can be used from every thread at any time.
        unsafe {
            match value {
                Some(value) => env::set_var(name, value),
                None => env::remove_var(name),
            }
        }
    }
}

/// What `tidy` would change. `None` removes a variable.
pub fn changes_now() -> Vec<(String, Option<String>)> {
    let configured = match configured() {
        Ok(configured) => configured,
        Err(error) => {
            log::warn(format_args!("Cannot read the current environment: {error}"));
            HashMap::new()
        }
    };
    // Variables that are no proper text do not concern NaRa.
    let current = env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    changes(current.collect(), configured)
}

pub fn changes(
    current: Vec<(String, String)>,
    mut configured: HashMap<String, (String, String)>,
) -> Vec<(String, Option<String>)> {
    let mut changes = Vec::new();
    for (name, value) in current {
        // Names like "=C:" are the current folders of the drives.
        if name.starts_with('=') {
            continue;
        }
        match configured.remove(&upper(&name)) {
            Some((_, wanted)) if wanted != value => changes.push((name, Some(wanted))),
            None if PRIVATE
                .iter()
                .any(|start| starts_ignoring_case(&name, start)) =>
            {
                changes.push((name, None));
            }
            // Whatever else was set for NaRa stays.
            _ => {}
        }
    }
    changes.extend(
        configured
            .into_values()
            .map(|(name, value)| (name, Some(value))),
    );
    changes
}

/// What is set up in Windows for this user, under the name in capitals.
fn configured() -> Result<HashMap<String, (String, String)>> {
    let mut token = HANDLE::default();
    let mut block = std::ptr::null_mut();
    // SAFETY: there is room for both answers, and the token is closed once.
    unsafe {
        let access = TOKEN_QUERY | TOKEN_DUPLICATE;
        OpenProcessToken(GetCurrentProcess(), access, &mut token)?;
        let result = CreateEnvironmentBlock(&mut block, Some(token), false);
        let _ = CloseHandle(token);
        result?;
    }
    let mut variables = HashMap::new();
    let mut next = block.cast::<u16>().cast_const();
    loop {
        let text = PCWSTR(next);
        // SAFETY: the block is a row of texts, each with a zero at its end, and the last one is empty.
        let text = unsafe { text.as_wide() };
        if text.is_empty() {
            break;
        }
        // SAFETY: behind the zero of this text begins the next one.
        next = unsafe { next.add(text.len() + 1) };
        if let Some((name, value)) = String::from_utf16_lossy(text).split_once('=')
            && !name.is_empty()
        {
            variables.insert(upper(name), (name.to_owned(), value.to_owned()));
        }
    }
    // SAFETY: made above, and not used any more.
    let _ = unsafe { DestroyEnvironmentBlock(block) };
    Ok(variables)
}
