//! Управляющие последовательности терминала.

/// Сбросить все установки.
pub(crate) const RESET_ALL: &str = "\u{1b}[0m";
/// Очистить строку от курсора до конца.
pub(crate) const CLEAR_LINE: &str = "\u{1b}[K";
/// Скрыть курсор.
pub(crate) const HIDE_CURSOR: &str = "\u{1b}[?25l";
/// Показать курсор.
pub(crate) const SHOW_CURSOR: &str = "\u{1b}[?25h";
/// Сбросить область прокрутки на весь экран.
pub(crate) const RESET_SCROLL_REGION: &str = "\u{1b}[r";
/// Сохранить позицию курсора.
pub(crate) const SAVE_CURSOR: &str = "\u{1b}7";
/// Восстановить позицию курсора.
pub(crate) const RESTORE_CURSOR: &str = "\u{1b}8";

/// Установить область прокрутки `[top..bottom]` (нумерация с единицы).
pub(crate) fn scroll_region(top: u16, bottom: u16) -> String {
    format!("\u{1b}[{top};{bottom}r")
}

/// Переместить курсор в позицию `(line, column)`, нумерация с единицы.
pub(crate) fn cursor(line: u16, column: u16) -> String {
    format!("\u{1b}[{line};{column}H")
}
