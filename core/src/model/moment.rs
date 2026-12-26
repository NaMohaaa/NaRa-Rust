use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::fmt;
use std::ops::Sub;
use std::time::{SystemTime, UNIX_EPOCH};
use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// A point in time and how far the clock on the wall was from UTC. Two of them are equal when the point is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(OffsetDateTime);

/// Where the time comes from. Tests have one that stands still.
pub type Clock = Box<dyn Fn() -> Moment + Send + Sync>;

impl Moment {
    pub fn now() -> Self {
        let now = OffsetDateTime::now_utc();
        now.to_offset(local_offset(now)).into()
    }

    /// When a file was changed, with the offset that this PC had then. `None` for a year that has more than four digits.
    pub fn of_file(time: SystemTime) -> Option<Self> {
        let since = Duration::try_from(time.duration_since(UNIX_EPOCH).ok()?).ok()?;
        let time = OffsetDateTime::UNIX_EPOCH.checked_add(since)?;
        time.checked_to_offset(local_offset(time)).map(Self::from)
    }

    /// What a clock on the wall of this PC showed at some time.
    pub fn local(wall: PrimitiveDateTime) -> Self {
        Self::on_wall(wall, local_offset)
    }

    /// When the clock is changed, some times are skipped and others come twice. Both count as standard time, as in .NET: a skipped
    /// midnight is then the first moment of its day, and not the last hour of the day before.
    fn on_wall(wall: PrimitiveDateTime, offset_at: impl Fn(OffsetDateTime) -> UtcOffset) -> Self {
        let near = wall.assume_utc();
        let before = offset_at(near.saturating_sub(Duration::DAY));
        let after = offset_at(near.saturating_add(Duration::DAY));
        let (standard, summer) = (before.min(after), before.max(after));
        let is_right = |offset| offset_at(wall.assume_offset(offset)) == offset;
        let is_summer = is_right(summer) && !is_right(standard);
        let offset = if is_summer { summer } else { standard };
        wall.assume_offset(offset).into()
    }

    /// The forms of ISO 8601 that the C# version reads: seconds, their fraction and the offset may be missing, and even the time.
    /// Without an offset it is the time of this PC. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, rest) = text.split_once('T').unwrap_or((text, "00:00"));
        let (clock, offset) = rest.split_at(rest.find(['Z', '+', '-']).unwrap_or(rest.len()));
        let wall = parse_date(date)?.with_time(parse_time(clock)?);
        let moment = match offset {
            // Nobody writes it like this, but .NET does take a dot without a fraction when an offset follows.
            "" if clock.ends_with('.') => return None,
            "" => Self::local(wall).0,
            "Z" => wall.assume_utc(),
            _ => wall.assume_offset(parse_offset(offset)?),
        };
        let year = moment.checked_to_offset(UtcOffset::UTC)?.year();
        (1..=9999).contains(&year).then_some(Self(moment))
    }

    /// Whole steps of 100 nanoseconds from the other one to this one.
    pub fn ticks_since(self, other: Self) -> i128 {
        (self.0 - other.0).whole_nanoseconds() / 100
    }

    pub fn add_days(self, days: i64) -> Self {
        Self(self.0.saturating_add(Duration::days(days)))
    }

    /// The same date in another year, or the day before the one that this year does not have.
    pub fn add_years(self, years: i32) -> Self {
        let year = (self.0.year() + years).clamp(1, 9999);
        let moved = self.0.replace_year(year);
        let moved = moved.or_else(|_| self.0.replace_day(28).and_then(|t| t.replace_year(year)));
        Self(moved.unwrap_or(self.0))
    }

    /// The date on this PC at that time.
    pub fn day(self) -> Date {
        self.on_this_pc().0.date()
    }

    /// The same point in time, by the clock of this PC.
    pub fn on_this_pc(self) -> Self {
        Self(
            self.0
                .checked_to_offset(local_offset(self.0))
                .unwrap_or(self.0),
        )
    }

    /// When that date began on this PC.
    pub fn start_of_day(self) -> Self {
        Self::local(self.day().midnight())
    }

    /// The date and the time on the wall.
    pub fn wall(self) -> PrimitiveDateTime {
        PrimitiveDateTime::new(self.0.date(), self.0.time())
    }
}

fn local_offset(at: OffsetDateTime) -> UtcOffset {
    // Windows knows no time zones before 1601, and asking about a moment after the year 9999 panics.
    let offset = at
        .checked_to_offset(UtcOffset::UTC)
        .and_then(|at| UtcOffset::local_offset_at(at).ok());
    offset
        .or_else(|| UtcOffset::current_local_offset().ok())
        .unwrap_or(UtcOffset::UTC)
}

/// So many digits and nothing else.
fn digits(text: &str, count: usize) -> Option<u32> {
    let is_number = text.len() == count && text.bytes().all(|b| b.is_ascii_digit());
    is_number.then(|| text.parse().ok()).flatten()
}

fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4).filter(|&y| y > 0)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    let month = Month::try_from(u8::try_from(month).ok()?).ok()?;
    let date = Date::from_calendar_date(year.try_into().ok()?, month, day.try_into().ok()?);
    parts.next().is_none().then_some(date.ok()?)
}

fn parse_time(text: &str) -> Option<Time> {
    let mut parts = text.split(':');
    let hour = digits(parts.next()?, 2)?;
    let minute = digits(parts.next()?, 2)?;
    let (second, nanosecond) = match parts.next() {
        None => (0, 0),
        Some(second) => match second.split_once('.') {
            None => (digits(second, 2)?, 0),
            Some((second, fraction)) => {
                // The C# version counts in steps of 100 nanoseconds.
                let is_number =
                    fraction.len() <= 16 && fraction.bytes().all(|b| b.is_ascii_digit());
                let steps = format!("{:0<7}", fraction.get(..7).unwrap_or(fraction));
                (
                    digits(second, 2)?,
                    is_number.then(|| digits(&steps, 7)).flatten()? * 100,
                )
            }
        },
    };
    let narrow = |number: u32| u8::try_from(number).ok();
    let time = Time::from_hms_nano(narrow(hour)?, narrow(minute)?, narrow(second)?, nanosecond);
    parts.next().is_none().then_some(time.ok()?)
}

/// "+03:00" or "+03", at most 14 hours.
fn parse_offset(text: &str) -> Option<UtcOffset> {
    let (hours, minutes) = match text[1..].split_once(':') {
        Some((hours, minutes)) => (digits(hours, 2)?, digits(minutes, 2)?),
        None => (digits(&text[1..], 2)?, 0),
    };
    let seconds = i32::try_from(hours * 3600 + minutes * 60).ok()?;
    let seconds = if text.starts_with('-') {
        -seconds
    } else {
        seconds
    };
    let is_offset = minutes < 60 && seconds.abs() <= 14 * 3600;
    is_offset
        .then(|| UtcOffset::from_whole_seconds(seconds).ok())
        .flatten()
}

impl Sub for Moment {
    type Output = Duration;
    fn sub(self, other: Self) -> Duration {
        self.0 - other.0
    }
}

/// In whole steps of 100 nanoseconds.
impl From<OffsetDateTime> for Moment {
    fn from(time: OffsetDateTime) -> Self {
        let steps = time.nanosecond() / 100 * 100;
        Self(time.replace_nanosecond(steps).unwrap_or(time))
    }
}

/// The start of the calendar, which the C# version writes when there is no date.
impl Default for Moment {
    fn default() -> Self {
        Self(time::macros::datetime!(0001-01-01 0:00 UTC))
    }
}

/// As the C# version writes it: "2026-01-02T03:04:05.67+03:00".
impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = self.0;
        write!(
            f,
            "{:04}-{:02}-{:02}",
            t.year(),
            u8::from(t.month()),
            t.day()
        )?;
        write!(f, "T{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())?;
        if t.nanosecond() >= 100 {
            let fraction = format!("{:07}", t.nanosecond() / 100);
            write!(f, ".{}", fraction.trim_end_matches('0'))?;
        }
        let (hours, minutes, _) = t.offset().as_hms();
        let sign = if t.offset().is_negative() { '-' } else { '+' };
        write!(
            f,
            "{sign}{:02}:{:02}",
            hours.unsigned_abs(),
            minutes.unsigned_abs()
        )
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Moment {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom(format!("no date: {text}")))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn a_time_that_the_clock_skips_stays_on_its_day() {
        // One hour ahead between these moments.
        let clock = |standard: i8, from: OffsetDateTime, to: OffsetDateTime| {
            move |at: OffsetDateTime| {
                let hours = standard + i8::from((from..to).contains(&at));
                UtcOffset::from_hms(hours, 0, 0).unwrap()
            }
        };
        let summer = |standard, from: (Month, u8, u8), to: (Month, u8, u8)| {
            let at = |(month, day, hour)| {
                let date = Date::from_calendar_date(2026, month, day).unwrap();
                date.with_hms(hour, 0, 0).unwrap().assume_utc()
            };
            clock(standard, at(from), at(to))
        };
        let havana = summer(-5, (Month::March, 8, 5), (Month::November, 1, 5));
        let new_york = summer(-5, (Month::March, 8, 7), (Month::November, 1, 6));
        let cairo = summer(2, (Month::April, 23, 22), (Month::October, 29, 21));
        for (wall, clock, expected) in [
            // Skipped …
            (
                datetime!(2026-03-08 0:00),
                &havana as &dyn Fn(_) -> _,
                "2026-03-08T00:00:00-05:00",
            ),
            (
                datetime!(2026-03-08 2:30),
                &new_york,
                "2026-03-08T02:30:00-05:00",
            ),
            (
                datetime!(2026-04-24 0:00),
                &cairo,
                "2026-04-24T00:00:00+02:00",
            ),
            // … there twice …
            (
                datetime!(2026-11-01 0:30),
                &havana,
                "2026-11-01T00:30:00-05:00",
            ),
            (
                datetime!(2026-11-01 1:30),
                &new_york,
                "2026-11-01T01:30:00-05:00",
            ),
            // … and right before and after.
            (
                datetime!(2026-03-07 23:59),
                &havana,
                "2026-03-07T23:59:00-05:00",
            ),
            (
                datetime!(2026-03-08 1:00),
                &havana,
                "2026-03-08T01:00:00-04:00",
            ),
            (
                datetime!(2026-10-31 23:59),
                &havana,
                "2026-10-31T23:59:00-04:00",
            ),
            (
                datetime!(2026-11-01 1:00),
                &havana,
                "2026-11-01T01:00:00-05:00",
            ),
            (
                datetime!(2026-07-01 12:00),
                &cairo,
                "2026-07-01T12:00:00+03:00",
            ),
        ] {
            assert_eq!(Moment::on_wall(wall, clock).to_string(), expected);
        }
    }

    /// Files can hold any date, and on a PC west of London the last one is already in the year 10000.
    #[test]
    fn the_last_second_there_is_does_not_panic() {
        local_offset(datetime!(9999-12-31 23:59:59 -5));
        local_offset(datetime!(0001-01-01 00:00:00 +14));
        Moment::local(datetime!(9999-12-31 23:59:59));
        Moment::local(datetime!(0001-01-01 00:00:00));
        let far = UNIX_EPOCH + std::time::Duration::from_secs(400_000_000_000);
        assert_eq!(Moment::of_file(far), None);
    }
}
