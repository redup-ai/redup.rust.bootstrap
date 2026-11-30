//! Сборка сообщения запроса из пути, query-строки и тела.

use std::fmt;

use prost_reflect::{DescriptorPool, DynamicMessage, FieldDescriptor, Kind, MessageDescriptor};
use redup_bootstrap_grpc::HttpRoute;
use serde_json::{Map, Value};

/// Ошибка разбора запроса: клиент прислал недопустимые данные.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RequestError {
    message: String,
}

impl RequestError {
    /// Ошибка с текстом `message`.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// Собирает сообщение запроса по маршруту, параметрам пути, query-строке и телу.
pub(crate) fn build(
    pool: &DescriptorPool,
    route: HttpRoute,
    params: &[(String, String)],
    query: Option<&str>,
    body: &[u8],
) -> Result<DynamicMessage, RequestError> {
    let descriptor = pool.get_message_by_name(route.request()).ok_or_else(|| {
        RequestError::new(format!(
            "the request type '{}' is not found in the descriptor set",
            route.request()
        ))
    })?;
    let mut object = body_object(route, body)?;

    // Query идёт до пути: параметр пути главнее одноимённого query-значения.
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        for (key, value) in parse_query(query)? {
            bind_query(&mut object, &descriptor, &key, &value)?;
        }
    }
    for (name, value) in params {
        bind_path(&mut object, &descriptor, name, value)?;
    }

    let value = Value::Object(object);
    crate::json::deserialize(pool, route.request(), value).map_err(|error| {
        RequestError::new(format!("the request does not match the contract: {error}"))
    })
}

/// Тело запроса как объект JSON.
fn body_object(route: HttpRoute, body: &[u8]) -> Result<Map<String, Value>, RequestError> {
    match route.body() {
        "*" => {
            if body.is_empty() {
                return Ok(Map::new());
            }
            let value: Value = serde_json::from_slice(body).map_err(|error| {
                RequestError::new(format!("the request body is not valid JSON: {error}"))
            })?;
            match value {
                Value::Object(object) => Ok(object),
                _ => Err(RequestError::new("the request body must be a JSON object")),
            }
        }
        "" => Ok(Map::new()),
        selector => Err(RequestError::new(format!(
            "the body selector '{selector}' is not supported"
        ))),
    }
}

/// Разбирает query-строку в пары; повторяющиеся ключи сохраняются.
fn parse_query(query: &str) -> Result<Vec<(String, String)>, RequestError> {
    serde_urlencoded::from_str::<Vec<(String, String)>>(query)
        .map_err(|error| RequestError::new(format!("the query string is invalid: {error}")))
}

/// Привязывает query-параметр `key` к полю сообщения.
fn bind_query(
    object: &mut Map<String, Value>,
    descriptor: &MessageDescriptor,
    key: &str,
    value: &str,
) -> Result<(), RequestError> {
    let Some((fields, field)) = resolve(descriptor, key) else {
        // Неизвестный query-параметр не должен ломать запрос: фронты добавляют служебные ключи.
        return Ok(());
    };
    if field.is_map() {
        return Err(RequestError::new(format!(
            "the query parameter '{key}' is a map; maps are not supported in query"
        )));
    }
    let parsed = parse_scalar(value, &field).map_err(|error| {
        RequestError::new(format!("the query parameter '{key}' is invalid: {error}"))
    })?;
    if field.is_list() {
        let target = target_object(object, &fields)?;
        let name = field.json_name().to_owned();
        let entry = target
            .entry(name)
            .or_insert_with(|| Value::Array(Vec::new()));
        let Value::Array(items) = entry else {
            return Err(RequestError::new(format!(
                "the query parameter '{key}' mixes repeated and single values"
            )));
        };
        items.push(parsed);
    } else {
        set_field(object, &fields, &field, parsed)?;
    }
    Ok(())
}

/// Привязывает параметр пути `name` к полю сообщения.
fn bind_path(
    object: &mut Map<String, Value>,
    descriptor: &MessageDescriptor,
    name: &str,
    value: &str,
) -> Result<(), RequestError> {
    let Some((fields, field)) = resolve(descriptor, name) else {
        return Err(RequestError::new(format!(
            "the path parameter '{name}' is not found in the request type"
        )));
    };
    if field.is_list() || field.is_map() || matches!(field.kind(), Kind::Message(_)) {
        return Err(RequestError::new(format!(
            "the path parameter '{name}' must be a scalar"
        )));
    }
    let parsed = parse_scalar(value, &field).map_err(|error| {
        RequestError::new(format!("the path parameter '{name}' is invalid: {error}"))
    })?;
    set_field(object, &fields, &field, parsed)
}

/// Находит поле по имени proto или JSON: промежуточные поля и само поле.
fn resolve(
    descriptor: &MessageDescriptor,
    name: &str,
) -> Option<(Vec<FieldDescriptor>, FieldDescriptor)> {
    let mut current = descriptor.clone();
    let mut fields = Vec::new();
    let segments: Vec<&str> = name.split('.').collect();
    for (position, segment) in segments.iter().enumerate() {
        let field = current
            .get_field_by_name(segment)
            .or_else(|| current.get_field_by_json_name(segment))?;
        if position + 1 < segments.len() {
            if field.is_list() || field.is_map() {
                return None;
            }
            let Kind::Message(message) = field.kind() else {
                return None;
            };
            fields.push(field);
            current = message;
        } else {
            return Some((fields, field));
        }
    }
    None
}

/// Объект, в который кладётся значение: промежуточные объекты создаются по пути.
fn target_object<'a>(
    object: &'a mut Map<String, Value>,
    fields: &[FieldDescriptor],
) -> Result<&'a mut Map<String, Value>, RequestError> {
    let mut current = object;
    for field in fields {
        let entry = current
            .entry(field.json_name().to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        let Value::Object(next) = entry else {
            return Err(RequestError::new(format!(
                "the field '{}' is already a scalar",
                field.json_name()
            )));
        };
        current = next;
    }
    Ok(current)
}

/// Ставит значение в объект по пути полей.
fn set_field(
    object: &mut Map<String, Value>,
    fields: &[FieldDescriptor],
    field: &FieldDescriptor,
    value: Value,
) -> Result<(), RequestError> {
    let target = target_object(object, fields)?;
    target.insert(field.json_name().to_owned(), value);
    Ok(())
}

/// Разбирает скалярное значение в JSON по виду поля.
fn parse_scalar(value: &str, field: &FieldDescriptor) -> Result<Value, String> {
    match field.kind() {
        Kind::String | Kind::Bytes => Ok(Value::String(value.to_owned())),
        Kind::Bool => match value {
            "true" | "1" => Ok(Value::Bool(true)),
            "false" | "0" => Ok(Value::Bool(false)),
            _ => Err("a boolean is expected".to_owned()),
        },
        Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => value
            .parse::<i32>()
            .map(|value| Value::from(i64::from(value)))
            .map_err(|_| "a 32-bit signed integer is expected".to_owned()),
        Kind::Uint32 | Kind::Fixed32 => value
            .parse::<u32>()
            .map(|value| Value::from(i64::from(value)))
            .map_err(|_| "a 32-bit unsigned integer is expected".to_owned()),
        Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => value
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| "a 64-bit signed integer is expected".to_owned()),
        Kind::Uint64 | Kind::Fixed64 => value
            .parse::<u64>()
            .map(Value::from)
            .map_err(|_| "a 64-bit unsigned integer is expected".to_owned()),
        Kind::Float | Kind::Double => {
            let parsed: f64 = value
                .parse()
                .map_err(|_| "a number is expected".to_owned())?;
            serde_json::Number::from_f64(parsed)
                .map(Value::Number)
                .ok_or_else(|| "a finite number is expected".to_owned())
        }
        Kind::Enum(_) => {
            if let Ok(number) = value.parse::<i32>() {
                Ok(Value::from(number))
            } else {
                Ok(Value::String(value.to_owned()))
            }
        }
        Kind::Message(_) => Err("a message value is not supported here".to_owned()),
    }
}
