//! Длительность в записи для человека: `15s`, `4m`, `3w`, `0.5ms`.

use std::time::Duration;

use crate::magnitude::fixed;

/// Секунд в минуте.
const SECONDS_PER_MINUTE: f64 = 60.0;
/// Секунд в часе.
const SECONDS_PER_HOUR: f64 = 3_600.0;
/// Секунд в сутках.
const SECONDS_PER_DAY: f64 = 86_400.0;
/// Дней в неделе.
const DAYS_PER_WEEK: f64 = 7.0;
/// Дней в году.
const DAYS_PER_YEAR: f64 = 365.0;

/// Форматирование длительности для человека: одна старшая единица с округлением.
///
/// ```
/// # use std::time::Duration;
/// # use redup_primitives::HumanDuration;
/// assert_eq!(Duration::from_millis(500).to_delta_time(), "500ms");
/// assert_eq!(Duration::from_millis(5).to_delta_time(), "5ms");
/// assert_eq!(Duration::from_secs(15).to_delta_time(), "15s");
/// assert_eq!(Duration::from_secs(4 * 60).to_delta_time(), "4m");
/// assert_eq!(Duration::from_secs(21 * 86_400).to_delta_time(), "3w");
/// assert_eq!(Duration::ZERO.to_delta_time(), "0.00ms");
/// ```
pub trait HumanDuration {
    /// Записывает длительность одной старшей единицей: `15s`, `4m`, `5h`, `3d`, `3w`, `20y`.
    ///
    /// Дробная часть остаётся у отрезков меньше единицы: `0.5ms`, `0.08y`.
    fn to_delta_time(self) -> String;
}

impl HumanDuration for Duration {
    fn to_delta_time(self) -> String {
        let seconds = self.as_secs_f64();
        let minutes = seconds / SECONDS_PER_MINUTE;
        let hours = seconds / SECONDS_PER_HOUR;
        let days = seconds / SECONDS_PER_DAY;
        let (value, unit) = if seconds < 1.0 {
            (seconds * 1_000.0, "ms")
        } else if minutes < 1.0 {
            (seconds, "s")
        } else if hours < 1.0 {
            (minutes, "m")
        } else if days < 1.0 {
            (hours, "h")
        } else if days < DAYS_PER_WEEK {
            (days, "d")
        } else if days < 31.0 {
            (days / DAYS_PER_WEEK, "w")
        } else {
            (days / DAYS_PER_YEAR, "y")
        };
        format!("{}{unit}", number(value))
    }
}

/// Число в записи длительности: целое, а меньше единицы — с нужным числом знаков.
fn number(value: f64) -> String {
    if value >= 1.0 {
        return fixed(value, 0);
    }
    // Два знака оставляют видимыми доли меньше десятой: `0.05`, а не `0.1`.
    if value - value.trunc() < 0.1 {
        fixed(value, 2)
    } else {
        fixed(value, 1)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::HumanDuration;

    /// Строит длительность из секунд и наносекунд.
    const fn of(secs: u64, nanos: u32) -> Duration {
        Duration::new(secs, nanos)
    }

    #[test]
    fn writes_one_older_unit_with_rounding() {
        let cases: &[(Duration, &str)] = &[
            (of(0, 0), "0.00ms"),
            (of(0, 100), "0.00ms"),
            (of(0, 49900), "0.05ms"),
            (of(0, 50000), "0.05ms"),
            (of(0, 500000), "0.5ms"),
            (of(0, 5100000), "5ms"),
            (of(0, 9990000), "10ms"),
            (of(0, 99990000), "100ms"),
            (of(0, 99999900), "100ms"),
            (of(99, 999999900), "2m"),
            (of(10, 0), "10s"),
            (of(15, 0), "15s"),
            (of(5, 999000000), "6s"),
            (of(59, 999000000), "60s"),
            (of(599, 900000000), "10m"),
            (of(60, 0), "1m"),
            (of(90, 0), "2m"),
            (of(99, 999000000), "2m"),
            (of(3599, 0), "60m"),
            (of(3599, 900000000), "60m"),
            (of(3600, 0), "1h"),
            (of(5400, 0), "2h"),
            (of(86399, 0), "24h"),
            (of(86400, 0), "1d"),
            (of(129600, 0), "2d"),
            (of(216000, 0), "3d"),
            (of(603936, 0), "7d"),
            (of(604800, 0), "1w"),
            (of(1166400, 0), "2w"),
            (of(1813536, 0), "3w"),
            (of(1814400, 0), "3w"),
            (of(2677536, 0), "4w"),
            (of(2678400, 0), "0.08y"),
            (of(31535136, 0), "1.0y"),
            (of(31536000, 0), "1y"),
            (of(632448000, 0), "20y"),
        ];
        for (value, expected) in cases {
            assert_eq!(value.to_delta_time(), *expected, "delta time of {value:?}");
        }
    }

    #[test]
    fn writes_centuries_as_years() {
        assert_eq!(Duration::from_secs(3_153_600_000).to_delta_time(), "100y");
        assert_eq!(
            Duration::from_secs(3_153_600_000 * 20).to_delta_time(),
            "2000y"
        );
        assert!(Duration::MAX.to_delta_time().ends_with('y'));
    }
}
