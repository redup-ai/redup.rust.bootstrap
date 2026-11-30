//! JSON-проекция сообщений: правила платформы и срезание префикса enum.

use std::fmt;

use prost_reflect::{
    DescriptorPool, DeserializeOptions, DynamicMessage, FieldDescriptor, Kind, MessageDescriptor,
    ReflectMessage as _, SerializeOptions,
};

/// Ошибка JSON-проекции.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JsonError {
    message: String,
}

impl JsonError {
    /// Ошибка с текстом `message`.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// Правила сериализации платформы: значения по умолчанию, int64 строкой, camelCase, enum строкой.
fn serialize_options() -> SerializeOptions {
    SerializeOptions::new()
        .skip_default_fields(false)
        .stringify_64_bit_integers(true)
        .use_proto_field_name(false)
        .use_enum_numbers(false)
}

/// Сериализует сообщение в JSON; `strip_prefix` срезает префикс имени типа у enum.
pub(crate) fn serialize(
    message: &DynamicMessage,
    strip_prefix: bool,
) -> Result<serde_json::Value, JsonError> {
    let mut value = message
        .serialize_with_options(serde_json::value::Serializer, &serialize_options())
        .map_err(|error| JsonError::new(format!("the message is not serialized: {error}")))?;
    if strip_prefix {
        strip_enum_prefix(&mut value, &message.descriptor());
    }
    Ok(value)
}

/// Разбирает JSON в сообщение типа `type_name`; enum принимает полное и срезанное имя.
pub(crate) fn deserialize(
    pool: &DescriptorPool,
    type_name: &str,
    mut value: serde_json::Value,
) -> Result<DynamicMessage, JsonError> {
    let descriptor = pool.get_message_by_name(type_name).ok_or_else(|| {
        JsonError::new(format!(
            "the message type '{type_name}' is not found in the descriptor set"
        ))
    })?;
    normalize_enum_prefix(&mut value, &descriptor);
    use serde::de::IntoDeserializer as _;
    let deserializer = value.into_deserializer();
    let result: Result<DynamicMessage, serde_json::Error> =
        DynamicMessage::deserialize_with_options(
            descriptor,
            deserializer,
            &DeserializeOptions::new().deny_unknown_fields(false),
        );
    result.map_err(|error| JsonError::new(format!("the request is not valid JSON: {error}")))
}

/// Срезает префикс имени типа у значений enum.
fn strip_enum_prefix(value: &mut serde_json::Value, descriptor: &MessageDescriptor) {
    if is_well_known(descriptor) || value.is_null() {
        return;
    }
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for field in descriptor.fields() {
        let Some(value) = object.get_mut(field.json_name()) else {
            continue;
        };
        transform_field(value, &field, &mut strip_single);
    }
}

/// Восстанавливает полное имя enum-значения, если пришло срезанное.
fn normalize_enum_prefix(value: &mut serde_json::Value, descriptor: &MessageDescriptor) {
    if is_well_known(descriptor) || value.is_null() {
        return;
    }
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for field in descriptor.fields() {
        let Some(value) = object.get_mut(field.json_name()) else {
            continue;
        };
        transform_field(value, &field, &mut normalize_single);
    }
}

/// Применяет преобразование к значению поля с учётом repeated и map.
fn transform_field(
    value: &mut serde_json::Value,
    field: &FieldDescriptor,
    transform: &mut dyn FnMut(&mut serde_json::Value, Kind),
) {
    if field.is_map() {
        let kind = map_value_kind(field);
        if let Some(map) = value.as_object_mut() {
            for value in map.values_mut() {
                if let Some(kind) = kind.clone() {
                    transform(value, kind);
                }
            }
        }
    } else if field.is_list() {
        if let Some(list) = value.as_array_mut() {
            for value in list {
                transform(value, field.kind());
            }
        }
    } else {
        transform(value, field.kind());
    }
}

/// Вид значения map-поля: поле `value` во внутреннем сообщении записи.
fn map_value_kind(field: &FieldDescriptor) -> Option<Kind> {
    let Kind::Message(entry) = field.kind() else {
        return None;
    };
    entry.get_field_by_name("value").map(|field| field.kind())
}

fn strip_single(value: &mut serde_json::Value, kind: Kind) {
    match kind {
        Kind::Enum(descriptor) => {
            if let Some(text) = value.as_str() {
                let prefix = enum_prefix(descriptor.name());
                if let Some(rest) = text.strip_prefix(&prefix) {
                    *value = rest.to_owned().into();
                }
            }
        }
        Kind::Message(descriptor) => strip_enum_prefix(value, &descriptor),
        _ => {}
    }
}

fn normalize_single(value: &mut serde_json::Value, kind: Kind) {
    match kind {
        Kind::Enum(descriptor) => {
            if let Some(text) = value.as_str()
                && descriptor.get_value_by_name(text).is_none()
            {
                let candidate = format!("{}{text}", enum_prefix(descriptor.name()));
                if descriptor.get_value_by_name(&candidate).is_some() {
                    *value = candidate.into();
                }
            }
        }
        Kind::Message(descriptor) => normalize_enum_prefix(value, &descriptor),
        _ => {}
    }
}

/// Известные типы имеют собственное представление JSON — внутрь не заходим.
fn is_well_known(descriptor: &MessageDescriptor) -> bool {
    descriptor.full_name().starts_with("google.protobuf.")
}

/// Префикс enum-значений: имя типа в UPPER_SNAKE и `_`.
fn enum_prefix(name: &str) -> String {
    let mut out = String::new();
    let mut previous_lower = false;
    for character in name.chars() {
        if character.is_ascii_uppercase() && previous_lower {
            out.push('_');
        }
        if character == '_' {
            out.push('_');
            previous_lower = false;
            continue;
        }
        out.push(character.to_ascii_uppercase());
        previous_lower = character.is_ascii_lowercase() || character.is_ascii_digit();
    }
    out.push('_');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_are_built_from_type_names() {
        assert_eq!(enum_prefix("Color"), "COLOR_");
        assert_eq!(enum_prefix("HttpStatus"), "HTTP_STATUS_");
        assert_eq!(enum_prefix("ContentType"), "CONTENT_TYPE_");
    }
}
