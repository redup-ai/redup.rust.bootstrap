//! Документ OpenAPI 3.1 пакета proto: пути из маршрутов и схемы из сообщений.

use std::collections::{BTreeMap, HashMap, HashSet};

use prost_types::field_descriptor_proto::Type;
use serde_json::{Map, Value, json};

use crate::markers;
use crate::routes::{RouteDecl, RouteTable};
use crate::scan::{EnumDecl, FieldDecl, MessageDecl, MethodDecl, PackageDecl, ServiceDecl};

/// Строит документ пакета; `None` — в пакете нет транскодируемых методов.
pub(crate) fn render(package: &PackageDecl<'_>, routes: &RouteTable) -> Option<String> {
    let mut builder = Builder::new(package);
    let tagged = builder.paths(routes)?;
    let mut root = Map::new();
    root.insert("openapi".to_owned(), json!("3.1.0"));
    root.insert(
        "info".to_owned(),
        json!({
            "title": package.name,
            "version": version(package.name),
        }),
    );
    root.insert("paths".to_owned(), Value::Object(tagged));
    builder.error_schema();
    if !builder.schemas.is_empty() {
        root.insert(
            "components".to_owned(),
            json!({ "schemas": builder.schemas }),
        );
    }
    serde_json::to_string_pretty(&Value::Object(root)).ok()
}

/// Построитель документа: схемы, сообщения и перечисления пакета.
struct Builder<'a> {
    package: &'a PackageDecl<'a>,
    messages: HashMap<String, &'a MessageDecl<'a>>,
    enums: HashMap<String, &'a EnumDecl<'a>>,
    schemas: Map<String, Value>,
    visited: HashSet<String>,
    operation_ids: HashMap<String, usize>,
}

impl<'a> Builder<'a> {
    fn new(package: &'a PackageDecl<'a>) -> Self {
        let messages = package
            .messages
            .iter()
            .map(|message| (normalize(&message.proto_name), message))
            .collect();
        let enums = package
            .enums
            .iter()
            .map(|enumeration| (normalize(&enumeration.proto_name), enumeration))
            .collect();
        Self {
            package,
            messages,
            enums,
            schemas: Map::new(),
            visited: HashSet::new(),
            operation_ids: HashMap::new(),
        }
    }

    /// Пути документа; `None` — маршрутов нет.
    fn paths(&mut self, routes: &RouteTable) -> Option<Map<String, Value>> {
        let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        for service in &self.package.services {
            for method in &service.methods {
                let Some(decls) = routes.by_grpc.get(&method.path) else {
                    continue;
                };
                for route in decls {
                    let operation = self.operation(service, method, route);
                    paths
                        .entry(route.template.clone())
                        .or_default()
                        .insert(route.method.to_ascii_lowercase(), operation);
                }
            }
        }
        if paths.is_empty() {
            return None;
        }
        Some(
            paths
                .into_iter()
                .map(|(path, operations)| (path, Value::Object(operations)))
                .collect(),
        )
    }

    /// Операция одного маршрута.
    fn operation(
        &mut self,
        service: &ServiceDecl<'_>,
        method: &MethodDecl<'_>,
        route: &RouteDecl,
    ) -> Value {
        let request = self
            .messages
            .get(&normalize(route.request.trim_start_matches('.')))
            .copied();
        let response = self.message_ref(&route.response);
        let text = markers::strip_known_tags(&method.comment.text());
        let (summary, description) = split_comment(&text, method);
        let variables = template_vars(&route.template);
        let mut parameters = Vec::new();
        for name in &variables {
            let field_decl = request.and_then(|message| field(&self.messages, message, name));
            let schema = match field_decl {
                Some(field) => self.field_schema(field),
                None => json!({"type": "string"}),
            };
            parameters.push(json!({
                "name": name,
                "in": "path",
                "required": true,
                "schema": schema,
            }));
        }
        if route.body != "*"
            && let Some(request) = request
        {
            for field_decl in &request.fields {
                if variables.iter().any(|name| name == field_decl.proto.name()) {
                    continue;
                }
                let Some(schema) = self.query_schema(field_decl) else {
                    continue;
                };
                parameters.push(json!({
                    "name": field_decl.proto.name(),
                    "in": "query",
                    "required": false,
                    "description": markers::strip_known_tags(&field_decl.comment.text()),
                    "schema": schema,
                }));
            }
        }
        let mut operation = Map::new();
        operation.insert("tags".to_owned(), json!([service.name]));
        let base = format!("{}_{}", service.name, method.proto.name());
        let count = self.operation_ids.entry(base.clone()).or_insert(0);
        *count += 1;
        let operation_id = if *count == 1 {
            base
        } else {
            format!("{base}_{count}")
        };
        operation.insert("operationId".to_owned(), json!(operation_id));
        if !summary.is_empty() {
            operation.insert("summary".to_owned(), json!(summary));
        }
        if !description.is_empty() {
            operation.insert("description".to_owned(), json!(description));
        }
        if !parameters.is_empty() {
            operation.insert("parameters".to_owned(), Value::Array(parameters));
        }
        if route.body == "*" && route.request != "google.protobuf.Empty" {
            operation.insert(
                "requestBody".to_owned(),
                json!({
                    "required": true,
                    "content": { "application/json": { "schema": request_ref(route.request.as_str()) } },
                }),
            );
        }
        operation.insert(
            "responses".to_owned(),
            json!({
                "200": {
                    "description": "OK",
                    "content": { "application/json": { "schema": response } },
                },
                "default": {
                    "description": "Error",
                    "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } },
                },
            }),
        );
        Value::Object(operation)
    }

    /// Схема query-параметра: скаляр, enum или их массив.
    fn query_schema(&mut self, field: &FieldDecl<'_>) -> Option<Value> {
        if field.map || field.proto.r#type() == Type::Message || field.proto.r#type() == Type::Group
        {
            return None;
        }
        let base = self.base_schema(field);
        if field.repeated {
            Some(json!({"type": "array", "items": base}))
        } else {
            Some(base)
        }
    }

    /// Ссылка на сообщение с регистрацией его схемы.
    fn message_ref(&mut self, name: &str) -> Value {
        let name = normalize(name.trim_start_matches('.'));
        if let Some(well_known) = well_known(&name) {
            return well_known;
        }
        if !self.visited.insert(name.clone()) {
            return reference(&name);
        }
        let Some(message) = self.messages.get(&name).copied() else {
            return json!({"type": "object"});
        };
        self.schemas.insert(name.clone(), Value::Object(Map::new()));
        let mut properties = Map::new();
        for field in &message.fields {
            let mut schema = self.field_schema(field);
            if let Some(object) = schema.as_object_mut() {
                let description = markers::strip_known_tags(&field.comment.text());
                if !description.is_empty() {
                    object.insert("description".to_owned(), json!(description));
                }
            }
            properties.insert(field.proto.name().to_owned(), schema);
        }
        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(properties));
        let description = markers::strip_known_tags(&message.comment.text());
        if !description.is_empty() {
            schema.insert("description".to_owned(), json!(description));
        }
        self.schemas.insert(name, Value::Object(schema));
        reference(message.proto_name.trim_start_matches('.'))
    }

    /// Схема поля с учётом repeated и map.
    fn field_schema(&mut self, field: &FieldDecl<'_>) -> Value {
        if field.map {
            return json!({"type": "object"});
        }
        let base = self.base_schema(field);
        if field.repeated {
            json!({"type": "array", "items": base})
        } else {
            base
        }
    }

    /// Схема одного значения без repeated.
    fn base_schema(&mut self, field: &FieldDecl<'_>) -> Value {
        match field.proto.r#type() {
            Type::String => json!({"type": "string"}),
            Type::Bytes => json!({"type": "string", "format": "byte"}),
            Type::Bool => json!({"type": "boolean"}),
            Type::Int32 | Type::Sint32 | Type::Sfixed32 => {
                json!({"type": "integer", "format": "int32"})
            }
            Type::Uint32 | Type::Fixed32 => json!({"type": "integer", "format": "uint32"}),
            Type::Int64 | Type::Sint64 | Type::Sfixed64 => {
                json!({"type": "string", "format": "int64"})
            }
            Type::Uint64 | Type::Fixed64 => json!({"type": "string", "format": "uint64"}),
            Type::Float => json!({"type": "number", "format": "float"}),
            Type::Double => json!({"type": "number", "format": "double"}),
            Type::Enum => self.enum_schema(field.proto.type_name()),
            Type::Message | Type::Group => self.message_ref(field.proto.type_name()),
        }
    }

    /// Схема перечисления; значения — как во внешнем JSON: префикс срезан.
    fn enum_schema(&self, type_name: &str) -> Value {
        let name = normalize(type_name.trim_start_matches('.'));
        let Some(enumeration) = self.enums.get(&name) else {
            return json!({"type": "string"});
        };
        let prefix = enum_prefix(enumeration.proto.name());
        let values: Vec<&str> = enumeration
            .proto
            .value
            .iter()
            .map(|value| value.name())
            .map(|value| value.strip_prefix(&prefix).unwrap_or(value))
            .collect();
        let description = markers::strip_known_tags(&enumeration.comment.text());
        if enumeration.flag {
            let mut schema = json!({
                "oneOf": [
                    { "type": "string", "enum": values },
                    { "type": "integer", "format": "int32" }
                ]
            });
            if !description.is_empty()
                && let Some(object) = schema.as_object_mut()
            {
                object.insert("description".to_owned(), json!(description));
            }
            return schema;
        }
        let mut schema = json!({"type": "string", "enum": values});
        if !description.is_empty()
            && let Some(object) = schema.as_object_mut()
        {
            object.insert("description".to_owned(), json!(description));
        }
        schema
    }

    /// Схема плоского тела ошибки в `components`.
    fn error_schema(&mut self) {
        self.schemas.insert(
            "Error".to_owned(),
            json!({
                "type": "object",
                "properties": {
                    "code": { "type": "integer", "format": "int32" },
                    "status": { "type": "string" },
                    "message": { "type": "string" },
                    "reason": { "type": "string" }
                }
            }),
        );
    }
}

/// Находит поле по имени или пути с точками.
fn field<'a>(
    messages: &HashMap<String, &'a MessageDecl<'a>>,
    message: &'a MessageDecl<'a>,
    name: &str,
) -> Option<&'a FieldDecl<'a>> {
    let mut current = message;
    let parts: Vec<&str> = name.split('.').collect();
    for (position, part) in parts.iter().enumerate() {
        let found = current
            .fields
            .iter()
            .find(|field| field.proto.name() == *part)?;
        if position + 1 == parts.len() {
            return Some(found);
        }
        let type_name = normalize(found.proto.type_name().trim_start_matches('.'));
        current = *messages.get(&type_name)?;
    }
    None
}

/// Имена параметров шаблона пути.
fn template_vars(template: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = after[..end].split('=').next().unwrap_or("").trim();
        if !name.is_empty() {
            names.push(name.to_owned());
        }
        rest = &after[end + 1..];
    }
    names
}

/// Имя схемы без ведущей точки.
fn normalize(name: &str) -> String {
    name.trim_start_matches('.').to_owned()
}

/// Ссылка на схему компонента.
fn reference(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

/// Ссылка на схему запроса.
fn request_ref(name: &str) -> Value {
    reference(name.trim_start_matches('.'))
}

/// Известные типы proto в форме JSON.
fn well_known(name: &str) -> Option<Value> {
    let schema = match name {
        "google.protobuf.Timestamp" => json!({"type": "string", "format": "date-time"}),
        "google.protobuf.Duration" => json!({"type": "string"}),
        "google.protobuf.Empty" => json!({"type": "object"}),
        "google.protobuf.Struct" | "google.protobuf.Value" => json!({"type": "object"}),
        "google.protobuf.Any" => json!({"type": "object"}),
        "google.protobuf.DoubleValue" => json!({"type": "number", "format": "double"}),
        "google.protobuf.FloatValue" => json!({"type": "number", "format": "float"}),
        "google.protobuf.Int64Value" => json!({"type": "string", "format": "int64"}),
        "google.protobuf.UInt64Value" => json!({"type": "string", "format": "uint64"}),
        "google.protobuf.Int32Value" => json!({"type": "integer", "format": "int32"}),
        "google.protobuf.UInt32Value" => json!({"type": "integer", "format": "uint32"}),
        "google.protobuf.BoolValue" => json!({"type": "boolean"}),
        "google.protobuf.StringValue" => json!({"type": "string"}),
        "google.protobuf.BytesValue" => json!({"type": "string", "format": "byte"}),
        _ => return None,
    };
    Some(schema)
}

/// Версия документа: хвост `vN` пакета или `1.0.0`.
fn version(package: &str) -> String {
    package
        .rsplit('.')
        .next()
        .filter(|tail| tail.starts_with('v') && tail[1..].chars().all(|c| c.is_ascii_digit()))
        .map_or_else(|| "1.0.0".to_owned(), str::to_owned)
}

/// Первая строка комментария — краткое описание, остальное — подробное.
fn split_comment(text: &str, method: &MethodDecl<'_>) -> (String, String) {
    if text.is_empty() {
        return (method.proto.name().to_owned(), String::new());
    }
    match text.split_once('\n') {
        Some((summary, rest)) => (summary.trim().to_owned(), rest.trim().to_owned()),
        None => (text.trim().to_owned(), String::new()),
    }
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
