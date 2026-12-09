//! Имена Rust из имён proto — по тем же правилам, что применяет prost.
//!
//! prost переводит имена через `heck` и экранирует ключевые слова Rust. Генератор обязан
//! повторить это, иначе сгенерированные пути к типам не совпадут с тем, что написал prost.

use heck::{ToSnakeCase, ToUpperCamelCase};

/// Экранирует идентификатор Rust: ключевое слово — `r#`, цифра в начале — `_`.
pub(crate) fn sanitize(identifier: &str) -> String {
    match identifier {
        "as" | "break" | "const" | "continue" | "else" | "enum" | "false" | "fn" | "for" | "if"
        | "impl" | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut" | "pub" | "ref"
        | "return" | "static" | "struct" | "trait" | "true" | "type" | "unsafe" | "use"
        | "where" | "while" | "dyn" | "abstract" | "become" | "box" | "do" | "final" | "macro"
        | "override" | "priv" | "typeof" | "unsized" | "virtual" | "yield" | "async" | "await"
        | "try" | "gen" => format!("r#{identifier}"),
        "_" | "super" | "self" | "Self" | "extern" | "crate" => format!("{identifier}_"),
        value if value.starts_with(|character: char| character.is_numeric()) => {
            format!("_{identifier}")
        }
        _ => identifier.to_owned(),
    }
}

/// Имя в `snake_case`, как у полей и модулей prost.
pub(crate) fn snake(name: &str) -> String {
    sanitize(&name.to_snake_case())
}

/// Имя в `UpperCamelCase`, как у типов prost.
pub(crate) fn upper_camel(name: &str) -> String {
    sanitize(&name.to_upper_camel_case())
}

/// Компоненты пакета как имена модулей Rust.
pub(crate) fn package_modules(package: &str) -> Vec<String> {
    package
        .split('.')
        .filter(|part| !part.is_empty())
        .map(sanitize)
        .collect()
}

/// Путь к модулю пакета без `self::`: `redup::bootstrap::v1`.
pub(crate) fn package_path(package: &str) -> String {
    package_modules(package).join("::")
}

/// Имя модуля службы tonic: `Trial` → `trial_server`.
pub(crate) fn service_module(service: &str) -> String {
    format!("{}_server", snake(service))
}

/// Имя модуля клиента tonic: `Trial` → `trial_client`.
pub(crate) fn client_module(service: &str) -> String {
    format!("{}_client", snake(service))
}

/// Полный путь метода gRPC.
pub(crate) fn method_path(package: &str, service: &str, method: &str) -> String {
    format!("/{package}.{service}/{method}")
}

#[cfg(test)]
mod tests {
    use super::{client_module, package_modules, sanitize, service_module, snake, upper_camel};

    #[test]
    fn sanitizes_keywords_and_leading_digits() {
        assert_eq!(sanitize("type"), "r#type");
        assert_eq!(sanitize("crate"), "crate_");
        assert_eq!(sanitize("2fa"), "_2fa");
        assert_eq!(sanitize("Field"), "Field");
    }

    #[test]
    fn converts_cases_like_prost() {
        assert_eq!(snake("FooBarBAZ"), "foo_bar_baz");
        assert_eq!(snake("XMLHttpRequest"), "xml_http_request");
        assert_eq!(snake("DocId"), "doc_id");
        assert_eq!(snake("PartHashes"), "part_hashes");
        assert_eq!(upper_camel("http2_enabled"), "Http2Enabled");
        assert_eq!(service_module("Health"), "health_server");
        assert_eq!(client_module("Health"), "health_client");
    }

    #[test]
    fn splits_package_into_modules() {
        assert_eq!(
            package_modules("redup.bootstrap.v1"),
            ["redup", "bootstrap", "v1"]
        );
    }
}
