//! Форматирование времени, длительности и даты для вывода.

use std::time::Duration;

use time::OffsetDateTime;
use time::macros::format_description;

/// Момент времени из protobuf в устойчивой записи.
pub(crate) fn timestamp(value: Option<&prost_types::Timestamp>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let nanos = u32::try_from(value.nanos).unwrap_or(0);
    OffsetDateTime::from_unix_timestamp(value.seconds)
        .map(|moment| moment.replace_nanosecond(nanos).ok())
        .ok()
        .flatten()
        .map_or_else(
            || format!("{}.{}", value.seconds, value.nanos),
            |moment| {
                const FORMAT: &[time::format_description::FormatItem<'static>] =
                    format_description!("[year]-[month]-[day] [hour]:[minute]:[second] UTC");
                moment.format(FORMAT).unwrap_or_default()
            },
        )
}

/// Дата без времени: `yyyy.MM.dd`.
pub(crate) fn date(value: Option<&prost_types::Timestamp>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    OffsetDateTime::from_unix_timestamp(value.seconds).map_or_else(
        |_| String::new(),
        |moment| {
            const FORMAT: &[time::format_description::FormatItem<'static>] =
                format_description!("[year].[month].[day]");
            moment.format(FORMAT).unwrap_or_default()
        },
    )
}

/// Длительность protobuf в записи `дни.часы:минуты:секунды.доли`.
pub(crate) fn long_duration(value: Option<&prost_types::Duration>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let seconds = u64::try_from(value.seconds).unwrap_or(0);
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let hours = rest / 3_600;
    let minutes = rest % 3_600 / 60;
    let seconds = rest % 60;
    let fraction = u32::try_from(value.nanos).unwrap_or(0) / 100;
    if days > 0 {
        format!("{days}.{hours:02}:{minutes:02}:{seconds:02}.{fraction:07}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}.{fraction:07}")
    }
}

/// Длительность protobuf в человеческой записи.
pub(crate) fn human_duration(value: Option<&prost_types::Duration>) -> String {
    use redup_primitives::HumanDuration;

    let Some(value) = value else {
        return String::new();
    };
    let seconds = u64::try_from(value.seconds).unwrap_or(0);
    let nanos = u32::try_from(value.nanos).unwrap_or(0);
    Duration::new(seconds, nanos).to_delta_time()
}
