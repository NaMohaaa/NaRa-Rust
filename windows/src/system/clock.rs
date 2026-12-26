use nara_core::model::Moment;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::core::PCWSTR;

/// The time of day the way the clock of the user shows it, with 12 or 24 hours.
pub fn clock_time(time: Moment) -> String {
    let wall = time.on_this_pc().wall();
    let time = SYSTEMTIME {
        wHour: wall.hour().into(),
        wMinute: wall.minute().into(),
        ..Default::default()
    };
    let mut text = [0u16; 80];
    // SAFETY: the time and the buffer live as long as the call. No names mean the format of the user.
    let length = unsafe {
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(&time),
            PCWSTR::null(),
            Some(&mut text),
        )
    };
    // The length counts the zero at the end.
    match usize::try_from(length) {
        Ok(length @ 2..) => String::from_utf16_lossy(&text[..length - 1]),
        _ => format!("{:02}:{:02}", wall.hour(), wall.minute()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_hours_and_minutes_but_no_seconds() {
        let text = clock_time(Moment::now().start_of_day());
        assert!(text.contains("00"), "{text}");
        assert!(text.matches("00").count() <= 2, "{text}");
    }
}
