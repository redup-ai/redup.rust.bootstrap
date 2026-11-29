//! Метка времени строки журнала.

use core::fmt::Write;
use time::OffsetDateTime;

/// Пишет момент в формате `YYYY-MM-DDTHH:MM:SS.mmmZ`: UTC, миллисекунды.
pub(crate) fn format_into(out: &mut String, moment: OffsetDateTime) {
    let utc = moment.to_offset(time::UtcOffset::UTC);
    let _ = write!(
        out,
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        u8::from(utc.month()),
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        utc.millisecond(),
    );
}
