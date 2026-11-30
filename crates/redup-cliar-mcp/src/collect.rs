//! Сборка текста результата инструмента из вывода команды и её журнала.

use redup_cliar::Buffer;
use redup_cliar::ansi;
use redup_cliar::logging::Capture;

/// Собрать результат: необязательная первая строка, вывод команды, затем сообщения журнала.
///
/// ANSI-последовательности удаляются: результат читает модель. Пустой результат заменяется
/// `fallback`.
pub(crate) fn collect(
    prefix: Option<&str>,
    output: &Buffer,
    capture: &Capture,
    fallback: Option<&str>,
) -> String {
    let mut text = String::new();
    if let Some(prefix) = prefix
        && !prefix.is_empty()
    {
        text.push_str(prefix);
        text.push('\n');
    }
    let stdout = output.take_string();
    let stdout = stdout.trim_end_matches('\n');
    if !stdout.is_empty() {
        text.push_str(stdout);
        text.push('\n');
    }
    text.push_str(&capture.take());
    let text = ansi::strip(&text);
    let text = text.trim_end_matches('\n');
    if text.is_empty() {
        fallback.unwrap_or_default().to_owned()
    } else {
        text.to_owned()
    }
}
