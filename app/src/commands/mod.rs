//! What the pages may ask for. Each command checks what it is given and comes back at once or runs beside the window.

pub mod data;
pub mod diary;
pub mod library;
pub mod packs;
pub mod settings;
pub mod store;
pub mod uninstall;
pub mod updates;

use crate::host::Host;
use std::sync::Arc;
use tauri::State;

pub type Shared<'a> = State<'a, Arc<Host>>;
/// What went wrong is written down; the page can do nothing about it.
pub type Answer<T> = Result<T, String>;

/// Away from the thread of the windows, for as long as it takes.
pub async fn aside<T: Send + 'static>(
    host: &Shared<'_>,
    work: impl FnOnce(&Arc<Host>) -> T + Send + 'static,
) -> Answer<T> {
    let host = Arc::clone(host);
    let done = tauri::async_runtime::spawn_blocking(move || work(&host));
    done.await.map_err(|error| {
        nara_core::log::error(format_args!("A command failed: {error}"));
        error.to_string()
    })
}

/// Commands that need the host and run aside.
macro_rules! commands {
    ($($(#[$about:meta])* fn $name:ident($host:ident $(, $value:ident: $kind:ty)*) $(-> $answer:ty)? $work:block)*) => {
        $(
            $(#[$about])*
            #[tauri::command]
            pub async fn $name(host: $crate::commands::Shared<'_> $(, $value: $kind)*) -> $crate::commands::Answer<commands!(@ $($answer)?)> {
                $crate::commands::aside(&host, move |$host| $work).await
            }
        )*
    };
    (@) => { () };
    (@ $answer:ty) => { $answer };
}
pub(crate) use commands;
