//! Манифесты методов: маркеры аутентификации и инструменты MCP.

use std::fmt::Write as _;

use crate::markers::Marker;
use crate::names::snake;
use crate::scan::{PackageDecl, ParamType, ServiceDecl};

/// Пишет манифесты методов пакета.
pub(crate) fn render(package: &PackageDecl<'_>) -> String {
    let services: Vec<&ServiceDecl<'_>> = package
        .services
        .iter()
        .filter(|service| {
            service
                .methods
                .iter()
                .any(|method| method.tool.is_some() || !method.auth.is_empty())
        })
        .collect();
    let formats = formats(package);
    let mut text = String::new();
    text.push_str("// Манифесты методов: аутентификация, инструменты MCP и разметка моделей.\n");
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    if services.is_empty() && formats.is_empty() {
        return text;
    }
    text.push_str("/// Манифесты служб пакета.\npub mod manifests {\n");
    for service in services {
        let module = snake(&service.name);
        let _ = writeln!(
            text,
            "    /// Манифесты службы `{}`.\n    pub mod {module} {{",
            service.name
        );
        render_auth(&mut text, service);
        render_tools(&mut text, service);
        text.push_str("    }\n\n");
    }
    render_formats(&mut text, &formats);
    text.push_str("}\n");
    text
}

/// Поле модели с разметкой `[guid]` или `[hash128]`.
struct FormatDecl<'a> {
    message: &'a str,
    field: &'a str,
    kind: &'static str,
}

/// Поля всех сообщений пакета с разметкой `[guid]` и `[hash128]`.
fn formats<'a>(package: &'a PackageDecl<'a>) -> Vec<FormatDecl<'a>> {
    let mut formats = Vec::new();
    for message in &package.messages {
        for field in &message.fields {
            let kind = if field.guid {
                Some("Guid")
            } else if field.hash.is_some() {
                Some("Hash128")
            } else {
                None
            };
            let Some(kind) = kind else {
                continue;
            };
            formats.push(FormatDecl {
                message: &message.proto_name,
                field: field.proto.name(),
                kind,
            });
        }
    }
    formats
}

/// Разметка моделей, влияющая на запись JSON.
fn render_formats(text: &mut String, formats: &[FormatDecl<'_>]) {
    text.push_str("    /// Поля моделей с разметкой `[guid]` и `[hash128]`.\n");
    text.push_str("    pub const FIELD_FORMATS: &[::redup_stubgen_runtime::FieldFormat] = &[\n");
    for format in formats {
        let _ = writeln!(
            text,
            "        ::redup_stubgen_runtime::FieldFormat {{\n            message: {},\n            field: {},\n            format: ::redup_stubgen_runtime::FieldFormatKind::{},\n        }},",
            literal(format.message),
            literal(format.field),
            format.kind
        );
    }
    text.push_str("    ];\n");
}

/// Маркеры аутентификации методов службы.
fn render_auth(text: &mut String, service: &ServiceDecl<'_>) {
    text.push_str("        /// Маркеры аутентификации методов.\n");
    text.push_str("        pub const AUTH: &[::redup_stubgen_runtime::AuthMarker] = &[\n");
    for method in &service.methods {
        for marker in &method.auth {
            let kind = match marker {
                Marker::Anonymous => "Anonymous",
                Marker::OptionalAuth => "Optional",
                Marker::StepUp => "StepUp",
                _ => continue,
            };
            let _ = writeln!(
                text,
                "            ::redup_stubgen_runtime::AuthMarker {{\n                method: {},\n                kind: ::redup_stubgen_runtime::AuthKind::{kind},\n            }},",
                literal(&method.path)
            );
        }
    }
    text.push_str("        ];\n\n");
}

/// Инструменты MCP службы.
fn render_tools(text: &mut String, service: &ServiceDecl<'_>) {
    text.push_str("        /// Инструменты MCP.\n");
    text.push_str("        pub const TOOLS: &[::redup_stubgen_runtime::Tool] = &[\n");
    for method in &service.methods {
        let Some(tool) = &method.tool else {
            continue;
        };
        let _ = writeln!(
            text,
            "            ::redup_stubgen_runtime::Tool {{\n                name: {},\n                description: {},\n                method: {},\n                request: {},\n                response: {},",
            literal(&tool.name),
            literal(&tool.description),
            literal(&method.path),
            literal(&tool.request),
            literal(method.proto.output_type())
        );
        let has_params = !tool.params.is_empty() || !tool.flattened;
        if has_params {
            text.push_str("                params: &[\n");
        } else {
            text.push_str("                params: &[],\n");
        }
        if tool.flattened {
            for param in &tool.params {
                let _ = writeln!(
                    text,
                    "                    ::redup_stubgen_runtime::ToolParam {{\n                        name: {},\n                        description: {},\n                        kind: {},\n                        repeated: {},\n                    }},",
                    literal(&param.name),
                    literal(&param.description),
                    param_kind(&param.kind),
                    param.repeated
                );
            }
        } else {
            let _ = writeln!(
                text,
                "                    ::redup_stubgen_runtime::ToolParam {{\n                        name: \"request\",\n                        description: {},\n                        kind: ::redup_stubgen_runtime::ParamKind::Message({}),\n                        repeated: false,\n                    }},",
                literal(&tool.request_description),
                literal(&tool.request)
            );
        }
        if has_params {
            let _ = writeln!(
                text,
                "                ],\n                flattened: {},\n                idempotency: ::redup_stubgen_runtime::Idempotency::{},\n            }},",
                tool.flattened,
                tool.idempotency.name()
            );
        } else {
            let _ = writeln!(
                text,
                "                flattened: true,\n                idempotency: ::redup_stubgen_runtime::Idempotency::{},\n            }},",
                tool.idempotency.name()
            );
        }
    }
    text.push_str("        ];\n\n");
}

/// Вид значения параметра в сгенерированном коде.
fn param_kind(kind: &ParamType) -> String {
    match kind {
        ParamType::String => "::redup_stubgen_runtime::ParamKind::String".to_owned(),
        ParamType::Bytes => "::redup_stubgen_runtime::ParamKind::Bytes".to_owned(),
        ParamType::Bool => "::redup_stubgen_runtime::ParamKind::Bool".to_owned(),
        ParamType::Int32 => "::redup_stubgen_runtime::ParamKind::Int32".to_owned(),
        ParamType::Int64 => "::redup_stubgen_runtime::ParamKind::Int64".to_owned(),
        ParamType::Uint32 => "::redup_stubgen_runtime::ParamKind::Uint32".to_owned(),
        ParamType::Uint64 => "::redup_stubgen_runtime::ParamKind::Uint64".to_owned(),
        ParamType::Float => "::redup_stubgen_runtime::ParamKind::Float".to_owned(),
        ParamType::Double => "::redup_stubgen_runtime::ParamKind::Double".to_owned(),
        ParamType::Guid => "::redup_stubgen_runtime::ParamKind::Guid".to_owned(),
        ParamType::Hash128 => "::redup_stubgen_runtime::ParamKind::Hash128".to_owned(),
        ParamType::Enum(name) => {
            format!(
                "::redup_stubgen_runtime::ParamKind::Enum({})",
                literal(name)
            )
        }
        ParamType::Message(name) => {
            format!(
                "::redup_stubgen_runtime::ParamKind::Message({})",
                literal(name)
            )
        }
    }
}

/// Строковый литерал Rust с экранированием.
fn literal(value: &str) -> String {
    format!("{value:?}")
}
