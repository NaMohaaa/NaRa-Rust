use crate::discovery::{is_under, same_path};
use crate::language::{Language, Value};

/// Sizes the way people read them: "1.2 GB", "340 MB".
pub fn bytes_text(bytes: u64, language: Language) -> String {
    // Halves go up. Rounded as whole numbers, because what a number like 1.25 comes to otherwise depends on the program.
    let rounded = |bytes: u64, shift: u32| {
        u64::try_from((u128::from(bytes) + (1 << (shift - 1))) >> shift).unwrap_or(u64::MAX)
    };
    if bytes >= 1 << 30 {
        let tenths = rounded(bytes.saturating_mul(10), 30);
        let text = format!("{}.{}", tenths / 10, tenths % 10);
        language.fill("{0} GB", &[Value::Text(&text)])
    } else if bytes >= 1 << 20 {
        let text = rounded(bytes, 20).to_string();
        language.fill("{0} MB", &[Value::Text(&text)])
    } else {
        let kilobytes = i64::try_from((bytes >> 10).max(1)).unwrap_or(1);
        language.fill("{0} KB", &[Value::Number(kilobytes)])
    }
}

/// How many bytes were in a place before the uninstaller ran, and how many are still there. `None`, like everywhere here, when that
/// could not be measured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredPlace {
    pub path: String,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

/// Something NaRa removed itself, and how much of it lies in the Recycle Bin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinnedItem {
    pub path: String,
    pub bytes: Option<u64>,
}

/// How much room an app gave back, from what was measured and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reclaimed {
    pub total: u64,
    /// The part that is only free once the Recycle Bin is emptied. `None` when Windows did not say where things went.
    pub in_bin: Option<u64>,
}

impl Reclaimed {
    /// `None` when a part is missing: the rest would look like the whole.
    pub fn measure(places: &[MeasuredPlace], binned: &[BinnedItem]) -> Option<Self> {
        let mut total: u64 = 0;
        for place in places {
            total = total.saturating_add(place.before?.saturating_sub(place.after?));
        }
        let mut in_bin = Some(0);
        for item in binned {
            // Not there yet in the beginning: the uninstaller made it, or it lay somewhere else.
            let is_known =
                |p: &MeasuredPlace| same_path(&p.path, &item.path) || is_under(&item.path, &p.path);
            let is_new = !places.iter().any(is_known);
            if is_new {
                total = total.saturating_add(item.bytes?);
            }
            in_bin = in_bin
                .zip(item.bytes)
                .map(|(a, b): (u64, u64)| a.saturating_add(b));
        }
        Some(Self {
            total,
            in_bin: in_bin.map(|bytes| bytes.min(total)),
        })
    }

    /// Of several apps. `None` when one of them is not known, for the same reason.
    pub fn sum(all: &[Option<Self>]) -> Option<Self> {
        let all: Vec<_> = all.iter().copied().collect::<Option<_>>()?;
        all.into_iter().reduce(|a: Self, b| Self {
            total: a.total.saturating_add(b.total),
            in_bin: a.in_bin.zip(b.in_bin).map(|(a, b)| a.saturating_add(b)),
        })
    }

    /// What to tell the user; `None` when it was nothing. Parts too small to change the number are not worth a word.
    pub fn sentence(&self, language: Language) -> Option<String> {
        if self.total == 0 {
            return None;
        }
        let text = |bytes| bytes_text(bytes, language);
        let all = text(self.total);
        let whole = [Value::Text(&all)];
        let Some(in_bin) = self.in_bin else {
            return Some(language.fill(
                "{0} burned. What went to the Recycle Bin is free once you empty it.",
                &whole,
            ));
        };
        if in_bin == 0 || text(self.total.saturating_sub(in_bin)) == all {
            return Some(language.fill("{0} burned, and that space is free again.", &whole));
        }
        let part = text(in_bin);
        Some(if part == all {
            language.fill(
                "{0} burned. That space is free once you empty the Recycle Bin.",
                &whole,
            )
        } else {
            language.fill(
                "{0} burned. {1} of it is in the Recycle Bin, and free once you empty it.",
                &[Value::Text(&all), Value::Text(&part)],
            )
        })
    }
}
