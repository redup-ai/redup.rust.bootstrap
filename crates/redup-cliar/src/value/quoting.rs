//! Кавычки в значениях: разделение по разделителю вне кавычек и обрамление.

/// Символы, из-за которых строку нужно обрамлять кавычками.
const NEEDS_QUOTES: [char; 2] = [' ', ','];

/// Разделить строку по `separator`, не трогая разделители внутри одинарных или двойных кавычек.
///
/// Кавычки остаются в частях: снятие обрамляющих кавычек делает разбор значения. Незакрытая
/// кавычка считается продолжением до конца строки.
pub fn split_unquoted(text: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in text.chars() {
        match quote {
            Some(delimiter) => {
                current.push(ch);
                if ch == delimiter {
                    quote = None;
                }
            }
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                current.push(ch);
            }
            None if ch == separator => parts.push(std::mem::take(&mut current)),
            None => current.push(ch),
        }
    }
    parts.push(current);
    parts
}

/// Первый индекс символа `needle` вне кавычек; `None`, если его нет.
pub fn find_unquoted(text: &str, needle: char) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in text.char_indices() {
        match quote {
            Some(delimiter) => {
                if ch == delimiter {
                    quote = None;
                }
            }
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch == needle => return Some(index),
            None => {}
        }
    }
    None
}

/// Снять обрамляющие одинарные или двойные кавычки, если они есть.
pub fn dequote(text: &str) -> String {
    let bytes = text.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'\'' && last == b'\'') || (first == b'"' && last == b'"') {
            return text[1..text.len() - 1].to_owned();
        }
    }
    text.to_owned()
}

/// Обрамить строку одинарными кавычками, если она пуста или содержит пробел либо запятую.
pub fn enquote(text: &str) -> String {
    if !text.is_empty() && !text.chars().any(|ch| NEEDS_QUOTES.contains(&ch)) {
        return text.to_owned();
    }
    format!("'{text}'")
}

#[cfg(test)]
mod tests {
    use super::{dequote, enquote, find_unquoted, split_unquoted};

    #[test]
    fn split_respects_quotes() {
        assert_eq!(
            split_unquoted("'hello world',foo", ','),
            vec!["'hello world'".to_owned(), "foo".to_owned()]
        );
        assert_eq!(
            split_unquoted("1='a,b',2=plain", ','),
            vec!["1='a,b'".to_owned(), "2=plain".to_owned()]
        );
    }

    #[test]
    fn find_ignores_quoted_separator() {
        assert_eq!(find_unquoted("1='a=b'", '='), Some(1));
        assert_eq!(find_unquoted("'a=b'", '='), None);
    }

    #[test]
    fn quotes_are_removed_and_added_when_needed() {
        assert_eq!(dequote("'hello world'"), "hello world");
        assert_eq!(dequote("\"hello world\""), "hello world");
        assert_eq!(enquote("hello"), "hello");
        assert_eq!(enquote("hello world"), "'hello world'");
        assert_eq!(enquote("a,b"), "'a,b'");
        assert_eq!(enquote(""), "''");
    }
}
