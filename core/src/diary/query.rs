//! What the page shows of the diary.

use super::{DiaryEntry, DiaryKind};
use crate::search::fold::FoldedText;
use std::cmp::Reverse;
use time::{Date, Duration, Month};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiaryTopic {
    #[default]
    All,
    Added,
    Updated,
    Removed,
    Startup,
}

impl DiaryTopic {
    fn is_about(self, kind: DiaryKind) -> bool {
        match self {
            Self::All => true,
            Self::Added => kind == DiaryKind::Added,
            Self::Updated => kind == DiaryKind::Updated,
            Self::Removed => kind == DiaryKind::Removed,
            Self::Startup => matches!(
                kind,
                DiaryKind::StartsWithWindows | DiaryKind::NoLongerStarts
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiarySpan {
    #[default]
    Any,
    Today,
    ThreeDays,
    Week,
    Month,
}

impl DiarySpan {
    /// "Since three days" begins on the day three days ago: whoever says that is not counting hours.
    fn first_day(self, today: Date) -> Date {
        match self {
            Self::Any => Date::MIN,
            Self::Today => today,
            Self::ThreeDays => today.saturating_sub(Duration::days(3)),
            Self::Week => today.saturating_sub(Duration::days(7)),
            Self::Month => a_month_before(today),
        }
    }
}

/// The same day of the month before, or its last one if it is shorter.
fn a_month_before(today: Date) -> Date {
    let month = today.month().previous();
    let year = today.year() - i32::from(month == Month::December);
    let day = today.day().min(month.length(year));
    Date::from_calendar_date(year, month, day).unwrap_or(Date::MIN)
}

/// The entries that fit, newest day first. Those of which only the day is known come last in it.
pub fn select<'a>(
    entries: &'a [DiaryEntry],
    topic: DiaryTopic,
    span: DiarySpan,
    text: &str,
    today: Date,
) -> Vec<&'a DiaryEntry> {
    let first = span.first_day(today);
    let folded = |text: &str| String::from_iter(FoldedText::new(text).chars());
    let wanted = folded(text);
    let mut found: Vec<_> = entries
        .iter()
        .filter(|e| topic.is_about(e.kind))
        .map(|e| (e.day(), e))
        .filter(|(day, e)| {
            *day >= first && (wanted.is_empty() || folded(&e.name).contains(&wanted))
        })
        .collect();
    found.sort_by_key(|(day, e)| (Reverse(*day), e.day_only, Reverse(e.when)));
    found.into_iter().map(|(_, entry)| entry).collect()
}
