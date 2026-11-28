//! Ошибка чтения отпечатка.

use std::fmt;

/// Ошибка чтения отпечатка из текста.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hash128Error;

impl fmt::Display for Hash128Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected 1 to 32 hexadecimal digits")
    }
}

impl std::error::Error for Hash128Error {}

#[cfg(test)]
mod tests {
    use super::Hash128Error;

    #[test]
    fn message_is_in_english() {
        assert_eq!(
            Hash128Error.to_string(),
            "expected 1 to 32 hexadecimal digits"
        );
    }
}
