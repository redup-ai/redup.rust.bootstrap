//! Политика наката схемы: что модуль делает с базой при старте.

use redup_config::Config;

/// Политика наката схемы (`sql.init`).
///
/// `None` — схему ведут миграции, запущенные отдельно (например, командой `db init` утилиты
/// службы); `Once` — накат один раз при старте; `OnEachReconnect` — накат при каждом
/// восстановлении доступности базы.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub enum SqlInit {
    /// Схему не трогать: база только проверяется зондом.
    None,
    /// Накатить схему один раз, до первого успеха.
    #[default]
    Once,
    /// Накатывать схему при каждом восстановлении доступности базы.
    OnEachReconnect,
}

impl SqlInit {
    /// Запись значения для журнала и сведений о модуле.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Once => "once",
            Self::OnEachReconnect => "onEachReconnect",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SqlInit;

    #[test]
    fn names_follow_the_configuration_spelling() {
        assert_eq!(SqlInit::None.as_str(), "none");
        assert_eq!(SqlInit::Once.as_str(), "once");
        assert_eq!(SqlInit::OnEachReconnect.as_str(), "onEachReconnect");
        assert_eq!(SqlInit::default(), SqlInit::Once);
    }
}
