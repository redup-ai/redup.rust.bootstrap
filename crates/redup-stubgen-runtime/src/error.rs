//! Ошибка чтения значения поля, размеченного маркером.

use std::fmt;

/// Значение поля не соответствует типу, который задаёт маркер.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerError {
    /// Текст не является идентификатором.
    Guid(String),
    /// Байтовый отпечаток имеет не ту длину: ровно 16 байт.
    HashLength(usize),
    /// Текст не является отпечатком: 32 шестнадцатеричные цифры.
    HashText(String),
}

impl fmt::Display for MarkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Guid(value) => write!(f, "the value '{value}' is not a GUID"),
            Self::HashLength(length) => {
                write!(f, "the hash value is {length} bytes, not 16")
            }
            Self::HashText(value) => {
                write!(f, "the value '{value}' is not a 128-bit hash")
            }
        }
    }
}

impl std::error::Error for MarkerError {}
