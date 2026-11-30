//! Текст с ANSI-последовательностями: удаление, видимая ширина и обрезка.
//!
//! Ширина считается по отображаемым ячейкам терминала: широкие символы занимают две. Сами
//! последовательности в ширину не входят. Обрезка сохраняет последовательности, идущие после
//! места разреза, чтобы не потерять сброс стиля.

use unicode_width::UnicodeWidthChar;

/// Удалить ANSI-последовательности: CSI, OSC и двухсимвольные.
pub fn strip(text: &str) -> String {
    if !text.contains('\u{1b}') {
        return text.to_owned();
    }
    let mut result = String::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            index = skip_sequence(text, index);
            continue;
        }
        let ch = text[index..]
            .chars()
            .next()
            .unwrap_or(char::REPLACEMENT_CHARACTER);
        result.push(ch);
        index += ch.len_utf8();
    }
    result
}

/// Видимая ширина строки в ячейках терминала без учёта ANSI-последовательностей.
pub fn visible_width(text: &str) -> usize {
    let mut width = 0;
    let mut index = 0;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            index = skip_sequence(text, index);
            continue;
        }
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        width += char_width(ch);
        index += ch.len_utf8();
    }
    width
}

/// Обрезать строку до `max_width` видимых ячеек, сохранив все ANSI-последовательности.
///
/// Символ, который не помещается целиком, не разрезается: широкий символ убирается весь.
pub fn truncate_visible(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    let mut result = String::with_capacity(text.len());
    let mut width = 0;
    let mut index = 0;
    let mut cut = false;
    while index < text.len() {
        if text.as_bytes()[index] == 0x1b {
            let end = skip_sequence(text, index);
            result.push_str(&text[index..end]);
            index = end;
            continue;
        }
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        if !cut {
            let cell = char_width(ch);
            if width + cell <= max_width {
                result.push(ch);
                width += cell;
            } else {
                // Первый не поместившийся символ обрывает текст: последующие узкие символы
                // не сдвигаются на его место. Хвостовые ANSI-последовательности сохраняются.
                cut = true;
            }
        }
        index += ch.len_utf8();
    }
    result
}

/// Ширина символа в ячейках терминала; управляющие символы не занимают места.
fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

/// Пропустить последовательность, начинающуюся с ESC в байтовой позиции `start`.
///
/// Возвращает байтовую позицию первого символа после последовательности.
fn skip_sequence(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = start + 1;
    if index >= bytes.len() {
        return index;
    }
    match bytes[index] {
        // CSI: ESC [ параметры ... финальный байт 0x40..=0x7E.
        b'[' => {
            index += 1;
            while index < bytes.len() && !(0x40..=0x7E).contains(&bytes[index]) {
                index += 1;
            }
            if index < bytes.len() {
                index + 1
            } else {
                index
            }
        }
        // OSC: ESC ] ... до BEL или ESC \.
        b']' => {
            index += 1;
            while index < bytes.len() {
                if bytes[index] == 0x07 {
                    return index + 1;
                }
                if bytes[index] == 0x1b && index + 1 < bytes.len() && bytes[index + 1] == b'\\' {
                    return index + 2;
                }
                index += 1;
            }
            index
        }
        // Двухсимвольные последовательности: ESC 7, ESC 8 и т.п.
        _ => {
            let ch = text[index..].chars().next();
            index + ch.map_or(1, char::len_utf8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{strip, truncate_visible, visible_width};

    #[test]
    fn sequences_are_removed_and_not_counted() {
        let text = "\u{1b}[31mкрасный\u{1b}[0m";
        assert_eq!(strip(text), "красный");
        assert_eq!(visible_width(text), 7);
    }

    #[test]
    fn osc_and_two_byte_sequences_are_removed() {
        assert_eq!(strip("\u{1b}]0;title\u{07}text"), "text");
        assert_eq!(strip("\u{1b}7text\u{1b}8"), "text");
    }

    #[test]
    fn truncation_keeps_trailing_sequences() {
        let text = "\u{1b}[32mabcdef\u{1b}[0m";
        assert_eq!(truncate_visible(text, 3), "\u{1b}[32mabc\u{1b}[0m");
    }

    #[test]
    fn wide_character_is_not_split() {
        assert_eq!(truncate_visible("a漢b", 2), "a");
        assert_eq!(truncate_visible("a漢b", 3), "a漢");
    }
}
