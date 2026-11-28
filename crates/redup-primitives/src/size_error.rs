//! Ошибка разбора целого числа с суффиксом кратности.

use std::fmt;

/// Ошибка чтения целого числа с суффиксом кратности.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SizeError {
    /// Строка пуста.
    Empty,
    /// Строка не является числом: нет цифр, испорчен префикс `0x`, после числа стоят лишние символы.
    Invalid,
    /// Суффикс не обозначает порядок кратности, например `q` или `i` без буквы порядка.
    UnknownSuffix(String),
    /// Число не помещается в 128 бит.
    TooLarge,
    /// Число выходит за границы целевого типа.
    OutOfRange(i128),
}

impl fmt::Display for SizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("size is empty"),
            Self::Invalid => f.write_str("invalid size"),
            Self::UnknownSuffix(suffix) => write!(f, "unknown size suffix '{suffix}'"),
            Self::TooLarge => f.write_str("size is too large"),
            Self::OutOfRange(value) => write!(f, "size {value} is out of range"),
        }
    }
}

impl std::error::Error for SizeError {}

#[cfg(test)]
mod tests {
    use super::SizeError;

    #[test]
    fn messages_are_in_english_and_name_the_cause() {
        assert_eq!(SizeError::Empty.to_string(), "size is empty");
        assert_eq!(SizeError::Invalid.to_string(), "invalid size");
        assert_eq!(
            SizeError::UnknownSuffix("q".to_owned()).to_string(),
            "unknown size suffix 'q'"
        );
        assert_eq!(SizeError::TooLarge.to_string(), "size is too large");
        assert_eq!(
            SizeError::OutOfRange(70_000).to_string(),
            "size 70000 is out of range"
        );
    }
}
