//! Кавычки для имён в SQL.

/// Имя в двойных кавычках: внутренние кавычки удваиваются.
///
/// Значения приходят из конфигурации и кода службы, а не из запросов, но подстановка в SQL
/// всегда идёт через эту функцию — так имя схемы или базы не может разорвать инструкцию.
pub(crate) fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn quotes_and_doubles_inner_quotes() {
        assert_eq!(quote("public"), "\"public\"");
        assert_eq!(quote("my schema"), "\"my schema\"");
        assert_eq!(quote("a\"b"), "\"a\"\"b\"");
    }
}
