//! What a valid pack looks like. Every pack goes through here, because any of them may come from somebody else.

use super::{Pack, PackApp};
use crate::chars;
use crate::language::Language;
use crate::library::rules::{hex_color, unique_by};
use crate::store;
use unicode_general_category::{GeneralCategory, get_general_category};

pub const MOST_APPS: usize = 200;
pub const LONGEST_NAME: usize = 60;
pub const LONGEST_DESCRIPTION: usize = 160;
pub const DEFAULT_GLYPH: &str = "\u{E7B8}";
pub const DEFAULT_COLOR: &str = "#7C8CFF";
const LONGEST_ID: usize = 128;

/// Parts that other programs bring along. They are in WinGet too, but nobody means them by "my apps".
const RUNTIMES: [&str; 19] = [
    "Microsoft.VCRedist.",
    "Microsoft.VCLibs.",
    "Microsoft.DotNet.Runtime.",
    "Microsoft.DotNet.DesktopRuntime.",
    "Microsoft.DotNet.AspNetCore.",
    "Microsoft.DotNet.HostingBundle.",
    "Microsoft.DotNet.Native.",
    "Microsoft.DotNet.Framework.",
    "Microsoft.UI.Xaml.",
    "Microsoft.WindowsAppRuntime.",
    "Microsoft.EdgeWebView2Runtime",
    "Microsoft.AppInstaller",
    "Microsoft.GameInput",
    "Microsoft.XNARedist",
    "Microsoft.DirectX",
    "Apple.Bonjour",
    "Apple.AppleMobileDeviceSupport",
    "Nvidia.PhysX",
    "OpenAL.OpenAL",
];

pub fn is_runtime(id: &str) -> bool {
    RUNTIMES
        .iter()
        .any(|start| chars::starts_ignoring_case(id, start))
}

/// "Publisher.App" in plain letters, so that no other alphabet can imitate a known one. Or an app of the shelf that is only in the
/// Microsoft Store.
pub fn is_store_id(id: &str) -> bool {
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-');
    let has_parts = !id.starts_with('.') && id.contains('.') && !id.ends_with('.');
    id.len() <= LONGEST_ID && has_parts && id.bytes().all(is_plain) || store::find(id).is_some()
}

/// `None` if there is nothing usable in it. An app from the shelf gets the name it has there, whatever the file calls it.
pub fn app(app: PackApp) -> Option<PackApp> {
    if let Some(known) = store::find(&app.store_id) {
        return Some(known.into());
    }
    is_store_id(&app.store_id).then(|| PackApp {
        name: line(&app.name, LONGEST_NAME).unwrap_or_else(|| app.store_id.clone()),
        store_id: app.store_id,
    })
}

impl From<&store::Offer> for PackApp {
    fn from(offer: &store::Offer) -> Self {
        Self {
            store_id: offer.id.into(),
            name: offer.name.into(),
        }
    }
}

pub fn sanitize(pack: Pack, language: Language) -> Pack {
    let apps = pack.apps.into_iter().filter_map(app);
    Pack {
        name: line(&pack.name, LONGEST_NAME)
            .unwrap_or_else(|| language.text("New pack").to_owned()),
        description: line(&pack.description, LONGEST_DESCRIPTION).unwrap_or_default(),
        glyph: if is_glyph(&pack.glyph) {
            pack.glyph
        } else {
            DEFAULT_GLYPH.into()
        },
        color: hex_color(&pack.color).unwrap_or_else(|| DEFAULT_COLOR.into()),
        apps: unique_by(apps, |a| chars::upper(&a.store_id))
            .take(MOST_APPS)
            .collect(),
        id: pack.id,
    }
}

/// Only a sign of the icon font: letters would pose as something they are not.
fn is_glyph(text: &str) -> bool {
    let mut signs = text.chars();
    matches!(
        (signs.next(), signs.next()),
        (Some('\u{E700}'..='\u{F8FF}'), None)
    )
}

/// One line without invisible signs, some of which turn the direction of writing around. `None` if
/// nothing is left to see.
pub fn line(text: &str, longest: usize) -> Option<String> {
    use GeneralCategory::{Control, Format, PrivateUse, Unassigned};
    let mut line = String::new();
    let mut length = 0;
    for sign in text.chars() {
        let sign = if sign.is_whitespace() { ' ' } else { sign };
        let is_left_out = match sign {
            ' ' => line.is_empty() || line.ends_with(' '),
            _ => matches!(
                get_general_category(sign),
                Control | Format | PrivateUse | Unassigned
            ),
        };
        if is_left_out {
            continue;
        }
        length += sign.len_utf16();
        if length > longest {
            break;
        }
        line.push(sign);
    }
    line.truncate(line.trim_end().len());
    let is_seen = |c| !chars::is_invisible(c) && !chars::is_empty_sign(c);
    line.contains(is_seen).then_some(line)
}
