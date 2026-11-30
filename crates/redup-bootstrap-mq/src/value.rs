//! Значения AMQP-таблиц: аргументы объявления и заголовки сообщений.

use std::collections::BTreeMap;
use std::fmt;

use lapin::types::{AMQPValue, FieldArray, FieldTable, LongString, ShortString};

/// Значение AMQP-таблицы.
///
/// Повторяет типы, которые принимает RabbitMQ в аргументах объявления и заголовках сообщения.
/// Строки передаются как длинные строки AMQP, байты — как массив байтов.
#[derive(Clone, Debug, PartialEq)]
pub enum MqValue {
    /// Логическое значение.
    Bool(bool),
    /// Знаковое 8-битное целое.
    I8(i8),
    /// Беззнаковое 8-битное целое.
    U8(u8),
    /// Знаковое 16-битное целое.
    I16(i16),
    /// Беззнаковое 16-битное целое.
    U16(u16),
    /// Знаковое 32-битное целое.
    I32(i32),
    /// Беззнаковое 32-битное целое.
    U32(u32),
    /// Знаковое 64-битное целое.
    I64(i64),
    /// Число с плавающей точкой одинарной точности.
    F32(f32),
    /// Число с плавающей точкой двойной точности.
    F64(f64),
    /// Строка.
    String(String),
    /// Массив байтов.
    Bytes(Vec<u8>),
    /// Момент времени: секунды Unix.
    Timestamp(u64),
    /// Массив значений.
    Array(Vec<MqValue>),
    /// Вложенная таблица.
    Table(MqArguments),
    /// Отсутствие значения.
    Null,
}

impl MqValue {
    /// Строка, если значение строковое.
    pub fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// Целое, если значение целочисленное или метка времени.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I8(value) => Some(i64::from(*value)),
            Self::U8(value) => Some(i64::from(*value)),
            Self::I16(value) => Some(i64::from(*value)),
            Self::U16(value) => Some(i64::from(*value)),
            Self::I32(value) => Some(i64::from(*value)),
            Self::U32(value) => Some(i64::from(*value)),
            Self::I64(value) => Some(*value),
            Self::Timestamp(value) => i64::try_from(*value).ok(),
            _ => None,
        }
    }

    /// Логическое значение, если оно логическое.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Число с плавающей точкой, если значение числовое.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::F32(value) => Some(f64::from(*value)),
            Self::F64(value) => Some(*value),
            _ => None,
        }
    }

    /// Значение как таблица.
    pub fn as_table(&self) -> Option<&MqArguments> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }

    /// Значение как массив.
    pub fn as_array(&self) -> Option<&[MqValue]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    /// Значение AMQP.
    pub(crate) fn to_amqp(&self) -> AMQPValue {
        match self {
            Self::Bool(value) => AMQPValue::Boolean(*value),
            Self::I8(value) => AMQPValue::ShortShortInt(*value),
            Self::U8(value) => AMQPValue::ShortShortUInt(*value),
            Self::I16(value) => AMQPValue::ShortInt(*value),
            Self::U16(value) => AMQPValue::ShortUInt(*value),
            Self::I32(value) => AMQPValue::LongInt(*value),
            Self::U32(value) => AMQPValue::LongUInt(*value),
            Self::I64(value) => AMQPValue::LongLongInt(*value),
            Self::F32(value) => AMQPValue::Float(*value),
            Self::F64(value) => AMQPValue::Double(*value),
            Self::String(text) => AMQPValue::LongString(LongString::from(text.as_bytes().to_vec())),
            Self::Bytes(bytes) => AMQPValue::ByteArray(bytes.as_slice().into()),
            Self::Timestamp(seconds) => AMQPValue::Timestamp(*seconds),
            Self::Array(values) => {
                let values: Vec<AMQPValue> = values.iter().map(Self::to_amqp).collect();
                AMQPValue::FieldArray(FieldArray::from(values))
            }
            Self::Table(table) => AMQPValue::FieldTable(table.to_field_table()),
            Self::Null => AMQPValue::Void,
        }
    }

    /// Значение из AMQP.
    pub(crate) fn from_amqp(value: &AMQPValue) -> Self {
        match value {
            AMQPValue::Boolean(value) => Self::Bool(*value),
            AMQPValue::ShortShortInt(value) => Self::I8(*value),
            AMQPValue::ShortShortUInt(value) => Self::U8(*value),
            AMQPValue::ShortInt(value) => Self::I16(*value),
            AMQPValue::ShortUInt(value) => Self::U16(*value),
            AMQPValue::LongInt(value) => Self::I32(*value),
            AMQPValue::LongUInt(value) => Self::U32(*value),
            AMQPValue::LongLongInt(value) => Self::I64(*value),
            AMQPValue::Float(value) => Self::F32(*value),
            AMQPValue::Double(value) => Self::F64(*value),
            AMQPValue::DecimalValue(_) => Self::Null,
            AMQPValue::ShortString(value) => Self::String(value.as_str().to_owned()),
            AMQPValue::LongString(value) => match std::str::from_utf8(value.as_bytes()) {
                Ok(text) => Self::String(text.to_owned()),
                Err(_) => Self::Bytes(value.as_bytes().to_vec()),
            },
            AMQPValue::FieldArray(values) => {
                Self::Array(values.as_slice().iter().map(Self::from_amqp).collect())
            }
            AMQPValue::Timestamp(seconds) => Self::Timestamp(*seconds),
            AMQPValue::FieldTable(table) => Self::Table(MqArguments::from_field_table(table)),
            AMQPValue::ByteArray(bytes) => Self::Bytes(bytes.as_slice().to_vec()),
            AMQPValue::Void => Self::Null,
        }
    }
}

impl From<bool> for MqValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i8> for MqValue {
    fn from(value: i8) -> Self {
        Self::I8(value)
    }
}

impl From<u8> for MqValue {
    fn from(value: u8) -> Self {
        Self::U8(value)
    }
}

impl From<i16> for MqValue {
    fn from(value: i16) -> Self {
        Self::I16(value)
    }
}

impl From<u16> for MqValue {
    fn from(value: u16) -> Self {
        Self::U16(value)
    }
}

impl From<i32> for MqValue {
    fn from(value: i32) -> Self {
        Self::I32(value)
    }
}

impl From<u32> for MqValue {
    fn from(value: u32) -> Self {
        Self::U32(value)
    }
}

impl From<i64> for MqValue {
    fn from(value: i64) -> Self {
        Self::I64(value)
    }
}

impl From<f32> for MqValue {
    fn from(value: f32) -> Self {
        Self::F32(value)
    }
}

impl From<f64> for MqValue {
    fn from(value: f64) -> Self {
        Self::F64(value)
    }
}

impl From<&str> for MqValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<String> for MqValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<Vec<u8>> for MqValue {
    fn from(value: Vec<u8>) -> Self {
        Self::Bytes(value)
    }
}

impl From<&[u8]> for MqValue {
    fn from(value: &[u8]) -> Self {
        Self::Bytes(value.to_vec())
    }
}

impl From<MqArguments> for MqValue {
    fn from(value: MqArguments) -> Self {
        Self::Table(value)
    }
}

/// Таблица AMQP: аргументы объявления или заголовки сообщения.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MqArguments {
    entries: BTreeMap<String, MqValue>,
}

impl MqArguments {
    /// Пустая таблица.
    pub fn new() -> Self {
        Self::default()
    }

    /// Таблица с одной записью.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<MqValue>) -> Self {
        self.entries.insert(name.into(), value.into());
        self
    }

    /// Добавить запись; значение с тем же именем заменяется.
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        value: impl Into<MqValue>,
    ) -> Option<MqValue> {
        self.entries.insert(name.into(), value.into())
    }

    /// Значение по имени.
    pub fn get(&self, name: &str) -> Option<&MqValue> {
        self.entries.get(name)
    }

    /// Число записей.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Пуста ли таблица.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Записи в порядке имён.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &MqValue)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value))
    }

    /// Таблица AMQP.
    pub(crate) fn to_field_table(&self) -> FieldTable {
        let entries: BTreeMap<ShortString, AMQPValue> = self
            .entries
            .iter()
            .filter_map(|(name, value)| {
                ShortString::try_new(name.clone())
                    .ok()
                    .map(|name| (name, value.to_amqp()))
            })
            .collect();
        FieldTable::from(entries)
    }

    /// Таблица из AMQP.
    pub(crate) fn from_field_table(table: &FieldTable) -> Self {
        let entries = table
            .inner()
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), MqValue::from_amqp(value)))
            .collect();
        Self { entries }
    }
}

impl fmt::Display for MqArguments {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("{")?;
        for (index, (name, value)) in self.entries.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            write!(formatter, "{name}={value:?}")?;
        }
        formatter.write_str("}")
    }
}

#[cfg(test)]
mod tests {
    use super::{MqArguments, MqValue};

    #[test]
    fn values_survive_the_amqp_round_trip() {
        for value in [
            MqValue::Bool(true),
            MqValue::I8(-1),
            MqValue::U8(2),
            MqValue::I16(-3),
            MqValue::U16(4),
            MqValue::I32(-5),
            MqValue::U32(6),
            MqValue::I64(-7),
            MqValue::F32(1.5),
            MqValue::F64(2.5),
            MqValue::String("text".to_owned()),
            MqValue::Bytes(vec![1, 2, 3]),
            MqValue::Timestamp(42),
            MqValue::Array(vec![MqValue::I32(1), MqValue::String("two".to_owned())]),
            MqValue::Null,
        ] {
            let amqp = value.to_amqp();
            assert_eq!(MqValue::from_amqp(&amqp), value);
        }
    }

    #[test]
    fn tables_survive_the_amqp_round_trip() {
        let table = MqArguments::new()
            .with("x-max-priority", 10i64)
            .with("x-queue-type", "quorum")
            .with("nested", MqArguments::new().with("flag", true));
        let restored = MqArguments::from_field_table(&table.to_field_table());
        assert_eq!(restored, table);
    }

    #[test]
    fn accessors_are_typed() {
        let table = MqArguments::new()
            .with("text", "value")
            .with("number", 7i32)
            .with("flag", true);
        assert_eq!(
            table.get("text").and_then(MqValue::as_string),
            Some("value")
        );
        assert_eq!(table.get("number").and_then(MqValue::as_i64), Some(7));
        assert_eq!(table.get("flag").and_then(MqValue::as_bool), Some(true));
        assert_eq!(table.get("missing"), None);
        assert_eq!(table.len(), 3);
        assert!(!table.is_empty());
    }
}
