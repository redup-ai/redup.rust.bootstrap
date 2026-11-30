//! Список значений: элементы через запятую, кавычки защищают разделитель.

use super::cli_value::CliValue;
use super::quoting::split_unquoted;

/// Прочитать список.
///
/// Пустая строка — пустой список. Кавычки вокруг элемента снимает разбор самого значения.
///
/// # Ошибки
///
/// Ошибка разбора элемента с указанием текста элемента.
pub fn parse_list<T: CliValue>(text: &str) -> Result<Vec<T>, String> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    split_unquoted(text, ',')
        .into_iter()
        .map(|token| T::parse(&token).map_err(|error| format!("list item '{token}': {error}")))
        .collect()
}

/// Записать список через запятую.
pub fn format_list<T: CliValue>(items: &[T]) -> String {
    items
        .iter()
        .map(CliValue::format)
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::{format_list, parse_list};

    #[test]
    fn numbers_accept_suffixes() {
        assert_eq!(
            parse_list::<i32>("1k,2M,-3k"),
            Ok(vec![1000, 2_000_000, -3000])
        );
    }

    #[test]
    fn strings_are_split_and_quoted() {
        assert_eq!(
            parse_list::<String>("'hello world',foo"),
            Ok(vec!["hello world".to_owned(), "foo".to_owned()])
        );
        assert_eq!(
            format_list(&["hello world".to_owned(), "foo".to_owned()]),
            "'hello world',foo"
        );
    }

    #[test]
    fn empty_string_is_empty_list() {
        assert_eq!(parse_list::<i32>(""), Ok(Vec::new()));
        assert_eq!(format_list::<i32>(&[]), "");
    }

    #[test]
    fn booleans_and_nullable_items_round_trip() {
        assert_eq!(
            parse_list::<bool>("true,false,1,0"),
            Ok(vec![true, false, true, false])
        );
        assert_eq!(
            parse_list::<Option<i32>>("1,null,3"),
            Ok(vec![Some(1), None, Some(3)])
        );
        assert_eq!(format_list(&[Some(1), None]), "1,null");
    }
}
