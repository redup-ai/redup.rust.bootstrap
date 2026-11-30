//! Ошибки подключения и наката схемы.

use std::fmt;
use std::time::Duration;

use redup_bootstrap::MetricError;

/// Ошибка настройки PostgreSQL: подключение, блокировка, схема или миграция.
#[derive(Debug)]
pub enum SqlError {
    /// Инструменты метрик не созданы: нарушены правила имён.
    Metrics(MetricError),
    /// Соединение с базой службы не установлено.
    Connect(sqlx::Error),
    /// Advisory-лок наката не получен.
    Lock(sqlx::Error),
    /// Схема или `search_path` не подготовлены.
    Schema(sqlx::Error),
    /// Миграция не выполнена или реестр применённых миграций несовместим с набором.
    Migration(sqlx::migrate::MigrateError),
    /// Набор миграций не прочитан из каталога.
    Source(sqlx::migrate::MigrateError),
    /// Прогон наката не уложился в предел `initTimeout`.
    Timeout(Duration),
    /// Накат отменён вызывающей стороной.
    Cancelled,
}

impl fmt::Display for SqlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Metrics(error) => {
                write!(formatter, "the SQL metrics are not created: {error}")
            }
            Self::Connect(error) => write!(formatter, "the database connection failed: {error}"),
            Self::Lock(error) => {
                write!(
                    formatter,
                    "the migration advisory lock is not acquired: {error}"
                )
            }
            Self::Schema(error) => write!(formatter, "the schema is not prepared: {error}"),
            Self::Migration(error) => write!(formatter, "the schema migration failed: {error}"),
            Self::Source(error) => write!(formatter, "the migrations are not loaded: {error}"),
            Self::Timeout(limit) => write!(
                formatter,
                "the schema initialization exceeded initTimeout {limit:?}"
            ),
            Self::Cancelled => formatter.write_str("the schema initialization is cancelled"),
        }
    }
}

impl std::error::Error for SqlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Metrics(error) => Some(error),
            Self::Connect(error) | Self::Lock(error) | Self::Schema(error) => Some(error),
            Self::Migration(error) | Self::Source(error) => Some(error),
            Self::Timeout(_) | Self::Cancelled => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::SqlError;

    #[test]
    fn messages_name_the_stage() {
        assert_eq!(
            SqlError::Timeout(Duration::from_secs(10)).to_string(),
            "the schema initialization exceeded initTimeout 10s"
        );
        assert_eq!(
            SqlError::Cancelled.to_string(),
            "the schema initialization is cancelled"
        );
    }
}
