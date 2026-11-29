//! Экранирование текста и кодирование имён в адресах.

/// Экранирует текст для вставки в HTML-разметку.
///
/// Служебные символы разметки заменяются так, чтобы текст остался текстом
/// и в содержимом элементов, и в значениях атрибутов.
pub(super) fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Кодирует имя как сегмент пути адреса.
///
/// Буквы, цифры и символы `-`, `.`, `_`, `~` остаются без изменений, пробел
/// даёт `%20`, остальные символы заменяются на `%XX` по байтам UTF-8.
pub(super) fn encode_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push('%');
                out.push(hex_digit(other >> 4));
                out.push(hex_digit(other & 0x0F));
            }
        }
    }
    out
}

/// Символ шестнадцатеричной цифры.
fn hex_digit(value: u8) -> char {
    match value {
        0..=9 => char::from(b'0' + value),
        10..=15 => char::from(b'A' + value - 10),
        // Значения вне 0..=15 невозможны: на входе полубайты одного байта.
        _ => '0',
    }
}
