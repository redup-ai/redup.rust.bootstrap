//! Описание схемы службы: набор миграций и ключ блокировки наката.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use sqlx::migrate::Migrator;

use crate::error::SqlError;

/// Ключ транзакционного advisory-лока наката по умолчанию («RDSQ»).
///
/// Одна константа на все службы безопасна: у каждой службы своя база, а пространство ключей
/// advisory-локов принадлежит базе. Другой ключ задаётся [`SqlSetup::lock_key`].
pub const DEFAULT_LOCK_KEY: i64 = 0x5244_5351_0001;

/// Описание схемы службы — то, что принадлежит коду, а не конфигурации.
///
/// Набор миграций задаётся встроенным [`Migrator`] (обычно `sqlx::migrate!`) или каталогом.
/// Пустой набор допустим: модуль тогда только проверяет подключение и создаёт базу.
///
/// ```ignore
/// use redup_bootstrap_sql::SqlSetup;
///
/// static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
/// let setup = SqlSetup::new().migrations(&MIGRATOR);
/// ```
#[derive(Clone, Default)]
pub struct SqlSetup {
    migrations: Option<Migrations>,
    lock_key: Option<i64>,
}

/// Источник миграций: встроенный или разделяемый.
#[derive(Clone)]
enum Migrations {
    /// Встроенный в службу набор со статическим временем жизни.
    Static(&'static Migrator),
    /// Набор, прочитанный при запуске.
    Shared(Arc<Migrator>),
}

impl Migrations {
    fn get(&self) -> &Migrator {
        match self {
            Self::Static(migrator) => migrator,
            Self::Shared(migrator) => migrator,
        }
    }
}

impl SqlSetup {
    /// Описание без миграций: накат ограничен созданием базы и схемы.
    pub fn new() -> Self {
        Self::default()
    }

    /// Встроенный набор миграций службы.
    ///
    /// Обычно вызывается со статическим `Migrator` из `sqlx::migrate!`:
    ///
    /// ```ignore
    /// static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
    /// builder.add::<SqlModule>(SqlSetup::new().migrations(&MIGRATOR)).await?;
    /// ```
    pub fn migrations(mut self, migrator: &'static Migrator) -> Self {
        self.migrations = Some(Migrations::Static(migrator));
        self
    }

    /// Набор миграций, прочитанный при запуске.
    pub fn shared_migrations(mut self, migrator: Arc<Migrator>) -> Self {
        self.migrations = Some(Migrations::Shared(migrator));
        self
    }

    /// Прочитать набор миграций из каталога и запомнить его.
    ///
    /// # Ошибки
    ///
    /// [`SqlError::Source`] — каталог не прочитан или имена файлов не разобраны.
    pub async fn from_directory(path: impl AsRef<Path>) -> Result<Self, SqlError> {
        let migrator = Migrator::new(path.as_ref())
            .await
            .map_err(SqlError::Source)?;
        Ok(Self::new().shared_migrations(Arc::new(migrator)))
    }

    /// Ключ advisory-лока наката.
    pub fn lock_key(mut self, key: i64) -> Self {
        self.lock_key = Some(key);
        self
    }

    /// Действующий ключ блокировки.
    pub(crate) fn lock_key_value(&self) -> i64 {
        self.lock_key.unwrap_or(DEFAULT_LOCK_KEY)
    }

    /// Набор миграций, если задан.
    pub(crate) fn migrator(&self) -> Option<&Migrator> {
        self.migrations.as_ref().map(Migrations::get)
    }

    /// Число миграций в наборе.
    pub fn migration_count(&self) -> usize {
        self.migrator()
            .map_or(0, |migrator| migrator.iter().count())
    }
}

impl fmt::Debug for SqlSetup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SqlSetup")
            .field("migrations", &self.migration_count())
            .field("lock_key", &self.lock_key_value())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_LOCK_KEY, SqlSetup};

    #[test]
    fn default_lock_key_is_rdsq() {
        assert_eq!(SqlSetup::new().lock_key_value(), DEFAULT_LOCK_KEY);
        assert_eq!(SqlSetup::new().lock_key(42).lock_key_value(), 42);
    }

    #[test]
    fn an_empty_setup_has_no_migrations() {
        let setup = SqlSetup::new();
        assert_eq!(setup.migration_count(), 0);
        assert!(setup.migrator().is_none());
    }
}
