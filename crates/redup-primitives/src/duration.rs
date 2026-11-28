//! Длительность в человекочитаемой записи: `5d4h`, `500ms`, `0s`.

use std::time::Duration;

use crate::duration_error::DurationError;

/// Наносекунд в секунде.
const SECOND: u128 = 1_000_000_000;
/// Наносекунд в минуте.
const MINUTE: u128 = 60 * SECOND;
/// Наносекунд в часе.
const HOUR: u128 = 60 * MINUTE;
/// Наносекунд в сутках.
const DAY: u128 = 24 * HOUR;
/// Единицы в порядке убывания: обозначение и число наносекунд.
const UNITS: [(&str, u128); 9] = [
    ("y", 365 * DAY),
    ("w", 7 * DAY),
    ("d", DAY),
    ("h", HOUR),
    ("m", MINUTE),
    ("s", SECOND),
    ("ms", 1_000_000),
    ("us", 1_000),
    ("ns", 1),
];
/// Предельное число цифр в долях секунды записи через двоеточие.
const MAX_FRACTION_DIGITS: usize = 9;

/// Читает длительность из текста.
///
/// Запись состоит из пар «число и единица». Единицы идут строго в порядке убывания: `y`, `w`, `d`,
/// `h`, `m`, `s`, `ms`, `us`, `ns`; год равен 365 дням, неделя — семи. Обозначения единиц
/// чувствительны к регистру. Нуль обозначают `0s`, `0` и пустая строка.
///
/// Читается и запись через двоеточие: `01:02:03`, `4.01:02:03` (точка отделяет дни),
/// `1.02:03:04.005` (доли секунды), `1:2:3:4` (дни:часы:минуты:секунды).
///
/// ```
/// # use std::time::Duration;
/// # use redup_primitives::parse_duration;
/// assert_eq!(parse_duration("5d4h")?, Duration::from_secs(5 * 86_400 + 4 * 3_600));
/// assert_eq!(parse_duration("500ms")?, Duration::from_millis(500));
/// assert_eq!(parse_duration("0")?, Duration::ZERO);
/// assert_eq!(parse_duration("01:02:03")?, Duration::from_secs(3_723));
/// assert_eq!(
///     parse_duration("4.01:02:03.005")?,
///     Duration::from_secs(4 * 86_400 + 3_723) + Duration::from_millis(5)
/// );
/// assert_eq!(
///     parse_duration("4d1d").unwrap_err().to_string(),
///     "duration unit 'd' must not follow 'd'"
/// );
/// # Ok::<(), redup_primitives::DurationError>(())
/// ```
///
/// # Ошибки
///
/// Возвращает [`DurationError::Negative`] для записи со знаком минус;
/// [`DurationError::MissingUnit`], [`DurationError::ExpectedNumber`],
/// [`DurationError::UnknownUnit`] и [`DurationError::OutOfOrder`] для испорченной записи по
/// единицам; [`DurationError::InvalidClock`] для испорченной записи через двоеточие;
/// [`DurationError::TooLarge`], если длительность не помещается в [`Duration`].
pub fn parse_duration(text: &str) -> Result<Duration, DurationError> {
    if text.is_empty() {
        return Ok(Duration::ZERO);
    }
    if text.starts_with('-') {
        return Err(DurationError::Negative);
    }
    if text.contains(':') {
        read_clock(text)
    } else {
        read_units(text)
    }
}

/// Записывает длительность всеми значащими единицами: `4d1h2m3s`.
///
/// Нулевые единицы пропускаются, нулевая длительность записывается `0s`. Запись читается обратно
/// без потерь.
///
/// ```
/// # use std::time::Duration;
/// # use redup_primitives::format_duration;
/// assert_eq!(format_duration(Duration::from_secs(4 * 86_400 + 3_723)), "4d1h2m3s");
/// assert_eq!(format_duration(Duration::from_secs(3_601)), "1h1s");
/// assert_eq!(format_duration(Duration::ZERO), "0s");
/// ```
pub fn format_duration(value: Duration) -> String {
    let mut rest = value.as_nanos();
    let mut text = String::new();
    for (unit, nanos) in UNITS {
        if rest >= nanos {
            let count = rest / nanos;
            rest %= nanos;
            text.push_str(&count.to_string());
            text.push_str(unit);
        }
    }
    if text.is_empty() {
        text.push_str("0s");
    }
    text
}

/// Читает запись по единицам: пары «число и единица» в порядке убывания.
fn read_units(text: &str) -> Result<Duration, DurationError> {
    if text == "0" {
        return Ok(Duration::ZERO);
    }

    let mut rest = text;
    let mut total: u128 = 0;
    let mut previous: Option<(usize, &'static str)> = None;
    while !rest.is_empty() {
        let digit_count = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digit_count == 0 {
            return Err(DurationError::ExpectedNumber);
        }
        let (number, tail) = rest.split_at(digit_count);
        let unit_end = tail
            .char_indices()
            .find(|(_, c)| !c.is_alphabetic())
            .map_or(tail.len(), |(i, _)| i);
        if unit_end == 0 {
            return Err(DurationError::MissingUnit);
        }
        let (unit, leftover) = tail.split_at(unit_end);

        let (rank, name, nanos) = UNITS
            .iter()
            .enumerate()
            .find(|(_, (known, _))| *known == unit)
            .map(|(rank, (name, nanos))| (rank, *name, *nanos))
            .ok_or_else(|| DurationError::UnknownUnit(unit.to_owned()))?;
        if let Some((previous_rank, previous_unit)) = previous {
            // Единицы идут в порядке убывания, поэтому ранг растёт.
            if rank <= previous_rank {
                return Err(DurationError::OutOfOrder {
                    first: previous_unit,
                    second: name,
                });
            }
        }
        previous = Some((rank, name));

        let number: u128 = number.parse().map_err(|_| DurationError::TooLarge)?;
        let amount = number.checked_mul(nanos).ok_or(DurationError::TooLarge)?;
        total = total.checked_add(amount).ok_or(DurationError::TooLarge)?;
        rest = leftover;
    }
    from_nanos(total)
}

/// Читает запись через двоеточие: «[дни.]часы:минуты[:секунды[.доли]]» или
/// «дни:часы:минуты:секунды».
fn read_clock(text: &str) -> Result<Duration, DurationError> {
    let first_colon = text.find(':').ok_or(DurationError::InvalidClock)?;

    // Доли секунды стоят после точки, следующей за двоеточием; точка до двоеточия отделяет дни.
    let (clock, fraction) = match text.rfind('.') {
        Some(dot) if dot > first_colon => (&text[..dot], Some(&text[dot + 1..])),
        _ => (text, None),
    };

    let components: Vec<&str> = clock.split(':').collect();
    // Часы, минуты и секунды; дни могут отсутствовать.
    let (days, hours, minutes, seconds) = match components.as_slice() {
        [days, hours, minutes, seconds] => (Some(*days), *hours, *minutes, Some(*seconds)),
        [first, minutes, seconds] => {
            let (days, hours) = split_days(first)?;
            (days, hours, *minutes, Some(*seconds))
        }
        [first, minutes] => {
            let (days, hours) = split_days(first)?;
            (days, hours, *minutes, None)
        }
        _ => return Err(DurationError::InvalidClock),
    };

    let days = match days {
        None => 0,
        Some(days) => component(Some(days))?,
    };
    let hours = component(Some(hours))?;
    let minutes = component(Some(minutes))?;
    let seconds = match seconds {
        None => 0,
        Some(seconds) => component(Some(seconds))?,
    };
    if minutes > 59 || seconds > 59 {
        return Err(DurationError::InvalidClock);
    }
    let fraction = match fraction {
        None => 0,
        Some(digits) if digits.len() <= MAX_FRACTION_DIGITS => {
            let zeros = u32::try_from(MAX_FRACTION_DIGITS - digits.len()).unwrap_or(u32::MAX);
            component(Some(digits))? * 10_u128.pow(zeros)
        }
        Some(_) => return Err(DurationError::InvalidClock),
    };

    let mut total: u128 = 0;
    for (count, unit) in [
        (days, DAY),
        (hours, HOUR),
        (minutes, MINUTE),
        (seconds, SECOND),
    ] {
        let amount = count.checked_mul(unit).ok_or(DurationError::TooLarge)?;
        total = total.checked_add(amount).ok_or(DurationError::TooLarge)?;
    }
    total = total.checked_add(fraction).ok_or(DurationError::TooLarge)?;
    from_nanos(total)
}

/// Разделяет первый компонент записи на дни и часы: `4.01` даёт `4` дней и `01` час.
fn split_days(first: &str) -> Result<(Option<&str>, &str), DurationError> {
    match first.split_once('.') {
        Some((days, hours)) => Ok((Some(days), hours)),
        None => Ok((None, first)),
    }
}

/// Читает компонент записи через двоеточие: неотрицательное число из одних цифр.
fn component(part: Option<&str>) -> Result<u128, DurationError> {
    part.and_then(number).ok_or(DurationError::InvalidClock)
}

/// Читает неотрицательное целое из цифр; пустая строка и лишние символы не читаются.
fn number(digits: &str) -> Option<u128> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Собирает длительность из числа наносекунд.
fn from_nanos(nanos: u128) -> Result<Duration, DurationError> {
    let seconds = u64::try_from(nanos / SECOND).map_err(|_| DurationError::TooLarge)?;
    let nanos = u32::try_from(nanos % SECOND).map_err(|_| DurationError::TooLarge)?;
    Ok(Duration::new(seconds, nanos))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{DurationError, format_duration, parse_duration};

    /// Строит длительность из секунд и наносекунд.
    const fn of(secs: u64, nanos: u32) -> Duration {
        Duration::new(secs, nanos)
    }

    /// Проверяет таблицу «запись → длительность».
    fn reads(cases: &[(&str, Duration)]) {
        for (text, expected) in cases {
            assert_eq!(parse_duration(text), Ok(*expected), "read {text:?}");
        }
    }

    /// Проверяет таблицу «длительность → запись».
    fn writes(cases: &[(Duration, &str)]) {
        for (value, expected) in cases {
            assert_eq!(format_duration(*value), *expected, "write {value:?}");
        }
    }

    const SECOND: u64 = 1;
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    const YEAR: u64 = 365 * DAY;

    #[test]
    fn reads_zero() {
        reads(&[
            ("", Duration::ZERO),
            ("0", Duration::ZERO),
            ("0s", Duration::ZERO),
            ("0ms", Duration::ZERO),
            ("0d", Duration::ZERO),
            ("0y", Duration::ZERO),
            ("0:00", Duration::ZERO),
            ("00:00", Duration::ZERO),
        ]);
    }

    #[test]
    fn reads_single_unit() {
        reads(&[
            ("11s", of(11 * SECOND, 0)),
            ("30s", of(30 * SECOND, 0)),
            ("5m", of(5 * MINUTE, 0)),
            ("2d", of(2 * DAY, 0)),
            ("1w", of(7 * DAY, 0)),
            ("1y", of(YEAR, 0)),
            ("100y", of(100 * YEAR, 0)),
            ("1ms", of(0, 1_000_000)),
            ("500ms", of(0, 500_000_000)),
            ("100us", of(0, 100_000)),
            ("13us", of(0, 13_000)),
            ("1ns", of(0, 1)),
            ("150ns", of(0, 150)),
        ]);
    }

    #[test]
    fn reads_units_in_descending_order() {
        let value = of(4 * DAY + HOUR + 2 * MINUTE + 3 * SECOND, 0);
        reads(&[
            ("1h30m", of(HOUR + 30 * MINUTE, 0)),
            ("15m8s", of(15 * MINUTE + 8 * SECOND, 0)),
            ("4d1h2m3s", value),
            ("3d25h2m3s", value),
            ("1s500ms", of(SECOND, 500_000_000)),
            ("1d0h5m", of(DAY + 5 * MINUTE, 0)),
            ("36h", of(36 * HOUR, 0)),
            ("1w2d", of(9 * DAY, 0)),
            ("53500us", of(0, 53_500_000)),
            (
                "1y1w1d1h1m1s1ms1us1ns",
                of(YEAR + 8 * DAY + HOUR + MINUTE + SECOND, 1_001_001),
            ),
        ]);
    }

    #[test]
    fn reads_clock_notation() {
        reads(&[
            ("01:02:03", of(HOUR + 2 * MINUTE + 3 * SECOND, 0)),
            ("001:02:03", of(HOUR + 2 * MINUTE + 3 * SECOND, 0)),
            (
                "4.01:02:03",
                of(4 * DAY + HOUR + 2 * MINUTE + 3 * SECOND, 0),
            ),
            ("1.02:03", of(DAY + 2 * HOUR + 3 * MINUTE, 0)),
            (
                "1.02:03:04.005",
                of(DAY + 2 * HOUR + 3 * MINUTE + 4 * SECOND, 5_000_000),
            ),
            (
                "1.02:03:04.0050000",
                of(DAY + 2 * HOUR + 3 * MINUTE + 4 * SECOND, 5_000_000),
            ),
            ("1:2:3:4", of(DAY + 2 * HOUR + 3 * MINUTE + 4 * SECOND, 0)),
            ("1.5:02:03", of(DAY + 5 * HOUR + 2 * MINUTE + 3 * SECOND, 0)),
            ("1:02.5", of(HOUR + 2 * MINUTE, 500_000_000)),
            ("1:30", of(HOUR + 30 * MINUTE, 0)),
            ("1:5", of(HOUR + 5 * MINUTE, 0)),
            ("1.2:30", of(DAY + 2 * HOUR + 30 * MINUTE, 0)),
            ("0.0:00:01", of(SECOND, 0)),
            ("1:02:03.5", of(HOUR + 2 * MINUTE + 3 * SECOND, 500_000_000)),
            (
                "1:02:03.123456789",
                of(HOUR + 2 * MINUTE + 3 * SECOND, 123_456_789),
            ),
            ("30:00", of(30 * HOUR, 0)),
            ("123:45", of(123 * HOUR + 45 * MINUTE, 0)),
        ]);
    }

    #[test]
    fn rejects_negative_duration() {
        for text in ["-", "-5s", "-01:00:00", "-0s"] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::Negative),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_number_without_unit() {
        for text in ["5", "00", "1h30", "1.5h"] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::MissingUnit),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_unit_without_number() {
        for text in ["s", "ms", "1h m", "1ms s", "1h5m s"] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::ExpectedNumber),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_unknown_unit() {
        for (text, unit) in [
            ("1S", "S"),
            ("1MS", "MS"),
            ("1Ms", "Ms"),
            ("1sec", "sec"),
            ("1H", "H"),
            ("1e3", "e"),
        ] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::UnknownUnit(unit.to_owned())),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_units_out_of_order_or_repeated() {
        let cases = [
            ("1h2d", "h", "d"),
            ("1h1h", "h", "h"),
            ("30m90m", "m", "m"),
            ("5s5s", "s", "s"),
            ("1ms1s", "ms", "s"),
            ("1y1d1w", "d", "w"),
            ("1s1ms1s", "ms", "s"),
        ];
        for (text, first, second) in cases {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::OutOfOrder { first, second }),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_malformed_clock_notation() {
        for text in [
            ":",
            ":30",
            "1::00",
            "1:02:03:",
            "1:02:03.1234567890",
            "1:02:03.",
            "1:060",
            "1:02:60",
            "1:02:03,5",
            "a:00",
            "1:h:00",
            "1.2:3.4:05",
        ] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::InvalidClock),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_duration_beyond_range() {
        for text in [
            "18446744073709551616s",
            "600000000000y",
            "999999999999y",
            "340282366920938463463374607431768211455s",
            "340282366920938463463374607431768211455.00:00:00",
        ] {
            assert_eq!(
                parse_duration(text),
                Err(DurationError::TooLarge),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn accepts_duration_near_the_upper_bound() {
        let longest = of(u64::MAX, 999_999_999);
        assert_eq!(parse_duration(&format_duration(longest)), Ok(longest));
        assert!(parse_duration("584000000000y").is_ok());
    }

    #[test]
    fn writes_zero_as_0s() {
        assert_eq!(format_duration(Duration::ZERO), "0s");
    }

    #[test]
    fn writes_single_unit() {
        writes(&[
            (of(30 * SECOND, 0), "30s"),
            (of(2 * SECOND, 0), "2s"),
            (of(2 * DAY, 0), "2d"),
            (of(7 * DAY, 0), "1w"),
            (of(0, 500_000_000), "500ms"),
            (of(0, 100_000), "100us"),
            (of(0, 13_000), "13us"),
            (of(0, 1), "1ns"),
        ]);
    }

    #[test]
    fn writes_all_significant_units() {
        writes(&[
            (of(HOUR + 30 * MINUTE, 0), "1h30m"),
            (of(15 * MINUTE + 8 * SECOND, 0), "15m8s"),
            (of(HOUR + SECOND, 0), "1h1s"),
            (of(HOUR + 2 * MINUTE + 3 * SECOND, 0), "1h2m3s"),
            (of(DAY + 5 * MINUTE, 0), "1d5m"),
            (of(36 * HOUR, 0), "1d12h"),
            (of(9 * DAY, 0), "1w2d"),
            (of(YEAR, 0), "1y"),
            (of(YEAR + DAY, 0), "1y1d"),
            (of(4 * DAY + HOUR + 2 * MINUTE + 3 * SECOND, 0), "4d1h2m3s"),
            (of(0, 53_500_000), "53ms500us"),
            (
                of(YEAR + 8 * DAY + HOUR + MINUTE + SECOND, 1_001_001),
                "1y1w1d1h1m1s1ms1us1ns",
            ),
        ]);
    }

    #[test]
    fn reads_its_own_writing() {
        let mut values = vec![Duration::ZERO, of(u64::MAX, 999_999_999)];
        for secs in [
            0,
            SECOND,
            59,
            MINUTE,
            MINUTE + SECOND,
            HOUR - SECOND,
            HOUR,
            HOUR + SECOND,
            DAY - SECOND,
            DAY,
            DAY + SECOND,
            7 * DAY,
            YEAR,
            YEAR + 366 * DAY + SECOND,
        ] {
            for nanos in [0, 1, 999, 1_000, 1_000_000, 1_500_000_001, 999_999_999] {
                values.push(of(secs, nanos));
            }
        }
        for value in values {
            let text = format_duration(value);
            assert_eq!(parse_duration(&text), Ok(value), "read back {text:?}");
        }
    }
}
