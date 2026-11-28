//! Ошибка чтения адреса службы.

use std::fmt;

/// Ошибка чтения адреса из текста.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    /// Строка пуста или состоит только из пробелов и разделителей `;`.
    Empty,
    /// Хост пуст, содержит недопустимые символы или адрес IPv6 в скобках испорчен.
    InvalidHost(String),
    /// Порт не является числом от 1 до 65535.
    InvalidPort(String),
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("address is empty"),
            Self::InvalidHost(host) => write!(f, "invalid address host '{host}'"),
            Self::InvalidPort(port) => write!(f, "invalid address port '{port}'"),
        }
    }
}

impl std::error::Error for AddressError {}

#[cfg(test)]
mod tests {
    use super::AddressError;

    #[test]
    fn messages_are_in_english_and_name_the_cause() {
        assert_eq!(AddressError::Empty.to_string(), "address is empty");
        assert_eq!(
            AddressError::InvalidHost("h_1".to_owned()).to_string(),
            "invalid address host 'h_1'"
        );
        assert_eq!(
            AddressError::InvalidPort("99999".to_owned()).to_string(),
            "invalid address port '99999'"
        );
    }
}
