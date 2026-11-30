//! Кейсинг имён: команды и аргументы в терминале — kebab-case, значения перечислений и
//! свойства схемы MCP — camelCase.

use heck::{ToKebabCase, ToLowerCamelCase, ToPascalCase, ToSnakeCase};

/// Записать имя в `PascalCase`.
pub fn to_pascal_case(text: &str) -> String {
    text.to_pascal_case()
}

/// Записать имя в `camelCase`.
pub fn to_camel_case(text: &str) -> String {
    text.to_lower_camel_case()
}

/// Записать имя в `snake_case`.
pub fn to_snake_case(text: &str) -> String {
    text.to_snake_case()
}

/// Записать имя в `kebab-case`.
pub fn to_kebab_case(text: &str) -> String {
    text.to_kebab_case()
}

/// Записано ли имя в `PascalCase` без изменений.
pub fn is_pascal_case(text: &str) -> bool {
    to_pascal_case(text) == text
}

/// Ключ сравнения имён без учёта регистра и разделителей.
///
/// `value-1`, `VALUE_1` и `Value1` дают один ключ. Используется разбором перечислений.
pub fn ignored_separators(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '-' | '_' | ' ' | '\t'))
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ignored_separators, is_pascal_case, to_camel_case, to_kebab_case, to_pascal_case,
        to_snake_case,
    };

    #[test]
    fn names_are_written_in_the_required_case() {
        assert_eq!(to_kebab_case("MyCommand"), "my-command");
        assert_eq!(to_snake_case("MyCommand"), "my_command");
        assert_eq!(to_camel_case("my-command"), "myCommand");
        assert_eq!(to_pascal_case("my-command"), "MyCommand");
        assert!(is_pascal_case("MyCommand"));
        assert!(!is_pascal_case("my-command"));
    }

    #[test]
    fn enum_values_ignore_case_and_separators() {
        assert_eq!(ignored_separators("value-1"), "value1");
        assert_eq!(ignored_separators("VALUE_1"), "value1");
        assert_eq!(ignored_separators("Value1"), "value1");
    }
}
