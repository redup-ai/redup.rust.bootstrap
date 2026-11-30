//! Запись JSON полей `[guid]` и `[hash128]`.
//!
//! Агенту идентификатор показывается строкой UUID, отпечаток — шестнадцатеричной строкой.
//! В контракте отпечаток может храниться строкой или 16 байтами: байты на проводе JSON
//! записываются base64, поэтому их приходится переводить в обе стороны.

use prost_reflect::{FieldDescriptor, Kind, MessageDescriptor};
use redup_stubgen_runtime::FieldFormatKind;
use serde_json::{Map, Value};

use crate::formats::Formats;

/// Переводит аргументы инструмента в запись proto JSON: отпечатки-байты становятся base64.
///
/// # Ошибки
///
/// Значение `[hash128]` или `[guid]` не разбирается.
pub(crate) fn to_wire(
    descriptor: &MessageDescriptor,
    value: &mut Value,
    formats: &Formats,
) -> Result<(), String> {
    let Some(object) = value.as_object_mut() else {
        return Ok(());
    };
    for field in descriptor.fields() {
        let Some(field_value) = field_value_mut(object, &field) else {
            continue;
        };
        if field_value.is_null() {
            continue;
        }
        transform_field(descriptor, &field, field_value, formats, Direction::ToWire)?;
    }
    Ok(())
}

/// Переводит ответ proto JSON в запись для агента: отпечатки-байты становятся hex-строкой.
///
/// # Ошибки
///
/// Значение `[hash128]` или `[guid]` не разбирается.
pub(crate) fn from_wire(
    descriptor: &MessageDescriptor,
    value: &mut Value,
    formats: &Formats,
) -> Result<(), String> {
    let Some(object) = value.as_object_mut() else {
        return Ok(());
    };
    for field in descriptor.fields() {
        let Some(field_value) = field_value_mut(object, &field) else {
            continue;
        };
        if field_value.is_null() {
            continue;
        }
        transform_field(
            descriptor,
            &field,
            field_value,
            formats,
            Direction::FromWire,
        )?;
    }
    Ok(())
}

/// Направление перевода.
#[derive(Clone, Copy)]
enum Direction {
    ToWire,
    FromWire,
}

/// Переводит поле с учётом повторения, словаря и вложенной модели.
fn transform_field(
    message: &MessageDescriptor,
    field: &FieldDescriptor,
    value: &mut Value,
    formats: &Formats,
    direction: Direction,
) -> Result<(), String> {
    let format = formats.kind(message.full_name(), field.name());
    if let Some(format) = format {
        if field.is_list() && !field.is_map() {
            let Some(items) = value.as_array_mut() else {
                return Err(format!("the field '{}' must be an array", field.name()));
            };
            for item in items {
                transform_value(&field.kind(), item, format, direction, field.name())?;
            }
            return Ok(());
        }
        transform_value(&field.kind(), value, format, direction, field.name())?;
        return Ok(());
    }
    match field.kind() {
        Kind::Message(nested) if field.is_map() => {
            let Some(map) = value.as_object_mut() else {
                return Err(format!("the field '{}' must be an object", field.name()));
            };
            let value_field = nested
                .fields()
                .find(|entry| entry.name() == "value")
                .ok_or_else(|| format!("the map field '{}' has no value", field.name()))?;
            for item in map.values_mut() {
                transform_field(&nested, &value_field, item, formats, direction)?;
            }
        }
        Kind::Message(nested) if field.is_list() => {
            let Some(items) = value.as_array_mut() else {
                return Err(format!("the field '{}' must be an array", field.name()));
            };
            for item in items {
                transform_message(&nested, item, formats, direction)?;
            }
        }
        Kind::Message(nested) if !is_well_known(nested.full_name()) => {
            transform_message(&nested, value, formats, direction)?;
        }
        _ => {}
    }
    Ok(())
}

/// Переводит вложенную модель.
fn transform_message(
    descriptor: &MessageDescriptor,
    value: &mut Value,
    formats: &Formats,
    direction: Direction,
) -> Result<(), String> {
    match direction {
        Direction::ToWire => to_wire(descriptor, value, formats),
        Direction::FromWire => from_wire(descriptor, value, formats),
    }
}

/// Переводит значение поля с разметкой.
fn transform_value(
    kind: &Kind,
    value: &mut Value,
    format: FieldFormatKind,
    direction: Direction,
    field: &str,
) -> Result<(), String> {
    if value.is_null() {
        return Ok(());
    }
    if !matches!(kind, Kind::String | Kind::Bytes) {
        return Ok(());
    }
    let Some(text) = value.as_str() else {
        return Err(format!("the field '{field}' must be a string"));
    };
    let text = match (format, direction) {
        (FieldFormatKind::Hash128, Direction::ToWire) => {
            let bytes = parse_hash(text)
                .ok_or_else(|| format!("the field '{field}' is not a 128-bit hash"))?;
            if matches!(kind, Kind::Bytes) {
                Value::String(base64_encode(&bytes))
            } else {
                // Строковое поле контракта принимает только полную запись: короткую дополняем.
                Value::String(hash_hex(&bytes))
            }
        }
        (FieldFormatKind::Hash128, Direction::FromWire) => {
            let bytes = if matches!(kind, Kind::Bytes) {
                base64_decode(text).ok_or_else(|| format!("the field '{field}' is not base64"))?
            } else {
                parse_hash(text)
                    .ok_or_else(|| format!("the field '{field}' is not a 128-bit hash"))?
                    .to_vec()
            };
            Value::String(hash_hex(&bytes))
        }
        (FieldFormatKind::Guid, Direction::ToWire) => {
            let uuid = uuid::Uuid::parse_str(text)
                .map_err(|_| format!("the field '{field}' is not a UUID"))?;
            if matches!(kind, Kind::Bytes) {
                Value::String(base64_encode(uuid.as_bytes()))
            } else {
                Value::String(uuid.to_string())
            }
        }
        (FieldFormatKind::Guid, Direction::FromWire) => {
            let bytes = if matches!(kind, Kind::Bytes) {
                base64_decode(text).ok_or_else(|| format!("the field '{field}' is not base64"))?
            } else {
                uuid::Uuid::parse_str(text)
                    .map_err(|_| format!("the field '{field}' is not a UUID"))?
                    .as_bytes()
                    .to_vec()
            };
            let uuid = uuid::Uuid::from_slice(&bytes)
                .map_err(|_| format!("the field '{field}' is not a UUID"))?;
            Value::String(uuid.to_string())
        }
    };
    *value = text;
    Ok(())
}

/// Поле объекта по имени proto или имени в JSON.
fn field_value_mut<'a>(
    object: &'a mut Map<String, Value>,
    field: &FieldDescriptor,
) -> Option<&'a mut Value> {
    if object.contains_key(field.name()) {
        object.get_mut(field.name())
    } else {
        object.get_mut(field.json_name())
    }
}

/// Разбирает отпечаток: необязательный `0x`, до 32 шестнадцатеричных цифр.
pub(crate) fn parse_hash(text: &str) -> Option<[u8; 16]> {
    let text = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if text.is_empty() || text.len() > 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let padded = format!("{text:0>32}");
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&padded[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Запись отпечатка: 32 шестнадцатеричные цифры в нижнем регистре.
pub(crate) fn hash_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    format!("{text:0>32}")
}

/// Base64 по стандартному алфавиту с выравниванием.
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        text.push(ALPHABET[(first >> 2) as usize] as char);
        text.push(ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            text.push(ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        } else {
            text.push('=');
        }
        if chunk.len() > 2 {
            text.push(ALPHABET[(third & 0b11_1111) as usize] as char);
        } else {
            text.push('=');
        }
    }
    text
}

/// Разбор base64 с выравниванием.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut result = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let mut values = [0u8; 4];
        let mut padding = 0;
        for (index, byte) in chunk.iter().enumerate() {
            if *byte == b'=' {
                padding += 1;
                values[index] = 0;
            } else {
                values[index] = base64_value(*byte)?;
            }
        }
        if padding > 2 || (padding > 0 && chunk.len() != 4) {
            return None;
        }
        result.push((values[0] << 2) | (values[1] >> 4));
        if padding < 2 {
            result.push((values[1] << 4) | (values[2] >> 2));
        }
        if padding < 1 {
            result.push((values[2] << 6) | values[3]);
        }
    }
    Some(result)
}

/// Значение символа base64.
fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Известный тип `google.protobuf`: его JSON не является записью полей.
fn is_well_known(name: &str) -> bool {
    name.starts_with("google.protobuf.")
}

#[cfg(test)]
mod tests {
    use super::{base64_decode, base64_encode, hash_hex, parse_hash};

    #[test]
    fn hash_accepts_short_and_prefixed_forms() {
        assert_eq!(
            parse_hash("0x2").map(|bytes| hash_hex(&bytes)),
            Some("00000000000000000000000000000002".to_owned())
        );
        assert_eq!(
            parse_hash("ff").map(|bytes| hash_hex(&bytes)),
            Some("000000000000000000000000000000ff".to_owned())
        );
        assert!(parse_hash("not-a-hash").is_none());
        assert!(parse_hash("").is_none());
    }

    #[test]
    fn base64_round_trips() {
        for bytes in [b"".as_slice(), b"f", b"fo", b"foo", b"foob", b"fooba"] {
            let text = base64_encode(bytes);
            assert_eq!(base64_decode(&text).as_deref(), Some(bytes));
        }
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_decode("Zm9v").as_deref(), Some(b"foo".as_slice()));
    }

    #[test]
    fn invalid_base64_is_rejected() {
        assert!(base64_decode("!!!!").is_none());
        assert!(base64_decode("abc").is_none());
    }
}
