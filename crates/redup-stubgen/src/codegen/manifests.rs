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
    let mut text = String::new();
    text.push_str("// Манифесты методов: аутентификация и инструменты MCP.\n");
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    if services.is_empty() {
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
    text.push_str("}\n");
    text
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
            "            ::redup_stubgen_runtime::Tool {{\n                name: {},\n                description: {},\n                method: {},\n                request: {},",
            literal(&tool.name),
            literal(&tool.description),
            literal(&method.path),
            literal(&tool.request)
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
                "                ],\n                idempotency: ::redup_stubgen_runtime::Idempotency::{},\n            }},",
                tool.idempotency.name()
            );
        } else {
            let _ = writeln!(
                text,
                "                idempotency: ::redup_stubgen_runtime::Idempotency::{},\n            }},",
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
