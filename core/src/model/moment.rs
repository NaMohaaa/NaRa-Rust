use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::fmt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// A point in time and how far the clock on the wall was from UTC. Two of them are equal when the point is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(OffsetDateTime);

impl Moment {
    /// `None` when the text is no date with time and offset. The C# version counts in steps of 100 nanoseconds.
    pub fn parse(text: &str) -> Option<Self> {
        let time = OffsetDateTime::parse(text, &Rfc3339).ok()?;
        time.replace_nanosecond(time.nanosecond() / 100 * 100)
            .ok()
            .map(Self)
    }
}

impl From<OffsetDateTime> for Moment {
    fn from(time: OffsetDateTime) -> Self {
        Self(time)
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
