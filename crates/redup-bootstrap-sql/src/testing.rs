//! Временная база для тестов служб: создание и удаление отдельной базы на сервере.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection};

use crate::error::SqlError;
use crate::identifier::quote;
use crate::sqlstate;

/// Отдельная база на тестовом сервере PostgreSQL.
///
/// Создаёт базу с уникальным именем через административное подключение и возвращает строку
/// подключения к ней. Удаление — [`SqlTestDb::drop_database`]: у `Drop` нет асинхронной версии.
///
/// ```
/// # async fn example(admin: &str) -> Result<(), Box<dyn std::error::Error>> {
/// use redup_bootstrap_sql::testing::SqlTestDb;
///
/// let database = SqlTestDb::create(admin, "service").await?;
/// let url = database.url();
/// // … тесты службы …
/// database.drop_database().await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct SqlTestDb {
    admin_url: String,
    url: String,
    name: String,
}

impl SqlTestDb {
    /// Создать базу с именем, производным от `prefix`.
    ///
    /// # Ошибки
    ///
    /// [`SqlError::Connect`] — административное подключение не установлено;
    /// [`SqlError::Schema`] — база не создана.
    pub async fn create(admin_url: &str, prefix: &str) -> Result<Self, SqlError> {
        let name = database_name(prefix);
        let mut connection = PgConnection::connect(admin_url)
            .await
            .map_err(SqlError::Connect)?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_catalog.pg_database WHERE datname = $1)",
        )
        .bind(&name)
        .fetch_one(&mut connection)
        .await
        .map_err(SqlError::Connect)?;
        if !exists {
            let create = format!("CREATE DATABASE {} ENCODING 'UTF8'", quote(&name));
            match sqlx::raw_sql(AssertSqlSafe(create))
                .execute(&mut connection)
                .await
            {
                Ok(_) => {}
                Err(error) if sqlstate::is_duplicate_database(&error) => {}
                Err(error) => return Err(SqlError::Schema(error)),
            }
        }
        let url = with_database(admin_url, &name);
        Ok(Self {
            admin_url: admin_url.to_owned(),
            url,
            name,
        })
    }

    /// Имя созданной базы.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Строка подключения к базе. Содержит пароль: в журнал и сообщения не выводить.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Удалить базу; ошибки административного подключения возвращаются.
    pub async fn drop_database(self) -> Result<(), SqlError> {
        let mut connection = PgConnection::connect(&self.admin_url)
            .await
            .map_err(SqlError::Connect)?;
        let drop = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", quote(&self.name));
        sqlx::raw_sql(AssertSqlSafe(drop))
            .execute(&mut connection)
            .await
            .map_err(SqlError::Schema)?;
        Ok(())
    }
}

impl fmt::Debug for SqlTestDb {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SqlTestDb")
            .field("name", &self.name)
            .field("url", &"<redacted>")
            .finish()
    }
}

/// Уникальное имя базы: префикс, идентификатор процесса и время.
fn database_name(prefix: &str) -> String {
    let clean: String = prefix
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase();
    let clean = if clean.is_empty() {
        "redup".to_owned()
    } else if clean.starts_with(|character: char| character.is_ascii_digit()) {
        format!("t_{clean}")
    } else {
        clean
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{clean}_{}_{stamp}", std::process::id())
}

/// Строка подключения `url` с базой `database`.
fn with_database(url: &str, database: &str) -> String {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (url, None),
    };
    let base = path.rsplit_once('/').map_or(path, |(base, _)| base);
    match query {
        Some(query) => format!("{base}/{database}?{query}"),
        None => format!("{base}/{database}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{SqlTestDb, database_name, with_database};

    #[test]
    fn the_name_is_unique_and_short() {
        let first = database_name("My Service");
        let second = database_name("My Service");
        assert!(first.starts_with("myservice_"), "{first}");
        assert_ne!(first, second);
        assert!(first.len() <= 63, "{first}");
        assert!(database_name("").starts_with("redup_"));
        assert!(database_name("8ball").starts_with("t_8ball_"));
    }

    #[test]
    fn the_url_gets_another_database() {
        assert_eq!(
            with_database("postgres://u:p@host:5432/postgres", "service"),
            "postgres://u:p@host:5432/service"
        );
        assert_eq!(
            with_database(
                "postgres://u:p@host:5432/postgres?sslmode=require",
                "service"
            ),
            "postgres://u:p@host:5432/service?sslmode=require"
        );
    }

    #[test]
    fn debug_does_not_show_the_password() {
        let database = SqlTestDb {
            admin_url: "postgres://u:secret@host/postgres".to_owned(),
            url: "postgres://u:secret@host/service".to_owned(),
            name: "service".to_owned(),
        };
        let shown = format!("{database:?}");
        assert!(!shown.contains("secret"), "{shown}");
    }
}
