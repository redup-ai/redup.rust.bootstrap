//! Ошибка чтения длительности.

use std::fmt;

/// Ошибка чтения длительности из текста.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DurationError {
    /// Длительность записана со знаком минус.
    Negative,
    /// Обозначению единицы не предшествует число: строка начинается с обозначения, либо два
    /// обозначения идут подряд.
    ExpectedNumber,
    /// Числу не хватает обозначения единицы, например `5` или `1h30`.
    MissingUnit,
    /// Обозначение единицы неизвестно.
    UnknownUnit(String),
    /// Единицы идут не в порядке убывания: `second` стоит после `first`.
    OutOfOrder {
        /// Единица, которая стоит раньше.
        first: &'static str,
        /// Единица, которая стоит после неё.
        second: &'static str,
    },
    /// Запись через двоеточие испорчена: не хватает компонентов или в них есть лишние символы.
    InvalidClock,
    /// Длительность не помещается в [`std::time::Duration`].
    TooLarge,
}

impl fmt::Display for DurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Negative => f.write_str("duration must not be negative"),
            Self::ExpectedNumber => f.write_str("duration unit is not preceded by a number"),
            Self::MissingUnit => f.write_str("duration number is not followed by a unit"),
            Self::UnknownUnit(unit) => write!(f, "unknown duration unit '{unit}'"),
            Self::OutOfOrder { first, second } => {
                write!(f, "duration unit '{second}' must not follow '{first}'")
            }
            Self::InvalidClock => f.write_str("invalid duration"),
            Self::TooLarge => f.write_str("duration is too large"),
        }
    }
}

impl std::error::Error for DurationError {}

#[cfg(test)]
mod tests {
    use super::DurationError;

    #[test]
    fn messages_are_in_english_and_name_the_cause() {
        assert_eq!(
            DurationError::Negative.to_string(),
            "duration must not be negative"
        );
        assert_eq!(
            DurationError::ExpectedNumber.to_string(),
            "duration unit is not preceded by a number"
        );
        assert_eq!(
            DurationError::MissingUnit.to_string(),
            "duration number is not followed by a unit"
        );
        assert_eq!(
            DurationError::UnknownUnit("sec".to_owned()).to_string(),
            "unknown duration unit 'sec'"
        );
        assert_eq!(
            DurationError::OutOfOrder {
                first: "h",
                second: "d"
            }
            .to_string(),
            "duration unit 'd' must not follow 'h'"
        );
        assert_eq!(DurationError::InvalidClock.to_string(), "invalid duration");
        assert_eq!(DurationError::TooLarge.to_string(), "duration is too large");
    }
}
