//! Единица измерения метрики.

/// Единица измерения метрики. Задаёт суффикс имени (`_seconds`, `_bytes`, `_ratio`) и сетку
/// корзин гистограммы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Число предметов или событий: суффикса у имени нет.
    Count,
    /// Время в секундах.
    Seconds,
    /// Объём данных в байтах.
    Bytes,
    /// Доля или отношение: от нуля до единицы или безразмерное отношение.
    Ratio,
}

impl Unit {
    /// Суффикс, который единица добавляет к имени метрики.
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Count => "",
            Self::Seconds => "_seconds",
            Self::Bytes => "_bytes",
            Self::Ratio => "_ratio",
        }
    }
}
