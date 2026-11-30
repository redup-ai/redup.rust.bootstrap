//! Настройки подключения: секция `sql`.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use redup_bootstrap::WatchMode;
use redup_config::{Config, Report};
use sqlx::postgres::PgConnectOptions;

use crate::identifier::quote;
use crate::init::SqlInit;
use crate::ssl_mode::SqlSslMode;

/// Подключение к PostgreSQL — секция `sql`.
///
/// Наличие секции включает модуль `Sql`; без неё модуль выключен. Служба, которой база нужна
/// обязательно, добавляет модуль через [`redup_bootstrap::Builder::add`]: отсутствие секции тогда
/// роняет старт. Пароль — отдельное поле: в сведениях и выгрузке конфигурации его значение
/// скрывается.
#[derive(Clone, PartialEq, Eq, Config)]
#[config(validate)]
pub struct SqlConfig {
    /// Сервер PostgreSQL; за pgbouncer — его адрес.
    host: String,
    /// Порт сервера.
    port: u16,
    /// База службы. Создаётся при `ensureDatabase`, если доступна административная база.
    #[config(required)]
    database: Option<String>,
    /// Имя пользователя.
    username: String,
    /// Пароль. Обязателен: доверительная и локальная аутентификация не поддерживаются.
    #[config(required)]
    password: Option<String>,
    /// Схема; `~` — `public`. Создаётся при накате и ставится первой в `search_path`.
    schema: Option<String>,
    /// Административная база для `CREATE DATABASE`.
    maintenance_database: String,
    /// Создавать базу при её отсутствии. Недоступность административной базы — предупреждение
    /// и пропуск шага.
    ensure_database: bool,
    /// Предел пула соединений.
    max_pool_size: u32,
    /// Таймаут установления соединения.
    connect_timeout: Duration,
    /// Таймаут прикладной команды. На накат схемы не распространяется.
    command_timeout: Duration,
    /// Политика наката схемы.
    init: SqlInit,
    /// Режим опроса зависимости `postgres:{database}`; `~` — режим наблюдения инстанса.
    watch: Option<WatchMode>,
    /// Предел на весь прогон наката: создание базы, лок, миграции.
    init_timeout: Duration,
    /// Предел на одну инструкцию наката; не больше `initTimeout`.
    script_timeout: Duration,
    /// Режим TLS.
    ssl_mode: SqlSslMode,
    /// Дополнительные параметры сессии PostgreSQL. Применяются последними и могут переопределить
    /// `statement_timeout` и `search_path`.
    options: BTreeMap<String, String>,
}

impl Default for SqlConfig {
    fn default() -> Self {
        Self {
            host: "postgres".to_owned(),
            port: 5432,
            database: None,
            username: "postgres".to_owned(),
            password: None,
            schema: None,
            maintenance_database: "postgres".to_owned(),
            ensure_database: true,
            max_pool_size: 16,
            connect_timeout: Duration::from_secs(15),
            command_timeout: Duration::from_secs(30),
            init: SqlInit::Once,
            watch: None,
            init_timeout: Duration::from_secs(600),
            script_timeout: Duration::from_secs(300),
            ssl_mode: SqlSslMode::Prefer,
            options: BTreeMap::new(),
        }
    }
}

impl SqlConfig {
    /// Сервер PostgreSQL.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт сервера.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// База службы.
    pub fn database(&self) -> &str {
        self.database.as_deref().unwrap_or_default()
    }

    /// Имя пользователя.
    pub fn username(&self) -> &str {
        &self.username
    }

    /// Пароль, если задан. В журнал и сведения не попадает.
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Схема службы; `None` — `public`.
    pub fn schema(&self) -> Option<&str> {
        self.schema.as_deref()
    }

    /// Административная база.
    pub fn maintenance_database(&self) -> &str {
        &self.maintenance_database
    }

    /// Создаётся ли база при отсутствии.
    pub fn ensure_database(&self) -> bool {
        self.ensure_database
    }

    /// Предел пула соединений.
    pub fn max_pool_size(&self) -> u32 {
        self.max_pool_size
    }

    /// Таймаут установления соединения.
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Таймаут прикладной команды.
    pub fn command_timeout(&self) -> Duration {
        self.command_timeout
    }

    /// Политика наката.
    pub fn init(&self) -> SqlInit {
        self.init
    }

    /// Режим опроса зависимости.
    pub fn watch(&self) -> Option<WatchMode> {
        self.watch
    }

    /// Предел прогона наката.
    pub fn init_timeout(&self) -> Duration {
        self.init_timeout
    }

    /// Предел одной инструкции наката.
    pub fn script_timeout(&self) -> Duration {
        self.script_timeout
    }

    /// Режим TLS.
    pub fn ssl_mode(&self) -> SqlSslMode {
        self.ssl_mode
    }

    /// Дополнительные параметры сессии.
    pub fn options(&self) -> &BTreeMap<String, String> {
        &self.options
    }

    /// Краткое описание подключения для журнала и сведений: без пароля.
    pub fn describe(&self) -> String {
        format!(
            "{}:{}/{} (schema {}, user {})",
            self.host,
            self.port,
            self.database(),
            self.schema.as_deref().unwrap_or("public"),
            self.username
        )
    }

    /// Параметры соединения к базе `database` с пределом инструкции `statement_timeout`.
    ///
    /// Так же соединяется сам модуль; метод открыт для инструментов и проверок службы.
    pub fn connect_options(&self, database: &str, statement_timeout: Duration) -> PgConnectOptions {
        self.connection_options(database, statement_timeout, "redup-bootstrap")
    }

    /// То же с именем приложения в `application_name`.
    pub(crate) fn connection_options(
        &self,
        database: &str,
        statement_timeout: Duration,
        application_name: &str,
    ) -> PgConnectOptions {
        let mut options = PgConnectOptions::new()
            .host(&self.host)
            .port(self.port)
            .database(database)
            .username(&self.username)
            .application_name(application_name)
            .ssl_mode(self.ssl_mode.as_pg());
        if let Some(password) = &self.password {
            options = options.password(password);
        }
        let timeout = statement_timeout.as_millis().max(1);
        options = options.options([("statement_timeout", format!("{timeout}ms"))]);
        if let Some(schema) = &self.schema {
            options = options.options([("search_path", format!("{}, public", quote(schema)))]);
        }
        for (name, value) in &self.options {
            options = options.options([(name.as_str(), value.as_str())]);
        }
        options
    }

    fn validate(&self, report: &mut Report) {
        if self.host.trim().is_empty() {
            report.error("host", "Host must not be empty.");
        }
        if self.port == 0 {
            report.error("port", "Port must be in range 1..65535.");
        }
        if self.database().trim().is_empty() {
            report.error("database", "Database must not be empty.");
        }
        if self.database().contains('\0') {
            report.error("database", "Database must not contain a NUL character.");
        }
        if self.username.trim().is_empty() {
            report.error("username", "Username must not be empty.");
        }
        if self.password.as_deref().is_some_and(str::is_empty) {
            report.error(
                "password",
                "Password must not be empty: trust and peer authentication are not supported.",
            );
        }
        if self
            .schema
            .as_deref()
            .is_some_and(|schema| schema.trim().is_empty())
        {
            report.error("schema", "Schema must be null or non-empty.");
        }
        if self
            .schema
            .as_deref()
            .is_some_and(|schema| schema.contains('\0'))
        {
            report.error("schema", "Schema must not contain a NUL character.");
        }
        if self.maintenance_database.trim().is_empty() {
            report.error(
                "maintenanceDatabase",
                "MaintenanceDatabase must not be empty.",
            );
        }
        if self.max_pool_size == 0 {
            report.error("maxPoolSize", "MaxPoolSize must be at least 1.");
        }
        for (name, value, label) in [
            ("connectTimeout", self.connect_timeout, "ConnectTimeout"),
            ("commandTimeout", self.command_timeout, "CommandTimeout"),
            ("initTimeout", self.init_timeout, "InitTimeout"),
            ("scriptTimeout", self.script_timeout, "ScriptTimeout"),
        ] {
            if value.is_zero() {
                report.error(name, format!("{label} must be positive."));
            }
        }
        if !self.init_timeout.is_zero() && self.script_timeout > self.init_timeout {
            report.error(
                "scriptTimeout",
                "ScriptTimeout must not exceed InitTimeout.",
            );
        }
        for (name, value) in &self.options {
            if name.is_empty()
                || !name.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '_' | '.')
                })
            {
                report.error(
                    "options",
                    format!("'{name}' is not a valid PostgreSQL parameter name."),
                );
            }
            if value.contains('\0') {
                report.error(
                    "options",
                    format!("The value of '{name}' must not contain a NUL character."),
                );
            }
        }
    }
}

impl fmt::Debug for SqlConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SqlConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("schema", &self.schema)
            .field("maintenance_database", &self.maintenance_database)
            .field("ensure_database", &self.ensure_database)
            .field("max_pool_size", &self.max_pool_size)
            .field("connect_timeout", &self.connect_timeout)
            .field("command_timeout", &self.command_timeout)
            .field("init", &self.init)
            .field("watch", &self.watch)
            .field("init_timeout", &self.init_timeout)
            .field("script_timeout", &self.script_timeout)
            .field("ssl_mode", &self.ssl_mode)
            .field("options", &self.options)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use redup_config::{Config, Source, load};

    use super::SqlConfig;
    use crate::init::SqlInit;

    fn valid() -> SqlConfig {
        SqlConfig {
            database: Some("service".to_owned()),
            password: Some("secret".to_owned()),
            ..SqlConfig::default()
        }
    }

    fn section(text: &str) -> Result<SqlConfig, String> {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(directory.path().join("config.yaml"), text).expect("a file");
        load::<SqlConfig>(&Source::directory(directory.path()))
            .map(|loaded| loaded.value)
            .map_err(|problems| problems.to_string())
    }

    #[test]
    fn defaults_match_the_documented_contract() {
        let config = SqlConfig::default();
        assert_eq!(config.host(), "postgres");
        assert_eq!(config.port(), 5432);
        assert_eq!(config.username(), "postgres");
        assert_eq!(config.maintenance_database(), "postgres");
        assert!(config.ensure_database());
        assert_eq!(config.max_pool_size(), 16);
        assert_eq!(config.connect_timeout(), Duration::from_secs(15));
        assert_eq!(config.command_timeout(), Duration::from_secs(30));
        assert_eq!(config.init(), SqlInit::Once);
        assert_eq!(config.watch(), None);
        assert_eq!(config.init_timeout(), Duration::from_secs(600));
        assert_eq!(config.script_timeout(), Duration::from_secs(300));
        assert_eq!(config.schema(), None);
    }

    #[test]
    fn database_and_password_are_required() {
        let text = section("sql: {}\n").expect_err("required fields");
        assert!(text.contains("database"), "{text}");
        assert!(text.contains("password"), "{text}");
    }

    #[test]
    fn invalid_values_are_reported() {
        let text = section(
            "sql:\n\
             \x20 host: ''\n\
             \x20 port: 0\n\
             \x20 database: ''\n\
             \x20 username: ''\n\
             \x20 password: ''\n\
             \x20 schema: '  '\n\
             \x20 maintenanceDatabase: ''\n\
             \x20 maxPoolSize: 0\n\
             \x20 connectTimeout: 0s\n\
             \x20 commandTimeout: 0s\n\
             \x20 initTimeout: 1s\n\
             \x20 scriptTimeout: 2s\n\
             \x20 options: {\"bad name\": v}\n",
        )
        .expect_err("invalid values");
        for field in [
            "host",
            "port",
            "database",
            "username",
            "password",
            "schema",
            "maintenanceDatabase",
            "maxPoolSize",
            "connectTimeout",
            "commandTimeout",
            "scriptTimeout",
            "options",
        ] {
            assert!(text.contains(field), "{field} is missing in: {text}");
        }
    }

    #[test]
    fn description_has_no_password() {
        let text = valid().describe();
        assert!(text.contains("postgres:5432/service"));
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn debug_does_not_show_the_password() {
        let shown = format!("{:?}", valid());
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn configuration_is_read_from_the_sql_section() {
        let value =
            section("sql:\n  host: db.example\n  database: app\n  password: pw\n  init: none\n")
                .expect("a section");
        assert_eq!(value.host(), "db.example");
        assert_eq!(value.database(), "app");
        assert_eq!(value.init(), SqlInit::None);
        assert_eq!(<SqlConfig as Config>::KEY, "sql");
    }
}
