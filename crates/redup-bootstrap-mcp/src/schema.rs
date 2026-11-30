//! Схема аргументов инструмента: поля манифеста и модели proto.

use prost_reflect::{DescriptorPool, EnumDescriptor, FieldDescriptor, Kind, MessageDescriptor};
use redup_stubgen_runtime::{ParamKind, Tool, ToolParam};
use serde_json::{Map, Value, json};

use crate::formats::Formats;

/// Предел вложенности встроенных моделей: защита от рекурсивных типов.
const MAX_DEPTH: usize = 12;

/// Шаблон отпечатка: необязательный `0x` и до 32 шестнадцатеричных цифр.
pub(crate) const HASH_PATTERN: &str = "^(0x)?[0-9a-fA-F]{1,32}$";

/// Схема аргументов инструмента.
///
/// # Ошибки
///
/// Тип из манифеста не найден в наборе дескрипторов.
pub(crate) fn tool_schema(
    tool: &Tool,
    request: &MessageDescriptor,
    pool: &DescriptorPool,
    formats: &Formats,
) -> Result<Map<String, Value>, String> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    if tool.flattened {
        if is_wkt(request.full_name()) && tool.params.len() == 1 {
            let param = &tool.params[0];
            properties.insert(param.name.to_owned(), param_schema(param, pool, formats)?);
            required.push(Value::String(param.name.to_owned()));
        } else {
            for param in tool.params {
                properties.insert(param.name.to_owned(), param_schema(param, pool, formats)?);
                required.push(Value::String(param.name.to_owned()));
            }
        }
    } else {
        let param = tool.params.first().ok_or_else(|| {
            format!(
                "the tool '{}' has no request parameter for '{}'",
                tool.name, tool.request
            )
        })?;
        properties.insert("request".to_owned(), message_schema(request, formats, 0));
        if !param.description.is_empty()
            && let Some(property) = properties.get_mut("request").and_then(Value::as_object_mut)
        {
            property.insert(
                "description".to_owned(),
                Value::String(param.description.to_owned()),
            );
        }
        required.push(Value::String("request".to_owned()));
    }
    let mut root = Map::new();
    root.insert("type".to_owned(), Value::String("object".to_owned()));
    root.insert("properties".to_owned(), Value::Object(properties));
    if !required.is_empty() {
        root.insert("required".to_owned(), Value::Array(required));
    }
    root.insert("additionalProperties".to_owned(), Value::Bool(false));
    Ok(root)
}

/// Схема параметра из манифеста.
fn param_schema(
    param: &ToolParam,
    pool: &DescriptorPool,
    formats: &Formats,
) -> Result<Value, String> {
    let mut schema = kind_schema(&param.kind, pool, formats)?;
    if param.repeated {
        let items = schema;
        schema = json!({"type": "array", "items": items});
    }
    if !param.description.is_empty()
        && let Some(object) = schema.as_object_mut()
    {
        object.insert(
            "description".to_owned(),
            Value::String(param.description.to_owned()),
        );
    }
    Ok(schema)
}

/// Схема вида значения.
fn kind_schema(
    kind: &ParamKind,
    pool: &DescriptorPool,
    formats: &Formats,
) -> Result<Value, String> {
    let schema = match kind {
        ParamKind::String => json!({"type": "string"}),
        ParamKind::Bytes => json!({"type": "string", "format": "byte"}),
        ParamKind::Bool => json!({"type": "boolean"}),
        ParamKind::Int32 => json!({"type": "integer", "format": "int32"}),
        ParamKind::Int64 => json!({"type": "integer", "format": "int64"}),
        ParamKind::Uint32 => json!({"type": "integer", "format": "uint32", "minimum": 0}),
        ParamKind::Uint64 => json!({"type": "integer", "format": "uint64", "minimum": 0}),
        ParamKind::Float => json!({"type": "number", "format": "float"}),
        ParamKind::Double => json!({"type": "number", "format": "double"}),
        ParamKind::Guid => json!({"type": "string", "format": "uuid"}),
        ParamKind::Hash128 => json!({"type": "string", "pattern": HASH_PATTERN}),
        ParamKind::Enum(name) => {
            let descriptor = pool
                .get_enum_by_name(name.trim_start_matches('.'))
                .ok_or_else(|| {
                    format!("the enum type '{name}' is not found in the descriptor set")
                })?;
            enum_schema(&descriptor)
        }
        ParamKind::Message(name) => {
            let descriptor = pool
                .get_message_by_name(name.trim_start_matches('.'))
                .ok_or_else(|| {
                    format!("the message type '{name}' is not found in the descriptor set")
                })?;
            message_schema(&descriptor, formats, 0)
        }
    };
    Ok(schema)
}

/// Схема модели; вложенные модели встраиваются, рекурсия обрывается.
fn message_schema(descriptor: &MessageDescriptor, formats: &Formats, depth: usize) -> Value {
    if let Some(schema) = well_known_schema(descriptor.full_name()) {
        return schema;
    }
    if depth >= MAX_DEPTH {
        return json!({"type": "object", "additionalProperties": true});
    }
    let mut properties = Map::new();
    for field in descriptor.fields() {
        let mut schema = field_schema(&field, formats, depth + 1);
        if let Some(format) = formats.kind(descriptor.full_name(), field.name())
            && let Some(object) = schema.as_object_mut()
        {
            apply_format(object, format, field.supports_presence(), field.is_list());
        }
        properties.insert(field.name().to_owned(), schema);
    }
    json!({
        "type": "object",
        "properties": Value::Object(properties),
        "additionalProperties": false,
    })
}

/// Схема поля модели.
fn field_schema(field: &FieldDescriptor, formats: &Formats, depth: usize) -> Value {
    let base = if field.is_map() {
        map_schema(field, formats, depth)
    } else {
        kind_schema_value(&field.kind(), formats, depth)
    };
    if field.is_list() && !field.is_map() {
        json!({"type": "array", "items": base})
    } else {
        base
    }
}

/// Схема словаря: ключ — строка, значение — поле `value` записи словаря.
fn map_schema(field: &FieldDescriptor, formats: &Formats, depth: usize) -> Value {
    let Kind::Message(entry) = field.kind() else {
        return json!({"type": "object", "additionalProperties": true});
    };
    let value = entry
        .fields()
        .find(|field| field.name() == "value")
        .map_or_else(
            || json!({}),
            |field| kind_schema_value(&field.kind(), formats, depth + 1),
        );
    json!({"type": "object", "additionalProperties": value})
}

/// Схема вида поля модели.
fn kind_schema_value(kind: &Kind, formats: &Formats, depth: usize) -> Value {
    match kind {
        Kind::Double => json!({"type": "number", "format": "double"}),
        Kind::Float => json!({"type": "number", "format": "float"}),
        Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => {
            json!({"type": "integer", "format": "int32"})
        }
        Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => {
            json!({"type": "integer", "format": "int64"})
        }
        Kind::Uint32 | Kind::Fixed32 => {
            json!({"type": "integer", "format": "uint32", "minimum": 0})
        }
        Kind::Uint64 | Kind::Fixed64 => {
            json!({"type": "integer", "format": "uint64", "minimum": 0})
        }
        Kind::Bool => json!({"type": "boolean"}),
        Kind::String => json!({"type": "string"}),
        Kind::Bytes => json!({"type": "string", "format": "byte"}),
        Kind::Message(descriptor) => message_schema(descriptor, formats, depth),
        Kind::Enum(descriptor) => enum_schema(descriptor),
    }
}

/// Схема перечисления: строковые имена значений.
fn enum_schema(descriptor: &EnumDescriptor) -> Value {
    let values: Vec<Value> = descriptor
        .values()
        .map(|value| Value::String(value.name().to_owned()))
        .collect();
    json!({"type": "string", "enum": values})
}

/// Разметка `[guid]` и `[hash128]` поверх схемы поля.
fn apply_format(
    schema: &mut Map<String, Value>,
    format: redup_stubgen_runtime::FieldFormatKind,
    presence: bool,
    repeated: bool,
) {
    let (schema_type, extra) = match format {
        redup_stubgen_runtime::FieldFormatKind::Guid => ("string", json!({"format": "uuid"})),
        redup_stubgen_runtime::FieldFormatKind::Hash128 => {
            ("string", json!({"pattern": HASH_PATTERN}))
        }
    };
    let mut base = Map::new();
    base.insert("type".to_owned(), Value::String(schema_type.to_owned()));
    if let Some(extra) = extra.as_object() {
        for (name, value) in extra {
            base.insert(name.clone(), value.clone());
        }
    }
    if presence && !repeated {
        base.insert("type".to_owned(), json!([schema_type, "null"]));
    }
    if repeated {
        schema.insert("type".to_owned(), Value::String("array".to_owned()));
        schema.insert("items".to_owned(), Value::Object(base));
    } else {
        *schema = base;
    }
}

/// Схема известных типов `google.protobuf`.
fn well_known_schema(name: &str) -> Option<Value> {
    let schema = match name {
        "google.protobuf.Timestamp" => json!({"type": "string", "format": "date-time"}),
        "google.protobuf.Duration" => json!({
            "type": "string",
            "pattern": "^-?[0-9]+(\\.[0-9]+)?s$",
        }),
        "google.protobuf.StringValue" => json!({"type": "string"}),
        "google.protobuf.BytesValue" => json!({"type": "string", "format": "byte"}),
        "google.protobuf.BoolValue" => json!({"type": "boolean"}),
        "google.protobuf.Int32Value" => json!({"type": "integer", "format": "int32"}),
        "google.protobuf.Int64Value" => json!({"type": "integer", "format": "int64"}),
        "google.protobuf.UInt32Value" => {
            json!({"type": "integer", "format": "uint32", "minimum": 0})
        }
        "google.protobuf.UInt64Value" => {
            json!({"type": "integer", "format": "uint64", "minimum": 0})
        }
        "google.protobuf.FloatValue" => json!({"type": "number", "format": "float"}),
        "google.protobuf.DoubleValue" => json!({"type": "number", "format": "double"}),
        "google.protobuf.Struct" => json!({"type": "object", "additionalProperties": true}),
        "google.protobuf.Value" => json!({}),
        "google.protobuf.ListValue" => json!({"type": "array", "items": {}}),
        "google.protobuf.Any" => json!({"type": "object"}),
        "google.protobuf.FieldMask" => json!({"type": "string"}),
        "google.protobuf.Empty" => json!({"type": "object", "additionalProperties": false}),
        _ => return None,
    };
    Some(schema)
}

/// Тип из `google.protobuf`: его запись JSON отличается от обычной модели.
fn is_wkt(name: &str) -> bool {
    name.starts_with("google.protobuf.")
}

#[cfg(test)]
mod tests {
    use prost_reflect::DescriptorPool;
    use redup_stubgen_runtime::{
        FieldFormat, FieldFormatKind, Idempotency, ParamKind, Tool, ToolParam,
    };

    use super::{HASH_PATTERN, tool_schema};
    use crate::catalog::Binding;
    use crate::formats::Formats;

    static FORMATS: &[FieldFormat] = &[FieldFormat {
        message: ".test.Blob",
        field: "hash",
        format: FieldFormatKind::Hash128,
    }];

    static PARAMS: &[ToolParam] = &[
        ToolParam {
            name: "hash",
            description: "A hash.",
            kind: ParamKind::Hash128,
            repeated: false,
        },
        ToolParam {
            name: "parts",
            description: "Parts.",
            kind: ParamKind::String,
            repeated: true,
        },
    ];

    static FLAT: Tool = Tool {
        name: "flat",
        description: "Flat.",
        method: "/test.Service/Flat",
        request: ".test.Flat",
        response: ".test.Reply",
        params: PARAMS,
        flattened: true,
        idempotency: Idempotency::NoSideEffects,
    };

    static WHOLE: Tool = Tool {
        name: "whole",
        description: "Whole.",
        method: "/test.Service/Whole",
        request: ".test.Blob",
        response: ".test.Reply",
        params: &[ToolParam {
            name: "request",
            description: "The blob.",
            kind: ParamKind::Message(".test.Blob"),
            repeated: false,
        }],
        flattened: false,
        idempotency: Idempotency::NoSideEffects,
    };

    fn pool() -> DescriptorPool {
        crate::test_contract::pool()
    }

    fn formats() -> Formats {
        Formats::from_bindings(&[Binding {
            tools: &[],
            formats: FORMATS,
            group: "test".to_owned(),
        }])
    }

    #[test]
    fn flattened_params_become_properties() {
        let pool = pool();
        let schema = tool_schema(
            &FLAT,
            &request(&pool, "test.Flat"),
            &pool,
            &Formats::default(),
        )
        .expect("a schema");
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(schema["properties"]["hash"]["type"], "string");
        assert_eq!(schema["properties"]["hash"]["pattern"], HASH_PATTERN);
        assert_eq!(schema["properties"]["parts"]["type"], "array");
        assert_eq!(schema["properties"]["parts"]["items"]["type"], "string");
        let required = schema["required"].as_array().expect("required");
        assert_eq!(required.len(), 2);
    }

    #[test]
    fn whole_request_is_a_nested_model() {
        let pool = pool();
        let schema =
            tool_schema(&WHOLE, &request(&pool, "test.Blob"), &pool, &formats()).expect("a schema");
        assert_eq!(schema["required"][0], "request");
        assert_eq!(schema["properties"]["request"]["type"], "object");
        assert_eq!(
            schema["properties"]["request"]["properties"]["size"]["type"],
            "integer"
        );
        let hash = &schema["properties"]["request"]["properties"]["hash"];
        assert_eq!(hash["type"], "string");
        assert_eq!(hash["pattern"], HASH_PATTERN);
        let parts = &schema["properties"]["request"]["properties"]["parts"];
        assert_eq!(parts["type"], "array");
        assert_eq!(parts["items"]["type"], "string");
    }

    fn request(pool: &DescriptorPool, name: &str) -> prost_reflect::MessageDescriptor {
        pool.get_message_by_name(name).expect("the request type")
    }
}
