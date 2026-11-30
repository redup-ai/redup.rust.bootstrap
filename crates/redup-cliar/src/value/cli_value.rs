//! Значение аргумента: чтение из строки и запись в строку.

use std::time::Duration;

use redup_primitives::{
    Address, Hash128, Timestamp, format_duration, format_size, parse_duration, parse_size,
};
use uuid::Uuid;

use super::quoting::{dequote, enquote};

/// Значение, которое читается из аргумента командной строки и пишется обратно.
///
/// Запись должна читаться тем же разбором: это свойство проверяется тестами «разбор после
/// печати». Строки обрамляются кавычками, если содержат пробел или запятую.
pub trait CliValue: Sized {
    /// Прочитать значение.
    ///
    /// # Ошибки
    ///
    /// Текст ошибки пригоден для показа пользователю.
    fn parse(text: &str) -> Result<Self, String>;

    /// Записать значение.
    fn format(&self) -> String;
}

macro_rules! integer_value {
    ($($type:ty),+ $(,)?) => {
        $(
            impl CliValue for $type {
                fn parse(text: &str) -> Result<Self, String> {
                    parse_size::<Self>(text.trim()).map_err(|error| error.to_string())
                }

                fn format(&self) -> String {
                    format_size(*self)
                }
            }
        )+
    };
}

integer_value!(i8, i16, i32, i64, u8, u16, u32, u64);

impl CliValue for f32 {
    fn parse(text: &str) -> Result<Self, String> {
        text.trim()
            .parse()
            .map_err(|_| format!("'{text}' is not a 32-bit floating point number"))
    }

    fn format(&self) -> String {
        format!("{self:.4}")
    }
}

impl CliValue for f64 {
    fn parse(text: &str) -> Result<Self, String> {
        text.trim()
            .parse()
            .map_err(|_| format!("'{text}' is not a 64-bit floating point number"))
    }

    fn format(&self) -> String {
        format!("{self:.6}")
    }
}

impl CliValue for bool {
    fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "y" | "on" | "+" => Ok(true),
            "false" | "0" | "no" | "n" | "off" | "-" => Ok(false),
            _ => Err(format!("'{text}' is not a boolean value")),
        }
    }

    fn format(&self) -> String {
        if *self { "true" } else { "false" }.to_owned()
    }
}

impl CliValue for String {
    fn parse(text: &str) -> Result<Self, String> {
        Ok(dequote(text))
    }

    fn format(&self) -> String {
        enquote(self)
    }
}

impl CliValue for Duration {
    fn parse(text: &str) -> Result<Self, String> {
        parse_duration(text.trim()).map_err(|error| error.to_string())
    }

    fn format(&self) -> String {
        format_duration(*self)
    }
}

impl CliValue for Address {
    fn parse(text: &str) -> Result<Self, String> {
        Address::parse(text.trim()).map_err(|error| error.to_string())
    }

    fn format(&self) -> String {
        self.to_string()
    }
}

impl CliValue for Timestamp {
    fn parse(text: &str) -> Result<Self, String> {
        text.trim()
            .parse()
            .map_err(|error: redup_primitives::TimestampError| error.to_string())
    }

    fn format(&self) -> String {
        self.to_string()
    }
}

impl CliValue for Hash128 {
    fn parse(text: &str) -> Result<Self, String> {
        text.trim()
            .parse()
            .map_err(|error: redup_primitives::Hash128Error| error.to_string())
    }

    fn format(&self) -> String {
        self.to_string()
    }
}

impl CliValue for Uuid {
    fn parse(text: &str) -> Result<Self, String> {
        Uuid::parse_str(text.trim()).map_err(|error| error.to_string())
    }

    fn format(&self) -> String {
        self.hyphenated().to_string()
    }
}

impl<T: CliValue> CliValue for Option<T> {
    fn parse(text: &str) -> Result<Self, String> {
        if text.trim() == "null" || text.trim() == "~" {
            return Ok(None);
        }
        T::parse(text).map(Some)
    }

    fn format(&self) -> String {
        match self {
            Some(value) => value.format(),
            None => "null".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use redup_primitives::Address;
    use uuid::Uuid;

    use super::CliValue;

    #[test]
    fn integers_accept_suffixes_and_format_compactly() {
        assert_eq!(i32::parse("2k"), Ok(2000));
        assert_eq!(i32::parse("-3k"), Ok(-3000));
        assert_eq!(u64::parse("2M"), Ok(2_000_000));
        assert_eq!(i32::parse("2k").unwrap().format(), "2k");
    }

    #[test]
    fn floats_keep_fixed_precision() {
        assert_eq!(f32::parse("3.25"), Ok(3.25));
        assert_eq!(f32::parse("0").unwrap().format(), "0.0000");
        assert_eq!(f64::parse("-2.5").unwrap().format(), "-2.500000");
    }

    #[test]
    fn booleans_accept_words_and_signs() {
        assert_eq!(bool::parse("YES"), Ok(true));
        assert_eq!(bool::parse("-"), Ok(false));
        assert!(bool::parse("maybe").is_err());
    }

    #[test]
    fn strings_are_quoted_when_needed() {
        assert_eq!(String::parse("'hello world'"), Ok("hello world".to_owned()));
        assert_eq!("hello world".to_owned().format(), "'hello world'");
        assert_eq!("a,b".to_owned().format(), "'a,b'");
        assert_eq!(String::new().format(), "''");
    }

    #[test]
    fn nullable_values_use_null_token() {
        assert_eq!(Option::<i32>::parse("null"), Ok(None));
        assert_eq!(Option::<i32>::parse("~"), Ok(None));
        assert_eq!(Option::<i32>::parse("42"), Ok(Some(42)));
        assert_eq!(None::<i32>.format(), "null");
    }

    #[test]
    fn durations_addresses_and_identifiers_round_trip() {
        assert_eq!(Duration::parse("500ms"), Ok(Duration::from_millis(500)));
        assert_eq!(Duration::from_millis(500).format(), "500ms");
        let address = Address::parse("127.0.0.1:4200").unwrap();
        assert_eq!(CliValue::parse(&address.format()), Ok(address));
        let value = Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
        assert_eq!(CliValue::parse(&value.format()), Ok(value));
    }
}
