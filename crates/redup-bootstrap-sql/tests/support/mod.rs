//! Обвязка интеграционных проверок: тестовый сервер PostgreSQL и временные базы.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used
)]

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use redup_bootstrap_sql::{SqlConfig, SqlSetup};
use sqlx::migrate::{Migration, MigrationType, Migrator};
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection, SqlSafeStr as _};

/// Строка подключения к административной базе тестового сервера.
pub const DEFAULT_ADMIN_URL: &str = "postgres://postgres:password@127.0.0.1:5432/postgres";

/// Адрес тестового сервера и учётные данные.
pub struct Server {
    host: String,
    port: u16,
    username: String,
    password: String,
}

impl Server {
    /// Сервер из `REDUP_SQL_TEST_URL` или локальный по умолчанию.
    pub fn from_environment() -> Self {
        let url =
            std::env::var("REDUP_SQL_TEST_URL").unwrap_or_else(|_| DEFAULT_ADMIN_URL.to_owned());
        Self::parse(&url)
    }

    fn parse(url: &str) -> Self {
        let rest = url
            .strip_prefix("postgres://")
            .unwrap_or_else(|| panic!("the test URL is not postgres://: {url}"));
        let (authority, rest) = rest
            .split_once('@')
            .unwrap_or_else(|| panic!("the test URL has no credentials: {url}"));
        let (username, password) = authority
            .split_once(':')
            .unwrap_or_else(|| panic!("the test URL has no password: {url}"));
        let rest = rest.split('?').next().unwrap_or(rest);
        let (host_port, _) = rest
            .split_once('/')
            .unwrap_or_else(|| panic!("the test URL has no database: {url}"));
        let (host, port) = host_port
            .split_once(':')
            .unwrap_or_else(|| panic!("the test URL has no port: {url}"));
        Self {
            host: host.to_owned(),
            port: port.parse().expect("the test port"),
            username: username.to_owned(),
            password: password.to_owned(),
        }
    }

    /// Строка подключения к базе `database`.
    pub fn url(&self, database: &str) -> String {
        format!(
            "postgres://{}:{}@{}:{}/{}",
            self.username, self.password, self.host, self.port, database
        )
    }

    /// Конфигурация `sql` для базы `database` с дополнительными полями `extra`.
    pub fn config(&self, database: &str, extra: &str) -> SqlConfig {
        let yaml = format!(
            "sql:\n\
             \x20 host: {host}\n\
             \x20 port: {port}\n\
             \x20 database: {database}\n\
             \x20 username: {username}\n\
             \x20 password: {password}\n\
             {extra}",
            host = self.host,
            port = self.port,
            username = self.username,
            password = self.password,
        );
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(directory.path().join("config.yaml"), yaml).expect("a file");
        let source = redup_config::Source::directory(directory.path());
        redup_config::load::<SqlConfig>(&source)
            .expect("a valid sql section")
            .value
    }

    /// Удалить базу `name` через административную базу.
    pub async fn drop_database(&self, name: &str) {
        let mut connection = PgConnection::connect(&self.url("postgres"))
            .await
            .expect("the administrative connection");
        let sql = format!(
            "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
            name.replace('"', "\"\"")
        );
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut connection)
            .await
            .expect("the database is dropped");
    }
}

/// Уникальное имя базы.
pub fn database_name(prefix: &str) -> String {
    let clean: String = prefix
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
        .take(24)
        .collect();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{clean}_{}_{stamp}", std::process::id())
}

/// Набор миграций из пар «номер — SQL».
pub fn migrations(entries: &[(i64, &str)]) -> SqlSetup {
    let migrations = entries
        .iter()
        .map(|(version, sql)| {
            Migration::new(
                *version,
                format!("migration {version}").into(),
                MigrationType::Simple,
                AssertSqlSafe((*sql).to_owned()).into_sql_str(),
                false,
            )
        })
        .collect();
    SqlSetup::new().shared_migrations(Arc::new(Migrator::with_migrations(migrations)))
}

/// Соединение с базой `database`.
pub async fn connect(server: &Server, database: &str) -> PgConnection {
    PgConnection::connect(&server.url(database))
        .await
        .expect("a test connection")
}

/// Скалярный запрос со строковым результатом.
pub async fn scalar<T>(connection: &mut PgConnection, sql: &'static str) -> T
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
{
    sqlx::query_scalar(sql)
        .fetch_one(connection)
        .await
        .expect("a scalar value")
}
