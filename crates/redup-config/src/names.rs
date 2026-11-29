//! Имена полей: сопоставление с ключами источника и подсказка похожих.

use crate::path::Path;
use crate::problems::Problems;
use crate::raw::RawKey;

/// Сколько похожих имён называется в проблеме.
const MAX_SIMILAR: usize = 3;

/// Отвечает, похожи ли имена: правок не больше четверти длины длиннейшего, но не меньше одной.
fn alike(key: &str, name: &str, distance: usize) -> bool {
    let longest = key.chars().count().max(name.chars().count());
    distance * 4 <= longest.max(4)
}

/// Клетка таблицы вне строк бесконечно далека — в минимум не попадает.
const FAR: usize = usize::MAX / 2;

/// Ищет поле по ключу источника. Регистр первой буквы не важен: `Host` и `host` — одно поле.
pub fn field_of(key: &str, names: &[&str]) -> Option<usize> {
    names.iter().position(|name| same_name(key, name))
}

/// Нормальная форма имени значения: нижний регистр без разделителей `_`, `-` и пробелов.
/// Так имя варианта или флага сравнивается при чтении и при поиске в описании поля.
pub(crate) fn folded(text: &str) -> String {
    text.chars()
        .filter(|character| !matches!(character, '_' | '-' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Имя в lowerCamelCase: слова, разделённые подчёркиваниями, пишутся слитно, каждое после
/// первого — с большой буквы: `drain_timeout` даёт `drainTimeout`, `GroupMap` — `groupMap`.
pub(crate) fn lower_camel(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    let mut first = true;
    for word in name.split('_') {
        let mut letters = word.chars();
        if let Some(head) = letters.next() {
            key.push(if first {
                head.to_ascii_lowercase()
            } else {
                head.to_ascii_uppercase()
            });
            first = false;
        }
        key.push_str(letters.as_str());
    }
    key
}

/// Записывает проблему об имени, которого нет среди полей раздела `names`.
pub fn unknown_name(problems: &mut Problems, key: &RawKey, path: &Path, names: &[&str]) {
    let similar = similar_names(key.text(), names);
    problems.unknown_name(key.mark(), path.clone(), key.text(), similar);
}

/// Отвечает, называют ли ключ и поле одно и то же: различаться может разве что регистр первой буквы.
pub(crate) fn same_name(key: &str, name: &str) -> bool {
    let (key_head, key_tail) = key.split_at(first_width(key));
    let (name_head, name_tail) = name.split_at(first_width(name));
    key_head.eq_ignore_ascii_case(name_head) && key_tail == name_tail
}

/// Длина первой буквы в байтах.
fn first_width(text: &str) -> usize {
    text.chars().next().map_or(0, char::len_utf8)
}

/// Похожие имена: не дальше четверти длины имени, ближние первыми, не больше [`MAX_SIMILAR`].
pub(crate) fn similar_names(key: &str, names: &[&str]) -> Vec<String> {
    let mut found: Vec<(usize, &str)> = names
        .iter()
        .map(|name| (distance(key, name), *name))
        .filter(|(distance, name)| alike(key, name, *distance))
        .collect();
    found.sort();
    found
        .into_iter()
        .take(MAX_SIMILAR)
        .map(|(_, name)| name.to_owned())
        .collect()
}

/// Расстояние Дамерау — Левенштейна: сколько нужно вставок, удалений, замен и перестановок соседних
/// букв, чтобы из одного имени получилось другое. Регистр не важен.
fn distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right
        .chars()
        .map(|character| character.to_ascii_lowercase())
        .collect();
    // Три соседние строки таблицы. Над первой строкой — строка для пустого начала левого слова.
    let mut two_rows_up: Vec<usize> = Vec::new();
    let mut row_above: Vec<usize> = (0..=right.len()).collect();
    let mut left_read: Vec<char> = Vec::new();
    for left_char in left.chars().map(|character| character.to_ascii_lowercase()) {
        let mut row = vec![left_read.len() + 1];
        for (column, right_char) in right.iter().enumerate() {
            let cost = usize::from(left_char != *right_char);
            let replaced = cell(&row_above, column) + cost;
            let deleted = cell(&row_above, column + 1) + 1;
            let inserted = cell(&row, column) + 1;
            let mut best = replaced.min(deleted).min(inserted);
            // Перестановка соседних букв: прочитанные буквы идут в обратном порядке.
            let swapped = column > 0
                && left_read.last() == Some(right_char)
                && right.get(column - 1) == Some(&left_char);
            if swapped {
                best = best.min(cell(&two_rows_up, column - 1) + 1);
            }
            row.push(best);
        }
        two_rows_up = row_above;
        row_above = row;
        left_read.push(left_char);
    }
    cell(&row_above, right.len())
}

/// Клетка строки таблицы; вне строки — [`FAR`].
fn cell(row: &[usize], column: usize) -> usize {
    row.get(column).copied().unwrap_or(FAR)
}

#[cfg(test)]
mod tests {
    use super::{distance, field_of, folded, lower_camel, same_name, similar_names};

    #[test]
    fn value_name_folds_case_and_separators() {
        assert_eq!(folded("GroupMap"), "groupmap");
        assert_eq!(folded("GROUP-MAP"), "groupmap");
        assert_eq!(folded(" group_map "), "groupmap");
        assert_eq!(folded(""), "");
        assert_eq!(folded("DocDic"), folded("docdic"));
    }

    #[test]
    fn lower_camel_joins_words_with_capitals() {
        let cases = [
            ("GroupMap", "groupMap"),
            ("drain_timeout", "drainTimeout"),
            ("doc", "doc"),
            ("DOC_META", "dOCMETA"),
            ("a__b", "aB"),
            ("", ""),
        ];
        for (name, key) in cases {
            assert_eq!(lower_camel(name), key, "name {name:?}");
        }
    }

    #[test]
    fn distance_counts_insertions_deletions_replacements_and_swaps() {
        let cases = [
            ("", "", 0),
            ("abc", "abc", 0),
            ("abc", "", 3),
            ("", "abcd", 4),
            ("abc", "abd", 1),
            ("abcd", "acbd", 1),
            ("ca", "abc", 3),
            ("kitten", "sitting", 3),
            ("DrainTimeout", "drain_timeout", 1),
            ("drainTiemout", "drainTimeout", 1),
            ("Host", "host", 0),
        ];
        for (left, right, expected) in cases {
            assert_eq!(distance(left, right), expected, "{left:?} → {right:?}");
            assert_eq!(distance(right, left), expected, "{right:?} → {left:?}");
        }
    }

    #[test]
    fn field_matches_by_first_letter_case_insensitively() {
        let names = ["host", "port"];
        assert_eq!(field_of("host", &names), Some(0));
        assert_eq!(field_of("Host", &names), Some(0));
        assert_eq!(field_of("PORT", &names), None);
        assert_eq!(field_of("hostname", &names), None);
        assert!(same_name("", ""));
        assert!(!same_name("a", ""));
    }

    #[test]
    fn similar_names_are_nearest_first_and_limited() {
        let names = ["drainTimeout", "connectTimeout", "idleTimeout", "host"];
        assert_eq!(similar_names("drainTimout", &names), ["drainTimeout"]);
        assert_eq!(similar_names("idleTimeOut", &names), ["idleTimeout"]);
        assert_eq!(similar_names("zzz", &names), Vec::<String>::new());

        let near = ["ab", "ac", "ad", "ae"];
        assert_eq!(similar_names("aa", &near), ["ab", "ac", "ad"]);

        // Короткое имя с двумя правками — уже другое имя.
        assert_eq!(similar_names("PoRt", &["port", "host"]), ["port"]);
        assert_eq!(
            similar_names(
                "transaction_rollback_timeout",
                &["transactionRollbackTimeout", "port"]
            ),
            ["transactionRollbackTimeout"]
        );
        assert_eq!(
            similar_names("totallyunrelated", &["port", "host", "nested"]),
            Vec::<String>::new()
        );
    }
}
