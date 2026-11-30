//! Словарь значений: пары `ключ=значение` через запятую.
//!
//! Значения могут отсутствовать (`null` или `~`); отсутствующий ключ запрещён. Кавычки защищают
//! запятую и знак равенства внутри ключа или значения.

use std::collections::BTreeMap;

use super::cli_value::CliValue;
use super::quoting::{dequote, find_unquoted, split_unquoted};

/// Прочитать словарь.
///
/// Пустая строка — пустой словарь.
///
/// # Ошибки
///
/// Пара без `=`, пустой или отсутствующий ключ, повтор ключа, ошибка разбора ключа или значения.
pub fn parse_map<K, V>(text: &str) -> Result<BTreeMap<K, V>, String>
where
    K: CliValue + Ord,
    V: CliValue,
{
    if text.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut result = BTreeMap::new();
    for token in split_unquoted(text, ',') {
        let Some(separator) = find_unquoted(&token, '=') else {
            return Err(format!(
                "dictionary entry '{token}' is missing '=' separator"
            ));
        };
        let key_text = dequote(&token[..separator]);
        let value_text = dequote(&token[separator + 1..]);
        if key_text.is_empty() || key_text == "null" || key_text == "~" {
            return Err("null or empty dictionary key is not allowed".to_owned());
        }
        let key =
            K::parse(&key_text).map_err(|error| format!("dictionary key '{key_text}': {error}"))?;
        if result.contains_key(&key) {
            return Err(format!("duplicate dictionary key: '{key_text}'"));
        }
        let value = V::parse(&value_text)
            .map_err(|error| format!("dictionary value for '{key_text}': {error}"))?;
        result.insert(key, value);
    }
    Ok(result)
}

/// Записать словарь парами через запятую.
pub fn format_map<K, V>(map: &BTreeMap<K, V>) -> String
where
    K: CliValue,
    V: CliValue,
{
    map.iter()
        .map(|(key, value)| {
            let key = quote_equals(key.format());
            let value = value.format();
            let value = if find_unquoted(&value, ',').is_some() {
                format!("'{value}'")
            } else {
                value
            };
            format!("{key}={value}")
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Обрамить ключ, если он содержит знак равенства или запятую.
fn quote_equals(key: String) -> String {
    if find_unquoted(&key, '=').is_some() || find_unquoted(&key, ',').is_some() {
        format!("'{key}'")
    } else {
        key
    }
}

#[cfg(test)]
mod tests {
    use super::{format_map, parse_map};

    #[test]
    fn pairs_are_read_in_order() {
        let map = parse_map::<String, i32>("a=1,b=2,c=3").expect("map is valid");
        assert_eq!(map.get("a"), Some(&1));
        assert_eq!(map.get("b"), Some(&2));
        assert_eq!(map.get("c"), Some(&3));
    }

    #[test]
    fn suffixes_and_null_values_work() {
        let map = parse_map::<String, i32>("x=1k,y=2M").expect("map is valid");
        assert_eq!(map.get("x"), Some(&1000));
        assert_eq!(map.get("y"), Some(&2_000_000));
        let map = parse_map::<String, Option<i32>>("key=~").expect("map is valid");
        assert_eq!(map.get("key"), Some(&None));
    }

    #[test]
    fn null_and_duplicate_keys_are_rejected() {
        assert!(parse_map::<String, i32>("null=1").is_err());
        assert!(parse_map::<String, i32>("~=1").is_err());
        assert!(parse_map::<String, i32>("=1").is_err());
        assert!(parse_map::<String, i32>("a=1,a=2").is_err());
        assert!(parse_map::<String, i32>("noequal").is_err());
        assert!(parse_map::<String, i32>("key=null").is_err());
    }

    #[test]
    fn quoted_separators_are_kept() {
        let map = parse_map::<String, String>("1='a,b',2=plain").expect("map is valid");
        assert_eq!(map.get("1"), Some(&"a,b".to_owned()));
        assert_eq!(map.get("2"), Some(&"plain".to_owned()));
        let map = parse_map::<String, String>("1=a=b").expect("map is valid");
        assert_eq!(map.get("1"), Some(&"a=b".to_owned()));
    }

    #[test]
    fn writing_quotes_when_needed() {
        let mut map = std::collections::BTreeMap::new();
        map.insert("1".to_owned(), "hello world".to_owned());
        assert_eq!(format_map(&map), "1='hello world'");
        let mut map = std::collections::BTreeMap::new();
        map.insert("a".to_owned(), Some(1));
        map.insert("b".to_owned(), None);
        assert_eq!(format_map(&map), "a=1,b=null");
    }
}
