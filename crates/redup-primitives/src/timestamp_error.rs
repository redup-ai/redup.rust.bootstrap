//! Ошибка чтения момента времени.

use std::fmt;

/// Ошибка чтения момента времени из текста.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimestampError {
    /// Строка пуста.
    Empty,
    /// Дата испорчена: неверная запись или несуществующий день.
    InvalidDate,
    /// Время суток испорчено: неверная запись или значение вне диапазона.
    InvalidTime,
    /// Доли секунды испорчены: нет цифр после точки или их больше девяти.
    InvalidFraction,
    /// Смещение зоны испорчено: неверная запись или значение вне диапазона.
    InvalidOffset,
    /// После значения стоят лишние символы.
    Trailing,
    /// Момент выходит за пределы 0000–9999 годов.
    OutOfRange,
}

impl fmt::Display for TimestampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "timestamp is empty",
            Self::InvalidDate => "invalid timestamp date",
            Self::InvalidTime => "invalid timestamp time",
            Self::InvalidFraction => "invalid timestamp fraction of a second",
            Self::InvalidOffset => "invalid timestamp zone offset",
            Self::Trailing => "timestamp has trailing characters",
            Self::OutOfRange => "timestamp is out of range",
        })
    }
}

impl std::error::Error for TimestampError {}

#[cfg(test)]
mod tests {
    use super::TimestampError;

    #[test]
    fn messages_are_in_english_and_name_the_cause() {
        assert_eq!(TimestampError::Empty.to_string(), "timestamp is empty");
        assert_eq!(
            TimestampError::InvalidDate.to_string(),
            "invalid timestamp date"
        );
        assert_eq!(
            TimestampError::InvalidTime.to_string(),
            "invalid timestamp time"
        );
        assert_eq!(
            TimestampError::InvalidFraction.to_string(),
            "invalid timestamp fraction of a second"
        );
        assert_eq!(
            TimestampError::InvalidOffset.to_string(),
            "invalid timestamp zone offset"
        );
        assert_eq!(
            TimestampError::Trailing.to_string(),
            "timestamp has trailing characters"
        );
        assert_eq!(
            TimestampError::OutOfRange.to_string(),
            "timestamp is out of range"
        );
    }
}
