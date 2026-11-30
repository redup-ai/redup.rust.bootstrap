//! Сборка строки журнала: колонки и цвет по уровню.

use std::time::Instant;

use time::OffsetDateTime;
use time::macros::format_description;

use super::config::LogConfig;
use super::level::Level;

/// Формат местного времени в колонке.
const TIME_FORMAT: &[time::format_description::FormatItem<'static>] =
    format_description!("[hour]:[minute]:[second].[subsecond digits:3]");

/// Собрать строку журнала из колонок и сообщения.
///
/// Порядок колонок: время процесса, время, уровень, источник. Цвет — на всю строку.
pub(crate) fn line(
    config: &LogConfig,
    started: Instant,
    level: Level,
    target: &str,
    message: &str,
) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(4);
    if config.process_time {
        parts.push(format!("{:.4}", started.elapsed().as_secs_f64()));
    }
    if config.time {
        let moment = OffsetDateTime::now_utc();
        parts.push(
            moment
                .format(TIME_FORMAT)
                .unwrap_or_else(|_| String::from("--:--:--.---")),
        );
    }
    if config.level_column {
        parts.push(level.as_str().to_owned());
    }
    if config.logger {
        parts.push(target.to_owned());
    }
    parts.push(message.to_owned());
    let text = parts.join(" ");
    if config.monochrome {
        text
    } else {
        colorize(level, &text)
    }
}

/// Окрасить строку по уровню.
fn colorize(level: Level, text: &str) -> String {
    let code = match level {
        Level::Fatal => "31", // тёмно-красный
        Level::Error => "91", // яркий красный
        Level::Warn => "33",  // жёлтый
        Level::Info => "32",  // зелёный
        Level::Debug => "37", // серый
        Level::Trace => "90", // тёмно-серый
        Level::Off => return text.to_owned(),
    };
    format!("\u{1b}[{code}m{text}\u{1b}[0m")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::line;
    use crate::logging::config::LogConfig;
    use crate::logging::level::Level;

    #[test]
    fn columns_keep_declared_order() {
        let config = LogConfig {
            process_time: true,
            time: false,
            level_column: true,
            logger: true,
            ..LogConfig::default()
        };
        let text = line(&config, Instant::now(), Level::Warn, "bt::ping", "hello");
        let text = crate::ansi::strip(&text);
        assert!(text.starts_with("0."));
        assert!(text.contains(" WARN bt::ping hello"));
    }

    #[test]
    fn monochrome_has_no_escapes() {
        let config = LogConfig {
            monochrome: true,
            ..LogConfig::default()
        };
        assert_eq!(
            line(&config, Instant::now(), Level::Info, "target", "text"),
            "text"
        );
    }
}
