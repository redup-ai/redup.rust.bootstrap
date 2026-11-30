//! Разбор аннотаций `google.api.http`: HTTP-маршруты для REST-поверхности.
//!
//! Расширение метода читается из набора дескрипторов через `prost-reflect`: prost-types теряет
//! неизвестные поля, а `MethodDescriptor::options` отдаёт исходные байты вместе с расширениями.
//! Неподдерживаемая аннотация — ошибка сборки, а не молчаливый пропуск.

use std::collections::HashMap;

use prost_reflect::{DescriptorPool, DynamicMessage, Value};

use crate::diagnostics::Diagnostic;

/// Коды диагностик разбора HTTP-аннотаций.
mod codes {
    /// Возможность `google.api.http` не поддерживается.
    pub(super) const UNSUPPORTED: &str = "SG0111";
    /// Некорректная аннотация или шаблон пути.
    pub(super) const INVALID: &str = "SG0112";
}

/// HTTP-маршрут метода до записи в сгенерированный код.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteDecl {
    /// HTTP-метод в верхнем регистре.
    pub(crate) method: String,
    /// Шаблон пути.
    pub(crate) template: String,
    /// Полный путь метода gRPC.
    pub(crate) grpc_path: String,
    /// Вид тела: `*` или пусто.
    pub(crate) body: String,
    /// Полное имя сообщения запроса.
    pub(crate) request: String,
    /// Полное имя сообщения ответа.
    pub(crate) response: String,
}

/// Результат разбора: маршруты по путям gRPC и диагностики.
pub(crate) struct RouteTable {
    /// Маршруты по полному пути метода gRPC.
    pub(crate) by_grpc: HashMap<String, Vec<RouteDecl>>,
    /// Найденные проблемы.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Разбирает HTTP-аннотации в наборе дескрипторов `bytes` для пакетов `packages`.
pub(crate) fn scan(bytes: &[u8], packages: &[String]) -> RouteTable {
    let mut table = RouteTable {
        by_grpc: HashMap::new(),
        diagnostics: Vec::new(),
    };
    let pool = match DescriptorPool::decode(bytes) {
        Ok(pool) => pool,
        Err(error) => {
            table.diagnostics.push(Diagnostic::error(
                codes::INVALID,
                "",
                "contracts",
                format!("the descriptor set cannot be read: {error}"),
            ));
            return table;
        }
    };
    let Some(extension) = pool.get_extension_by_name("google.api.http") else {
        return table;
    };

    for service in pool.services() {
        let package = service.package_name();
        if !packages.iter().any(|known| known == package) {
            continue;
        }
        for method in service.methods() {
            let options = method.options();
            if !options.has_extension(&extension) {
                continue;
            }
            let file = method.parent_service().parent_file().name().to_owned();
            let entity = format!("rpc {}.{}", service.full_name(), method.name());
            let path = format!("/{}/{}", service.full_name(), method.name());
            if method.is_client_streaming() || method.is_server_streaming() {
                table.diagnostics.push(Diagnostic::error(
                    codes::UNSUPPORTED,
                    file,
                    entity,
                    "a streaming method cannot be transcoded to HTTP",
                ));
                continue;
            }
            let Value::Message(rule) = options.get_extension(&extension).into_owned() else {
                table.diagnostics.push(Diagnostic::error(
                    codes::INVALID,
                    file,
                    entity,
                    "the google.api.http option is not a message",
                ));
                continue;
            };
            let mut bindings = Vec::new();
            collect_bindings(&rule, &mut bindings);
            if bindings.is_empty() {
                table.diagnostics.push(Diagnostic::error(
                    codes::INVALID,
                    file,
                    entity,
                    "the google.api.http option has no HTTP method and path",
                ));
                continue;
            }
            let mut routes = Vec::with_capacity(bindings.len());
            let mut failed = false;
            for binding in bindings {
                if !binding.body.is_empty() && binding.body != "*" {
                    table.diagnostics.push(Diagnostic::error(
                        codes::UNSUPPORTED,
                        file.clone(),
                        entity.clone(),
                        format!(
                            "a body selector '{}' is not supported; use body: \"*\" or no body",
                            binding.body
                        ),
                    ));
                    failed = true;
                    continue;
                }
                if !binding.response_body.is_empty() {
                    table.diagnostics.push(Diagnostic::error(
                        codes::UNSUPPORTED,
                        file.clone(),
                        entity.clone(),
                        "response_body is not supported",
                    ));
                    failed = true;
                    continue;
                }
                if let Err(problem) = check_template(&binding.template) {
                    table.diagnostics.push(Diagnostic::error(
                        codes::INVALID,
                        file.clone(),
                        entity.clone(),
                        format!(
                            "the path template '{}' is invalid: {problem}",
                            binding.template
                        ),
                    ));
                    failed = true;
                    continue;
                }
                routes.push(RouteDecl {
                    method: binding.method,
                    template: binding.template,
                    grpc_path: path.clone(),
                    body: binding.body,
                    request: method.input().full_name().to_owned(),
                    response: method.output().full_name().to_owned(),
                });
            }
            if failed {
                continue;
            }
            table.by_grpc.insert(path, routes);
        }
    }
    table
}

/// Один HTTP-глагол и путь из аннотации или из дополнительной привязки.
struct Binding {
    method: String,
    template: String,
    body: String,
    response_body: String,
}

/// Собирает привязки правила и его `additional_bindings`.
fn collect_bindings(rule: &DynamicMessage, bindings: &mut Vec<Binding>) {
    let body = string_field(rule, "body").unwrap_or_default();
    let response_body = string_field(rule, "response_body").unwrap_or_default();
    if let Some((method, template)) = verb(rule) {
        bindings.push(Binding {
            method,
            template,
            body,
            response_body,
        });
    }
    if let Some(Value::List(additional)) = rule.get_field_by_name("additional_bindings").as_deref()
    {
        for binding in additional {
            let Value::Message(binding) = binding else {
                continue;
            };
            collect_bindings(binding, bindings);
        }
    }
}

/// HTTP-метод и путь из правила.
fn verb(rule: &DynamicMessage) -> Option<(String, String)> {
    for name in ["get", "put", "post", "delete", "patch"] {
        if let Some(template) = string_field(rule, name) {
            return Some((name.to_ascii_uppercase(), template));
        }
    }
    let custom = rule.get_field_by_name("custom");
    let Some(Value::Message(custom)) = custom.as_deref() else {
        return None;
    };
    let kind = string_field(custom, "kind")?;
    let template = string_field(custom, "path")?;
    Some((kind.to_ascii_uppercase(), template))
}

/// Строковое поле сообщения; пустая строка — отсутствие значения.
fn string_field(message: &DynamicMessage, name: &str) -> Option<String> {
    match message.get_field_by_name(name)?.as_ref() {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// Проверяет шаблон пути: ведущий `/`, парные скобки, непустые имена параметров.
fn check_template(template: &str) -> Result<(), String> {
    if !template.starts_with('/') {
        return Err("it must start with '/'".to_owned());
    }
    if template.contains("//") {
        return Err("it must not contain an empty segment".to_owned());
    }
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            return Err("a parameter is not closed".to_owned());
        };
        let parameter = &after[..end];
        let name = parameter
            .split_once('=')
            .map_or(parameter, |(name, _)| name);
        if name.is_empty() {
            return Err("a parameter has an empty name".to_owned());
        }
        if name.contains('*') {
            return Err("wildcards in a path parameter are not supported".to_owned());
        }
        rest = &after[end + 1..];
    }
    if rest.contains('}') {
        return Err("a parameter is closed without opening".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_are_checked() {
        assert!(check_template("/v1/items/{id}").is_ok());
        assert!(check_template("/v1/items/{id}:describe").is_ok());
        assert!(check_template("/v1/items/{name=projects/*}").is_ok());
        assert!(check_template("v1/items").is_err());
        assert!(check_template("/v1/items/{id").is_err());
        assert!(check_template("/v1/items/{}").is_err());
        assert!(check_template("/v1//items").is_err());
    }
}
