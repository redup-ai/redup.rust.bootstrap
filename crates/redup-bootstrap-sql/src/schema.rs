//! Единственный путь наката схемы: создание базы, лок, миграции.

use std::sync::Arc;

use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection};
use tokio_util::sync::CancellationToken;

use crate::config::SqlConfig;
use crate::error::SqlError;
use crate::identifier::quote;
use crate::setup::SqlSetup;
use crate::sqlstate;

/// Результат наката.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Applied {
    migrations: u64,
}

impl Applied {
    fn new(migrations: u64) -> Self {
        Self { migrations }
    }

    /// Сколько миграций применено этим прогоном.
    pub fn migrations(self) -> u64 {
        self.migrations
    }
}

/// Накат схемы службы.
///
/// Это единственный путь наката: и инициализация зависимости модуля, и команда ручного наката
/// утилиты службы (например, `db init`) вызывают [`SqlSchema::apply`]. Прогон ограничен
/// `initTimeout`; каждая инструкция — `scriptTimeout`; на время наката берётся advisory-лок,
/// поэтому параллельные реплики не накатывают одну и ту же миграцию дважды.
pub struct SqlSchema;

impl SqlSchema {
    /// Создать базу при необходимости, накатить миграции и вернуть их число.
    ///
    /// # Ошибки
    ///
    /// [`SqlError`]: подключение, лок, схема, миграция, предел времени или отмена.
    pub fn apply(
        config: &SqlConfig,
        setup: &SqlSetup,
        token: &CancellationToken,
    ) -> impl std::future::Future<Output = Result<Applied, SqlError>> + Send + use<> {
        let config = Arc::new(config.clone());
        let setup = Arc::new(setup.clone());
        let token = token.clone();
        async move { apply_owned(config, setup, token).await }
    }
}

/// Накат по разделяемым значениям: так его зовёт инициализация зависимости.
pub(crate) async fn apply_owned(
    config: Arc<SqlConfig>,
    setup: Arc<SqlSetup>,
    token: CancellationToken,
) -> Result<Applied, SqlError> {
    let limit = config.init_timeout();
    let run = apply_inner(Arc::clone(&config), Arc::clone(&setup));
    tokio::select! {
        biased;
        _ = token.clone().cancelled_owned() => Err(SqlError::Cancelled),
        result = tokio::time::timeout(limit, run) => match result {
            Ok(result) => result,
            Err(_) => Err(SqlError::Timeout(limit)),
        },
    }
}

/// Прогон наката под общим пределом времени.
async fn apply_inner(config: Arc<SqlConfig>, setup: Arc<SqlSetup>) -> Result<Applied, SqlError> {
    if config.ensure_database() {
        ensure_database(Arc::clone(&config)).await;
    }

    let options = config.connection_options(
        config.database(),
        config.script_timeout(),
        "redup-bootstrap-migrate",
    );
    let mut connection = PgConnection::connect_with(&options)
        .await
        .map_err(SqlError::Connect)?;

    let lock_key = setup.lock_key_value();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(lock_key)
        .execute(&mut connection)
        .await
        .map_err(SqlError::Lock)?;

    let outcome = migrate_locked(&mut connection, config, setup).await;

    if let Err(error) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock_key)
        .execute(&mut connection)
        .await
    {
        // Соединение закрывается следом и снимает сессионный лок сам; накат уже завершён.
        tracing::warn!(error = %error, "the migration advisory lock is not released explicitly");
    }
    outcome
}

/// Подготовить схему и накатить миграции под взятым локом.
async fn migrate_locked(
    connection: &mut PgConnection,
    config: Arc<SqlConfig>,
    setup: Arc<SqlSetup>,
) -> Result<Applied, SqlError> {
    if let Some(schema) = config.schema() {
        let schema = quote(schema);
        let create = format!("CREATE SCHEMA IF NOT EXISTS {schema}");
        sqlx::raw_sql(AssertSqlSafe(create))
            .execute(&mut *connection)
            .await
            .map_err(SqlError::Schema)?;
        let search_path = format!("SET search_path TO {schema}, public");
        sqlx::raw_sql(AssertSqlSafe(search_path))
            .execute(&mut *connection)
            .await
            .map_err(SqlError::Schema)?;
    }

    let Some(source) = setup
        .migrator()
        .filter(|migrator| migrator.iter().next().is_some())
    else {
        return Ok(Applied::default());
    };

    let mut migrator = Migrator::with_migrations(source.migrations.to_vec());
    migrator.set_locking(false);
    if let Some(schema) = config.schema() {
        migrator.dangerous_set_table_name(format!(
            "{}.{}",
            quote(schema),
            quote("_sqlx_migrations")
        ));
    }

    let table = migration_table(config.schema());
    let before = count_migrations(&mut *connection, &table).await;
    migrator
        .run_direct(None, &mut *connection, false)
        .await
        .map_err(SqlError::Migration)?;
    let after = count_migrations(&mut *connection, &table).await;
    Ok(Applied::new(after.saturating_sub(before)))
}

/// Создать базу службы через административную базу.
///
/// Любая неудача шага — предупреждение и пропуск: за pgbouncer административная база бывает
/// недоступна, а отсутствие базы проявится на следующем шаге. Отмена и предел прогона действуют
/// снаружи и обрывают шаг вместе со всем накатом.
async fn ensure_database(config: Arc<SqlConfig>) {
    let result = async {
        let options = config.connection_options(
            config.maintenance_database(),
            config.init_timeout(),
            "redup-bootstrap-create",
        );
        let mut connection = PgConnection::connect_with(&options).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_database WHERE datname = $1)",
        )
        .bind(config.database())
        .fetch_one(&mut connection)
        .await?;
        if exists {
            return Ok::<(), sqlx::Error>(());
        }
        let create = format!(
            "CREATE DATABASE {} ENCODING 'UTF8'",
            quote(config.database())
        );
        match sqlx::raw_sql(AssertSqlSafe(create))
            .execute(&mut connection)
            .await
        {
            Ok(_) => {
                tracing::info!(database = config.database(), "database is created");
                Ok(())
            }
            Err(error) if sqlstate::is_duplicate_database(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }
    .await;

    if let Err(error) = result {
        tracing::warn!(
            database = config.database(),
            maintenance = config.maintenance_database(),
            error = %error,
            "database check is skipped: the maintenance database is unavailable"
        );
    }
}

/// Имя таблицы применённых миграций для схемы `schema`.
fn migration_table(schema: Option<&str>) -> String {
    match schema {
        Some(schema) => format!("{}.{}", quote(schema), quote("_sqlx_migrations")),
        None => quote("_sqlx_migrations"),
    }
}

/// Число записей в таблице применённых миграций; нет таблицы — ноль.
async fn count_migrations(connection: &mut PgConnection, table: &str) -> u64 {
    let sql = format!("SELECT count(*) FROM {table}");
    match sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql))
        .fetch_one(connection)
        .await
    {
        Ok(count) => u64::try_from(count).unwrap_or_default(),
        Err(error) => {
            tracing::debug!(error = %error, "the migrations table is not readable yet");
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Applied, migration_table};

    #[test]
    fn applied_counts_migrations() {
        assert_eq!(Applied::default().migrations(), 0);
    }

    #[test]
    fn the_migrations_table_follows_the_schema() {
        assert_eq!(migration_table(None), "\"_sqlx_migrations\"");
        assert_eq!(
            migration_table(Some("service")),
            "\"service\".\"_sqlx_migrations\""
        );
    }
}
