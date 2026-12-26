//! When something was, in words.

use super::{ARABIC_MONTHS, Language, Value};
use crate::model::Moment;
use time::{Date, Weekday};

/// The time of a day the way the user's clock shows it. Windows knows it.
pub type ClockTime<'a> = &'a dyn Fn(Moment) -> String;

const MINUTE: i128 = 60 * 10_000_000;

impl Language {
    pub fn weekday(self, day: Weekday) -> String {
        match self {
            Self::English => day.to_string(),
            Self::Arabic => match day {
                Weekday::Monday => "الاثنين",
                Weekday::Tuesday => "الثلاثاء",
                Weekday::Wednesday => "الأربعاء",
                Weekday::Thursday => "الخميس",
                Weekday::Friday => "الجمعة",
                Weekday::Saturday => "السبت",
                Weekday::Sunday => "الأحد",
            }
            .to_owned(),
        }
    }

    /// "25 Dec 2026". Arabic has no short names of months.
    pub fn short_date(self, date: Date) -> String {
        let month = match self {
            Self::English => date.month().to_string().chars().take(3).collect(),
            Self::Arabic => ARABIC_MONTHS[usize::from(u8::from(date.month())) - 1].to_owned(),
        };
        format!("{} {month} {}", date.day(), date.year())
    }

    /// "Just now", "5 min ago", "Today, 14:05" … up to the date.
    pub fn relative_time(self, then: Moment, now: Moment, clock: ClockTime) -> String {
        let (then, now) = (then.on_this_pc(), now.on_this_pc());
        let minutes = now.ticks_since(then) / MINUTE;
        if minutes < 1 {
            return self.text("Just now").to_owned();
        }
        if minutes < 60 {
            let minutes = i64::try_from(minutes).unwrap_or(59);
            return self.count(minutes, "{0} min ago", "{0} min ago", &[]);
        }
        if then.day() == now.day() {
            return self.fill("Today, {0}", &[Value::Text(&clock(then))]);
        }
        if then.day().next_day() == Some(now.day()) {
            return self.fill("Yesterday, {0}", &[Value::Text(&clock(then))]);
        }
        if minutes < 7 * 24 * 60 {
            self.weekday(then.day().weekday())
        } else {
            self.short_date(then.day())
        }
    }

    /// The heading of a day: "Today", "Yesterday", "Friday, 25 December", with the year if it is not this one.
    pub fn day_heading(self, day: Date, today: Date) -> String {
        if day == today {
            return self.text("Today").to_owned();
        }
        if day.next_day() == Some(today) {
            return self.text("Yesterday").to_owned();
        }
        let comma = self.text(", ");
        let date = self.day_and_month(day);
        let text = format!("{}{comma}{date}", self.weekday(day.weekday()));
        if day.year() == today.year() {
            text
        } else {
            format!("{text} {}", day.year())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn at(text: &str) -> Moment {
        Moment::parse(text).unwrap().on_this_pc()
    }

    fn clock(time: Moment) -> String {
        format!("{:02}:{:02}", time.wall().hour(), time.wall().minute())
    }

    #[test]
    fn the_longer_ago_the_less_exact() {
        let now = Moment::now().start_of_day().add_days(0);
        let noon = |days: i64| now.add_days(days);
        let english = |then, now| Language::English.relative_time(then, now, &clock);
        assert_eq!(english(now, now), "Just now");
        assert_eq!(english(noon(-1), now), "Yesterday, 00:00");
        assert_eq!(english(noon(-3), now), noon(-3).day().weekday().to_string());
        assert_eq!(
            english(noon(-30), now),
            Language::English.short_date(noon(-30).day())
        );
        let later = Moment::now();
        assert_eq!(english(later.add_days(1), later), "Just now");
    }

    #[test]
    fn a_day_gets_its_year_only_when_it_is_another_one() {
        let day = |text| at(text).day();
        let today = day("2026-12-27T12:00:00+00:00");
        let heading = |text| Language::English.day_heading(day(text), today);
        assert_eq!(heading("2026-12-27T12:00:00+00:00"), "Today");
        assert_eq!(heading("2026-12-26T12:00:00+00:00"), "Yesterday");
        assert_eq!(heading("2026-12-25T12:00:00+00:00"), "Friday, 25 December");
        assert_eq!(
            heading("2025-12-25T12:00:00+00:00"),
            "Thursday, 25 December 2025"
        );
        assert_eq!(
            Language::Arabic.day_heading(day("2026-12-25T12:00:00+00:00"), today),
            "الجمعة، 25 ديسمبر"
        );
    }
}
