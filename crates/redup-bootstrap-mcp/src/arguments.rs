//! Аргументы инструмента: проверка, запись proto JSON и кодирование запроса.

use std::fmt;

use prost::Message as _;
use prost_reflect::{DeserializeOptions, DynamicMessage, MessageDescriptor};
use redup_stubgen_runtime::{ParamKind, ToolParam};
use serde::de::IntoDeserializer as _;
use serde_json::{Map, Value};

use crate::conversion;
use crate::formats::Formats;

/// Ошибка аргументов: показывается агенту как прикладная ошибка инструмента.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArgumentError {
    message: String,
}

impl ArgumentError {
    /// Ошибка с текстом `message`.
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Текст ошибки.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ArgumentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ArgumentError {}

/// Собирает закодированное сообщение запроса.
///
/// # Ошибки
///
/// Аргумент отсутствует или лишний, значение не разбирается, запись JSON не принимается типом.
pub(crate) fn build(
    name: &str,
    flattened: bool,
    request_type: &str,
    params: &[ToolParam],
    request: &MessageDescriptor,
    arguments: &Map<String, Value>,
    formats: &Formats,
) -> Result<Vec<u8>, ArgumentError> {
    let mut value = match (flattened, is_wkt(request_type)) {
        (true, true) if params.is_empty() => {
            if let Some(key) = arguments.keys().next() {
                return Err(ArgumentError::new(format!(
                    "Unknown argument '{key}' for the tool '{name}'."
                )));
            }
            Value::Object(Map::new())
        }
        (true, true) => single(arguments, "value", params.first())?,
        (true, false) => flat_arguments(name, params, arguments)?,
        (false, _) => single(arguments, "request", params.first())?,
    };
    if let Some(object) = value.as_object()
        && let Some(key) = object
            .keys()
            .find(|key| request.fields().all(|field| field.name() != key.as_str()))
    {
        return Err(ArgumentError::new(format!(
            "Unknown argument '{key}' for the tool '{name}'."
        )));
    }
    conversion::to_wire(request, &mut value, formats).map_err(ArgumentError::new)?;
    let deserializer = value.into_deserializer();
    let message: Result<DynamicMessage, serde_json::Error> =
        DynamicMessage::deserialize_with_options(
            request.clone(),
            deserializer,
            &DeserializeOptions::new().deny_unknown_fields(true),
        );
    let message = message
        .map_err(|error| ArgumentError::new(format!("The arguments are not valid: {error}")))?;
    Ok(message.encode_to_vec())
}

/// Аргументы одного параметра-сообщения или значения.
fn single(
    arguments: &Map<String, Value>,
    name: &str,
    param: Option<&ToolParam>,
) -> Result<Value, ArgumentError> {
    for key in arguments.keys() {
        if key != name {
            return Err(ArgumentError::new(format!(
                "Unknown argument '{key}': the tool takes '{name}'."
            )));
        }
    }
    let value = arguments
        .get(name)
        .cloned()
        .ok_or_else(|| ArgumentError::new(format!("The required argument '{name}' is missing.")))?;
    if let Some(param) = param {
        check(param, &value)?;
    }
    if value.is_null() {
        return Err(ArgumentError::new(format!(
            "The argument '{name}' must not be null."
        )));
    }
    Ok(value)
}

/// Аргументы, разложенные на поля запроса.
fn flat_arguments(
    name: &str,
    params: &[ToolParam],
    arguments: &Map<String, Value>,
) -> Result<Value, ArgumentError> {
    for key in arguments.keys() {
        if !params.iter().any(|param| param.name == key) {
            return Err(ArgumentError::new(format!(
                "Unknown argument '{key}' for the tool '{name}'."
            )));
        }
    }
    for param in params {
        let value = arguments.get(param.name).ok_or_else(|| {
            ArgumentError::new(format!(
                "The required argument '{}' is missing.",
                param.name
            ))
        })?;
        if value.is_null() {
            return Err(ArgumentError::new(format!(
                "The argument '{}' must not be null.",
                param.name
            )));
        }
        check(param, value)?;
    }
    Ok(Value::Object(arguments.clone()))
}

/// Проверяет значения параметра с разметкой.
fn check(param: &ToolParam, value: &Value) -> Result<(), ArgumentError> {
    if param.repeated {
        let Some(items) = value.as_array() else {
            return Err(ArgumentError::new(format!(
                "The argument '{}' must be an array.",
                param.name
            )));
        };
        for item in items {
            check_single(param, item)?;
        }
        return Ok(());
    }
    check_single(param, value)
}

/// Проверяет одно значение параметра.
fn check_single(param: &ToolParam, value: &Value) -> Result<(), ArgumentError> {
    match param.kind {
        ParamKind::Hash128 => {
            let Some(text) = value.as_str() else {
                return Err(ArgumentError::new(format!(
                    "The argument '{}' must be a 128-bit hexadecimal string.",
                    param.name
                )));
            };
            if conversion::parse_hash(text).is_none() {
                return Err(ArgumentError::new(format!(
                    "The argument '{}' is not a 128-bit hexadecimal string.",
                    param.name
                )));
            }
        }
        ParamKind::Guid => {
            let Some(text) = value.as_str() else {
                return Err(ArgumentError::new(format!(
                    "The argument '{}' must be a UUID string.",
                    param.name
                )));
            };
            if uuid::Uuid::parse_str(text).is_err() {
                return Err(ArgumentError::new(format!(
                    "The argument '{}' is not a UUID.",
                    param.name
                )));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Тип из `google.protobuf`: значение инструмента — сам тип, а не объект с полем `value`.
fn is_wkt(name: &str) -> bool {
    name.starts_with("google.protobuf.")
}

#[cfg(test)]
mod tests {
    use redup_stubgen_runtime::{ParamKind, ToolParam};
    use serde_json::Map;

    use super::{ArgumentError, build};
    use crate::formats::Formats;

    static PARAMS: &[ToolParam] = &[ToolParam {
        name: "hash",
        description: "A hash.",
        kind: ParamKind::Hash128,
        repeated: false,
    }];

    fn arguments(value: serde_json::Value) -> Map<String, serde_json::Value> {
        value.as_object().expect("an object").clone()
    }

    #[test]
    fn a_bad_hash_is_a_user_error_with_the_argument_name() {
        let pool = crate::test_contract::pool();
        let request = pool
            .get_message_by_name("test.Flat")
            .expect("the request type");
        let error = build(
            "probe",
            true,
            ".test.Flat",
            PARAMS,
            &request,
            &arguments(serde_json::json!({"hash": "not-a-hash"})),
            &Formats::default(),
        )
        .expect_err("a bad hash");
        assert!(matches!(error, ArgumentError { .. }));
        assert!(error.message().contains("hash"));
        assert!(!error.message().contains("Correlation"));
    }

    #[test]
    fn unknown_and_missing_arguments_are_rejected() {
        let pool = crate::test_contract::pool();
        let request = pool
            .get_message_by_name("test.Flat")
            .expect("the request type");
        let unknown = build(
            "probe",
            true,
            ".test.Flat",
            PARAMS,
            &request,
            &arguments(serde_json::json!({"hash": "ff", "extra": 1})),
            &Formats::default(),
        )
        .expect_err("an unknown argument");
        assert!(unknown.message().contains("extra"));
        let missing = build(
            "probe",
            true,
            ".test.Flat",
            PARAMS,
            &request,
            &arguments(serde_json::json!({})),
            &Formats::default(),
        )
        .expect_err("a missing argument");
        assert!(missing.message().contains("hash"));
    }
}
