//! Типизированное чтение заголовков сообщения и имена служебных заголовков пакета.

use std::fmt;
use std::sync::Arc;

use lapin::types::{AMQPValue, FieldTable};

use crate::value::{MqArguments, MqValue};

/// Имена служебных заголовков пакета и правило их транзита в исходящие вызовы.
pub struct MqHeaderNames;

impl MqHeaderNames {
    /// Номер попытки: пишется копией повтора, читается при доставке; 1 — первая попытка.
    pub const ATTEMPT: &'static str = "x-attempt";
    /// Исходный exchange сообщения (копия повтора приходит через default exchange).
    pub const ORIGIN_EXCHANGE: &'static str = "x-origin-exchange";
    /// Исходный routing key сообщения.
    pub const ORIGIN_ROUTING_KEY: &'static str = "x-origin-routing-key";

    /// Передаётся ли заголовок сообщения в исходящие вызовы обработчика.
    ///
    /// Служебные заголовки пакета и брокера — `x-attempt`, `x-origin-*`, `x-death`,
    /// `x-first-death-*`, `x-last-death-*` — не передаются никогда.
    pub fn is_transit(name: &str) -> bool {
        if name.eq_ignore_ascii_case(Self::ATTEMPT)
            || name.eq_ignore_ascii_case(Self::ORIGIN_EXCHANGE)
            || name.eq_ignore_ascii_case(Self::ORIGIN_ROUTING_KEY)
            || name.eq_ignore_ascii_case("x-death")
        {
            return false;
        }
        !starts_with_ignore_ascii_case(name, "x-origin-")
            && !starts_with_ignore_ascii_case(name, "x-first-death-")
            && !starts_with_ignore_ascii_case(name, "x-last-death-")
    }
}

/// Заголовки сообщения, типизированные как пришли.
///
/// Строки AMQP приходят как длинные строки (байты); чтение через `get_*` проверяет тип и
/// возвращает ошибку при несовпадении, а не подставляет значение молча.
#[derive(Clone, Debug, Default)]
pub struct MqHeaders {
    table: Arc<FieldTable>,
}

impl MqHeaders {
    /// Заголовки из таблицы AMQP; пустая таблица — отсутствие заголовков.
    pub(crate) fn from_field_table(table: Option<&FieldTable>) -> Self {
        Self {
            table: Arc::new(table.cloned().unwrap_or_default()),
        }
    }

    /// Строка: длинная строка, короткая строка или массив байтов в UTF-8.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок есть, но его тип не строковый.
    pub fn get_string(&self, name: &str) -> Result<Option<String>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        match value {
            AMQPValue::LongString(value) => {
                Ok(Some(String::from_utf8_lossy(value.as_bytes()).into_owned()))
            }
            AMQPValue::ShortString(value) => Ok(Some(value.as_str().to_owned())),
            AMQPValue::ByteArray(value) => {
                Ok(Some(String::from_utf8_lossy(value.as_slice()).into_owned()))
            }
            other => Err(MqHeaderError::new(name, "string", other)),
        }
    }

    /// Целое: любой целочисленный тип AMQP в пределах `i64`.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок есть, но его тип не целочисленный.
    pub fn get_i64(&self, name: &str) -> Result<Option<i64>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        MqValue::from_amqp(value)
            .as_i64()
            .map(Some)
            .ok_or_else(|| MqHeaderError::new(name, "integer", value))
    }

    /// Целое в пределах `i32`: значение вне диапазона — ошибка типа.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок не целочисленный или не помещается в `i32`.
    pub fn get_i32(&self, name: &str) -> Result<Option<i32>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        MqValue::from_amqp(value)
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .map(Some)
            .ok_or_else(|| MqHeaderError::new(name, "int", value))
    }

    /// Логическое значение.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок есть, но его тип не логический.
    pub fn get_bool(&self, name: &str) -> Result<Option<bool>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        MqValue::from_amqp(value)
            .as_bool()
            .map(Some)
            .ok_or_else(|| MqHeaderError::new(name, "bool", value))
    }

    /// Число с плавающей точкой.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок есть, но его тип не числовой.
    pub fn get_f64(&self, name: &str) -> Result<Option<f64>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        MqValue::from_amqp(value)
            .as_f64()
            .map(Some)
            .ok_or_else(|| MqHeaderError::new(name, "double", value))
    }

    /// Момент времени: секунды Unix.
    ///
    /// # Ошибки
    ///
    /// [`MqHeaderError`] — заголовок есть, но его тип не метка времени.
    pub fn get_timestamp(&self, name: &str) -> Result<Option<u64>, MqHeaderError> {
        let Some(value) = self.raw(name) else {
            return Ok(None);
        };
        match value {
            AMQPValue::Timestamp(seconds) => Ok(Some(*seconds)),
            other => Err(MqHeaderError::new(name, "timestamp", other)),
        }
    }

    /// Заголовок есть.
    pub fn contains(&self, name: &str) -> bool {
        self.table.contains_key(name)
    }

    /// Число заголовков.
    pub fn len(&self) -> usize {
        self.table.inner().len()
    }

    /// Заголовков нет.
    pub fn is_empty(&self) -> bool {
        self.table.inner().is_empty()
    }

    /// Заголовки в виде таблицы значений.
    pub fn to_arguments(&self) -> MqArguments {
        MqArguments::from_field_table(self.table.as_ref())
    }

    /// Строковое значение без проверки типа: служебные заголовки пакета читаются толерантно.
    pub(crate) fn string_lossy(&self, name: &str) -> Option<String> {
        match self.raw(name)? {
            AMQPValue::LongString(value) => {
                Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
            }
            AMQPValue::ShortString(value) => Some(value.as_str().to_owned()),
            AMQPValue::ByteArray(value) => {
                Some(String::from_utf8_lossy(value.as_slice()).into_owned())
            }
            _ => None,
        }
    }

    /// Целое без проверки типа для служебных заголовков пакета.
    pub(crate) fn integer_lossy(&self, name: &str) -> Option<i64> {
        MqValue::from_amqp(self.raw(name)?).as_i64()
    }

    fn raw(&self, name: &str) -> Option<&AMQPValue> {
        self.table.inner().iter().find_map(|(key, value)| {
            if key.as_str() == name {
                Some(value)
            } else {
                None
            }
        })
    }
}

/// Ошибка типа заголовка сообщения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqHeaderError {
    header: String,
    expected: &'static str,
    actual: &'static str,
}

impl MqHeaderError {
    fn new(header: &str, expected: &'static str, value: &AMQPValue) -> Self {
        Self {
            header: header.to_owned(),
            expected,
            actual: type_name(value),
        }
    }

    /// Имя заголовка.
    pub fn header(&self) -> &str {
        &self.header
    }
}

impl fmt::Display for MqHeaderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "header '{}' is not of type {}: actual type is {}",
            self.header, self.expected, self.actual
        )
    }
}

impl std::error::Error for MqHeaderError {}

fn type_name(value: &AMQPValue) -> &'static str {
    match value {
        AMQPValue::Boolean(_) => "bool",
        AMQPValue::ShortShortInt(_)
        | AMQPValue::ShortShortUInt(_)
        | AMQPValue::ShortInt(_)
        | AMQPValue::ShortUInt(_)
        | AMQPValue::LongInt(_)
        | AMQPValue::LongUInt(_)
        | AMQPValue::LongLongInt(_) => "integer",
        AMQPValue::Float(_) | AMQPValue::Double(_) | AMQPValue::DecimalValue(_) => "double",
        AMQPValue::ShortString(_) | AMQPValue::LongString(_) => "string",
        AMQPValue::ByteArray(_) => "bytes",
        AMQPValue::Timestamp(_) => "timestamp",
        AMQPValue::FieldArray(_) => "array",
        AMQPValue::FieldTable(_) => "table",
        AMQPValue::Void => "null",
    }
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

#[cfg(test)]
mod tests {
    use lapin::types::{AMQPValue, FieldTable, LongString, ShortString};

    use super::{MqHeaderNames, MqHeaders};

    fn table() -> FieldTable {
        let mut table = FieldTable::default();
        table.insert(
            ShortString::try_new("text").expect("a short name"),
            AMQPValue::LongString(LongString::from(b"value".to_vec())),
        );
        table.insert(
            ShortString::try_new("number").expect("a short name"),
            AMQPValue::LongInt(7),
        );
        table.insert(
            ShortString::try_new("flag").expect("a short name"),
            AMQPValue::Boolean(true),
        );
        table.insert(
            ShortString::try_new("ratio").expect("a short name"),
            AMQPValue::Double(0.5),
        );
        table.insert(
            ShortString::try_new("moment").expect("a short name"),
            AMQPValue::Timestamp(42),
        );
        table
    }

    #[test]
    fn values_are_read_with_their_types() {
        let headers = MqHeaders::from_field_table(Some(&table()));
        assert_eq!(
            headers.get_string("text").expect("a string"),
            Some("value".to_owned())
        );
        assert_eq!(headers.get_i64("number").expect("an integer"), Some(7));
        assert_eq!(headers.get_i32("number").expect("an int"), Some(7));
        assert_eq!(headers.get_bool("flag").expect("a bool"), Some(true));
        assert_eq!(headers.get_f64("ratio").expect("a double"), Some(0.5));
        assert_eq!(headers.get_timestamp("moment").expect("a time"), Some(42));
        assert_eq!(headers.get_string("missing").expect("absent"), None);
        assert!(headers.contains("text"));
        assert_eq!(headers.len(), 5);
    }

    #[test]
    fn a_type_mismatch_is_an_error() {
        let headers = MqHeaders::from_field_table(Some(&table()));
        let error = headers.get_i64("text").expect_err("a mismatch");
        assert_eq!(error.header(), "text");
        assert!(error.to_string().contains("not of type integer"));
    }

    #[test]
    fn service_headers_do_not_transit() {
        for name in [
            "x-attempt",
            "X-Attempt",
            "x-origin-exchange",
            "x-origin-routing-key",
            "x-origin-anything",
            "x-death",
            "x-first-death-reason",
            "x-last-death-queue",
        ] {
            assert!(!MqHeaderNames::is_transit(name), "{name}");
        }
        for name in ["x-request-id", "trace-id", "authorization"] {
            assert!(MqHeaderNames::is_transit(name), "{name}");
        }
    }

    #[test]
    fn empty_headers_are_absent() {
        let headers = MqHeaders::from_field_table(None);
        assert!(headers.is_empty());
        assert_eq!(headers.len(), 0);
        assert!(!headers.contains("x-attempt"));
    }
}
