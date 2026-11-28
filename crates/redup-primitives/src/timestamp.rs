//! Момент времени в UTC с точностью до секунды: `2026-11-28 17:35:04Z`.

use std::fmt;
use std::str::FromStr;

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::timestamp_error::TimestampError;

/// Предельное число цифр в долях секунды.
const MAX_FRACTION_DIGITS: usize = 9;
/// Наименьший поддерживаемый год.
const MIN_YEAR: i32 = 0;
/// Наибольший поддерживаемый год.
const MAX_YEAR: i32 = 9999;

/// Момент времени в UTC с точностью до секунды, в пределах 0000–9999 годов.
///
/// Запись отличается от RFC 3339 пробелом вместо `T`. Читаются обе записи: с `T` или пробелом,
/// со смещением зоны и долями секунды. Момент без смещения относится к UTC, доли секунды
/// отбрасываются. Одна дата без времени означает полночь.
///
/// ```
/// # use redup_primitives::Timestamp;
/// let moment: Timestamp = "2026-11-28 17:35:04Z".parse()?;
/// assert_eq!(moment.to_string(), "2026-11-28 17:35:04Z");
/// assert_eq!(moment.as_unix_seconds(), 1_795_887_304);
///
/// // RFC 3339 читается тем же моментом; смещение зоны учитывается.
/// let same: Timestamp = "2026-11-28T20:35:04+03:00".parse()?;
/// assert_eq!(same, moment);
/// assert_eq!(Timestamp::UNIX_EPOCH.to_string(), "1970-01-01 00:00:00Z");
///
/// // Дата без времени — полночь; доли секунды отбрасываются.
/// assert_eq!("2026-11-28".parse::<Timestamp>()?.to_string(), "2026-11-28 00:00:00Z");
/// assert_eq!("2026-11-28 17:35:04.999Z".parse::<Timestamp>()?, moment);
/// # Ok::<(), redup_primitives::TimestampError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timestamp(OffsetDateTime);

impl Timestamp {
    /// Начало отсчёта: `1970-01-01 00:00:00Z`.
    pub const UNIX_EPOCH: Self = Self(OffsetDateTime::UNIX_EPOCH);

    /// Строит момент по числу секунд от `1970-01-01 00:00:00Z`.
    ///
    /// # Ошибки
    ///
    /// Возвращает [`TimestampError::OutOfRange`], если момент выходит за пределы 0000–9999 годов.
    pub const fn from_unix_seconds(seconds: i64) -> Result<Self, TimestampError> {
        match OffsetDateTime::from_unix_timestamp(seconds) {
            Ok(moment) if moment.year() >= MIN_YEAR && moment.year() <= MAX_YEAR => {
                Ok(Self(moment))
            }
            _ => Err(TimestampError::OutOfRange),
        }
    }

    /// Число секунд от `1970-01-01 00:00:00Z`, без долей.
    pub const fn as_unix_seconds(self) -> i64 {
        self.0.unix_timestamp()
    }
}

impl FromStr for Timestamp {
    type Err = TimestampError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = text.as_bytes();
        if bytes.is_empty() {
            return Err(TimestampError::Empty);
        }

        let year = quad(bytes, 0).ok_or(TimestampError::InvalidDate)?;
        expect_byte(bytes, 4, b'-').ok_or(TimestampError::InvalidDate)?;
        let month = pair(bytes, 5).ok_or(TimestampError::InvalidDate)?;
        expect_byte(bytes, 7, b'-').ok_or(TimestampError::InvalidDate)?;
        let day = pair(bytes, 8).ok_or(TimestampError::InvalidDate)?;
        let mut position = 10;

        // Время суток необязательно; отделяется буквой `T` или пробелом.
        let (hour, minute, second) = if position == bytes.len() {
            (0, 0, 0)
        } else {
            if !matches!(bytes.get(position), Some(b'T' | b't' | b' ')) {
                return Err(TimestampError::InvalidTime);
            }
            position += 1;
            let hour = pair(bytes, position).ok_or(TimestampError::InvalidTime)?;
            expect_byte(bytes, position + 2, b':').ok_or(TimestampError::InvalidTime)?;
            let minute = pair(bytes, position + 3).ok_or(TimestampError::InvalidTime)?;
            expect_byte(bytes, position + 5, b':').ok_or(TimestampError::InvalidTime)?;
            let second = pair(bytes, position + 6).ok_or(TimestampError::InvalidTime)?;
            position += 8;
            if hour > 23 || minute > 59 || second > 59 {
                return Err(TimestampError::InvalidTime);
            }

            // Доли секунды отбрасываются.
            if matches!(bytes.get(position), Some(b'.' | b',')) {
                let start = position + 1;
                position = start
                    + bytes[start..]
                        .iter()
                        .take_while(|byte| byte.is_ascii_digit())
                        .count();
                let digits = position - start;
                if digits == 0 || digits > MAX_FRACTION_DIGITS {
                    return Err(TimestampError::InvalidFraction);
                }
            }
            (hour, minute, second)
        };

        // Смещение зоны; без него момент относится к UTC.
        let offset_minutes = match bytes.get(position) {
            None => 0,
            Some(b'Z') | Some(b'z') => {
                position += 1;
                0
            }
            Some(sign @ (b'+' | b'-')) => {
                let negative = *sign == b'-';
                position += 1;
                let hours = pair(bytes, position).ok_or(TimestampError::InvalidOffset)?;
                expect_byte(bytes, position + 2, b':').ok_or(TimestampError::InvalidOffset)?;
                let minutes = pair(bytes, position + 3).ok_or(TimestampError::InvalidOffset)?;
                position += 5;
                if hours > 23 || minutes > 59 {
                    return Err(TimestampError::InvalidOffset);
                }
                let offset = i32::try_from(hours * 60 + minutes).unwrap_or(i32::MAX);
                if negative { -offset } else { offset }
            }
            Some(_) => return Err(TimestampError::InvalidOffset),
        };
        if position != bytes.len() {
            return Err(TimestampError::Trailing);
        }

        let month = u8::try_from(month).map_err(|_| TimestampError::InvalidDate)?;
        let month = Month::try_from(month).map_err(|_| TimestampError::InvalidDate)?;
        let date = Date::from_calendar_date(year, month, byte(day, TimestampError::InvalidDate)?)
            .map_err(|_| TimestampError::InvalidDate)?;
        let time = Time::from_hms(
            byte(hour, TimestampError::InvalidTime)?,
            byte(minute, TimestampError::InvalidTime)?,
            byte(second, TimestampError::InvalidTime)?,
        )
        .map_err(|_| TimestampError::InvalidTime)?;
        let offset = UtcOffset::from_whole_seconds(offset_minutes * 60)
            .map_err(|_| TimestampError::InvalidOffset)?;
        let moment = PrimitiveDateTime::new(date, time).assume_offset(offset);
        Self::from_unix_seconds(moment.unix_timestamp())
    }
}

/// Записывает момент в UTC: `2026-11-28 17:35:04Z`.
impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z",
            self.0.year(),
            u8::from(self.0.month()),
            self.0.day(),
            self.0.hour(),
            self.0.minute(),
            self.0.second()
        )
    }
}

impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Timestamp({self})")
    }
}

/// Переводит число в байт, если оно уместилось.
fn byte(value: u32, error: TimestampError) -> Result<u8, TimestampError> {
    u8::try_from(value).map_err(|_| error)
}

/// Читает две цифры с заданной позиции.
fn pair(bytes: &[u8], at: usize) -> Option<u32> {
    let tens = bytes
        .get(at)
        .filter(|byte| byte.is_ascii_digit())
        .copied()?;
    let ones = bytes
        .get(at + 1)
        .filter(|byte| byte.is_ascii_digit())
        .copied()?;
    Some(u32::from(tens - b'0') * 10 + u32::from(ones - b'0'))
}

/// Читает четыре цифры с заданной позиции.
fn quad(bytes: &[u8], at: usize) -> Option<i32> {
    let mut value: i32 = 0;
    for index in at..at + 4 {
        let digit = i32::from(
            bytes
                .get(index)
                .filter(|byte| byte.is_ascii_digit())
                .copied()?
                - b'0',
        );
        value = value * 10 + digit;
    }
    Some(value)
}

/// Проверяет байт с заданной позиции.
fn expect_byte(bytes: &[u8], at: usize, expected: u8) -> Option<()> {
    bytes.get(at).filter(|byte| **byte == expected).map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;
    use std::collections::HashSet;

    use super::{Timestamp, TimestampError};

    /// Читает момент или сообщает ошибку чтения.
    fn read(text: &str) -> Timestamp {
        text.parse().expect(text)
    }

    #[test]
    fn writes_utc_with_space_and_z() {
        let cases = [
            (0, "1970-01-01 00:00:00Z"),
            (-1, "1969-12-31 23:59:59Z"),
            (86_399, "1970-01-01 23:59:59Z"),
            (1_795_887_304, "2026-11-28 17:35:04Z"),
            (1_709_164_800, "2024-02-29 00:00:00Z"),
            (-62_167_219_200, "0000-01-01 00:00:00Z"),
            (-62_167_219_199, "0000-01-01 00:00:01Z"),
            (253_402_300_799, "9999-12-31 23:59:59Z"),
        ];
        for (seconds, written) in cases {
            let moment = Timestamp::from_unix_seconds(seconds)
                .expect("seconds must fit the years 0000-9999");
            assert_eq!(moment.to_string(), written, "write {seconds}");
            assert_eq!(moment.as_unix_seconds(), seconds);
        }
    }

    #[test]
    fn reads_own_writing() {
        let cases = [
            ("2026-11-28 17:35:04Z", 1_795_887_304),
            ("2026-11-28T17:35:04Z", 1_795_887_304),
            ("2026-11-28t17:35:04z", 1_795_887_304),
            ("2026-11-28 17:35:04.123Z", 1_795_887_304),
            ("2026-11-28T17:35:04.123456789Z", 1_795_887_304),
            ("2026-11-28T17:35:04,5Z", 1_795_887_304),
            ("2026-11-28T17:35:04-00:00", 1_795_887_304),
            ("2026-06-14 12:34:56", 1_781_440_496),
            ("2026-11-28 17:35:04", 1_795_887_304),
            ("0000-01-01 00:00:00Z", -62_167_219_200),
            ("9999-12-31 23:59:59Z", 253_402_300_799),
        ];
        for (text, seconds) in cases {
            assert_eq!(read(text).as_unix_seconds(), seconds, "read {text:?}");
        }
    }

    #[test]
    fn treats_missing_offset_as_utc() {
        assert_eq!(read("2026-11-28 17:35:04"), read("2026-11-28T17:35:04Z"));
        assert_eq!(
            read("2026-11-28T17:35:04+03:00").to_string(),
            "2026-11-28 14:35:04Z"
        );
        assert_eq!(
            read("2026-11-28T01:30:00+03:00").to_string(),
            "2026-11-27 22:30:00Z"
        );
        assert_eq!(
            read("2026-11-28T23:30:00+01:00").to_string(),
            "2026-11-28 22:30:00Z"
        );
        assert_eq!(
            read("2026-12-31T23:00:00-02:00").to_string(),
            "2027-01-01 01:00:00Z"
        );
        assert_eq!(
            read("2026-11-28T00:00:00+05:30").to_string(),
            "2026-11-27 18:30:00Z"
        );
    }

    #[test]
    fn reads_date_alone_as_midnight() {
        assert_eq!(read("2026-06-14").to_string(), "2026-06-14 00:00:00Z");
        assert_eq!(read("2024-02-29").as_unix_seconds(), 1_709_164_800);
    }

    #[test]
    fn rejects_empty_text() {
        assert_eq!("".parse::<Timestamp>(), Err(TimestampError::Empty));
    }

    #[test]
    fn rejects_invalid_date() {
        for text in [
            "20261128",
            "2026-11",
            "2026/11/28",
            " 2026-11-28",
            "99999-01-01",
            "2026-13-01",
            "2026-00-10",
            "2026-11-00",
            "2026-11-32",
            "2026-02-30",
            "2026-02-29",
            "1900-02-29",
        ] {
            assert_eq!(
                text.parse::<Timestamp>(),
                Err(TimestampError::InvalidDate),
                "read {text:?}"
            );
        }
        assert!(read("2000-02-29").as_unix_seconds() > 0);
    }

    #[test]
    fn rejects_invalid_time() {
        let invalid = [
            "2026-11-28T",
            "2026-11-28X17:35:04Z",
            "2026-11-28Z",
            "2026-11-28T17:35Z",
            "2026-11-28T24:00:00Z",
            "2026-11-28T23:59:60Z",
            "2026-11-28T17:60:00Z",
            "2026-11-28T7:35:04Z",
        ];
        for text in invalid {
            assert_eq!(
                text.parse::<Timestamp>(),
                Err(TimestampError::InvalidTime),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_fraction() {
        for text in [
            "2026-11-28T17:35:04.Z",
            "2026-11-28T17:35:04.1234567890Z",
            "2026-11-28T17:35:04,",
            "2026-11-28T17:35:04. ",
        ] {
            assert_eq!(
                text.parse::<Timestamp>(),
                Err(TimestampError::InvalidFraction),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_offset() {
        for text in [
            "2026-11-28T17:35:04+0300",
            "2026-11-28T17:35:04+03",
            "2026-11-28T17:35:04+24:00",
            "2026-11-28T17:35:04+03:60",
            "2026-11-28T17:35:04-24:00",
            "2026-11-28T17:35:04+3:00",
            "2026-11-28T17:35:04*00:00",
        ] {
            assert_eq!(
                text.parse::<Timestamp>(),
                Err(TimestampError::InvalidOffset),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_trailing_characters() {
        for text in [
            "2026-11-28 17:35:04Z ",
            "2026-11-28T17:35:04Zjunk",
            "2026-11-28T17:35:04+03:00Z",
            "2026-11-28T17:35:04.5+03:00Z",
        ] {
            assert_eq!(
                text.parse::<Timestamp>(),
                Err(TimestampError::Trailing),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_moments_outside_supported_years() {
        assert_eq!(
            "9999-12-31T23:59:59-05:00".parse::<Timestamp>(),
            Err(TimestampError::OutOfRange)
        );
        assert_eq!(
            "0000-01-01T00:00:00+05:00".parse::<Timestamp>(),
            Err(TimestampError::OutOfRange)
        );
        assert_eq!(
            "0000-01-01T00:00:00+00:01".parse::<Timestamp>(),
            Err(TimestampError::OutOfRange)
        );
        assert_eq!(
            Timestamp::from_unix_seconds(-62_167_219_201),
            Err(TimestampError::OutOfRange)
        );
        assert_eq!(
            Timestamp::from_unix_seconds(253_402_300_800),
            Err(TimestampError::OutOfRange)
        );
        assert_eq!(
            Timestamp::from_unix_seconds(-62_167_219_200).map(Timestamp::as_unix_seconds),
            Ok(-62_167_219_200)
        );
        assert_eq!(
            Timestamp::from_unix_seconds(253_402_300_799).map(Timestamp::as_unix_seconds),
            Ok(253_402_300_799)
        );
    }

    #[test]
    fn compares_and_hashes_by_instant() {
        let moment = read("2026-11-28T17:35:04+03:00");
        let same = read("2026-11-28 14:35:04Z");
        assert_eq!(moment, same);
        assert_eq!(moment.cmp(&same), Ordering::Equal);
        assert_eq!(moment.cmp(&Timestamp::UNIX_EPOCH), Ordering::Greater);
        let set: HashSet<Timestamp> = [moment].into_iter().collect();
        assert!(set.contains(&same));
        assert_eq!(format!("{moment:?}"), "Timestamp(2026-11-28 14:35:04Z)");
    }
}
