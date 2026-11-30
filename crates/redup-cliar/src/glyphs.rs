//! Глифы состояний для футера, лент прогресса и графов работ.
//!
//! Все глифы — поля структуры: набор можно заменить целиком ([`StatusGlyphs::ascii`]) или
//! поправить отдельные знаки через обновление структуры. Подобраны символы одинарной ширины без
//! emoji-представления — безопасные для моноширинного футера.

/// Набор глифов состояний.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusGlyphs {
    /// Ожидает запуска.
    pub pending: &'static str,
    /// Выполняется.
    pub running: &'static str,
    /// Успешно завершено.
    pub success: &'static str,
    /// Завершено с ошибкой.
    pub failed: &'static str,
    /// Пропущено.
    pub skipped: &'static str,
    /// Отменено.
    pub cancelled: &'static str,
    /// Приостановлено.
    pub paused: &'static str,
    /// Заблокировано или ожидает зависимость.
    pub blocked: &'static str,
    /// В очереди.
    pub queued: &'static str,
    /// Успех с предупреждениями.
    pub warning: &'static str,
    /// Повтор.
    pub retry: &'static str,
    /// Прервано по таймауту.
    pub timeout: &'static str,
    /// Выполнено частично.
    pub partial: &'static str,
    /// Выгрузка.
    pub upload: &'static str,
    /// Загрузка.
    pub download: &'static str,
    /// Убито принудительно.
    pub killed: &'static str,
    /// Взято из кэша.
    pub cached: &'static str,
    /// Актуально, работа не требуется.
    pub up_to_date: &'static str,
    /// Запланировано на время.
    pub scheduled: &'static str,
    /// Откат.
    pub rollback: &'static str,
    /// Ожидает ручного подтверждения.
    pub manual_approval: &'static str,
    /// Состояние неизвестно или связь потеряна.
    pub unknown: &'static str,
    /// Синхронизация или двунаправленный обмен.
    pub sync: &'static str,
    /// Заблокировано ресурсом или правами.
    pub locked: &'static str,
    /// Критическая проблема.
    pub critical: &'static str,
    /// Веха или контрольная точка.
    pub milestone: &'static str,
    /// Соединитель графа: вертикальное ребро.
    pub edge_vertical: &'static str,
    /// Соединитель графа: ветвление.
    pub edge_branch: &'static str,
    /// Соединитель графа: горизонтальное ребро.
    pub edge_horizontal: &'static str,
    /// Соединитель графа: направление или зависимость.
    pub edge_arrow: &'static str,
    /// Ряд прогресса одного элемента от пустого к заполненному.
    pub progress_steps: &'static [&'static str],
}

impl StatusGlyphs {
    /// Юникодный набор — умолчание.
    pub const fn unicode() -> Self {
        Self {
            pending: "·",
            running: "▶",
            success: "✓",
            failed: "✗",
            skipped: "↷",
            cancelled: "⊘",
            paused: "‖",
            blocked: "◌",
            queued: "≡",
            warning: "△",
            retry: "↻",
            timeout: "⧗",
            partial: "◐",
            upload: "↑",
            download: "↓",
            killed: "†",
            cached: "⊙",
            up_to_date: "≈",
            scheduled: "⧖",
            rollback: "↶",
            manual_approval: "⁈",
            unknown: "¿",
            sync: "⇄",
            locked: "⊠",
            critical: "▲",
            milestone: "◆",
            edge_vertical: "│",
            edge_branch: "├",
            edge_horizontal: "─",
            edge_arrow: "→",
            progress_steps: &["○", "◔", "◑", "◕", "●"],
        }
    }

    /// ASCII-набор для бедных терминалов.
    pub const fn ascii() -> Self {
        Self {
            pending: ".",
            running: ">",
            success: "+",
            failed: "x",
            skipped: "~",
            cancelled: "-",
            paused: "=",
            blocked: "o",
            queued: ":",
            warning: "!",
            retry: "r",
            timeout: "t",
            partial: "%",
            upload: "^",
            download: "v",
            killed: "k",
            cached: "c",
            up_to_date: "u",
            scheduled: "s",
            rollback: "<",
            manual_approval: "m",
            unknown: "?",
            sync: "w",
            locked: "#",
            critical: "A",
            milestone: "*",
            edge_vertical: "|",
            edge_branch: "+",
            edge_horizontal: "-",
            edge_arrow: ">",
            progress_steps: &[".", ":", "o", "O", "@"],
        }
    }

    /// Глиф прогресса по доле `[0..1]`: 0 — первый кадр ряда, 1 — последний.
    ///
    /// Значения вне диапазона обрезаются. Пустой ряд даёт пустую строку.
    pub fn progress(&self, fraction: f64) -> &'static str {
        if self.progress_steps.is_empty() {
            return "";
        }
        let fraction = fraction.clamp(0.0, 1.0);
        let last = self.progress_steps.len() - 1;
        // Середина между кадрами выбирает следующий, как округление до ближайшего.
        let index = (fraction * last as f64).round_ties_even() as usize;
        self.progress_steps[index.min(last)]
    }
}

impl Default for StatusGlyphs {
    fn default() -> Self {
        Self::unicode()
    }
}

#[cfg(test)]
mod tests {
    use super::StatusGlyphs;

    #[test]
    fn progress_rows_choose_edge_frames() {
        let glyphs = StatusGlyphs::unicode();
        assert_eq!(glyphs.progress(0.0), "○");
        assert_eq!(glyphs.progress(1.0), "●");
        assert_eq!(glyphs.progress(0.25), "◔");
        assert_eq!(glyphs.progress(2.0), "●");
        assert_eq!(glyphs.progress(-1.0), "○");
    }

    #[test]
    fn ascii_set_differs_in_known_places() {
        assert_eq!(StatusGlyphs::ascii().success, "+");
        assert_eq!(StatusGlyphs::unicode().success, "✓");
    }
}
