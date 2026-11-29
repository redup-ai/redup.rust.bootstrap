//! Конфигурация в сведениях инстанса.

/// Прочитанная конфигурация: имя, состояние с уже скрытыми секретами и предупреждения.
#[derive(Debug, Clone)]
pub(crate) struct ConfigRecord {
    /// Имя конфигурации: ключ её секции с большой первой буквы.
    pub(crate) name: String,
    /// Состояние конфигурации: текст со значениями, секреты скрыты.
    pub(crate) text: String,
    /// Предупреждения, выданные при чтении.
    pub(crate) warnings: Vec<String>,
}

impl ConfigRecord {
    /// Запись по прочитанному значению.
    pub(crate) fn new(
        name: &str,
        text: String,
        warnings: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            text,
            warnings: warnings.into_iter().collect(),
        }
    }
}
