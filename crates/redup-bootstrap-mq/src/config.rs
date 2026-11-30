//! Настройки подключения: секция `mq`.

use std::fmt;
use std::net::Ipv6Addr;
use std::time::Duration;

use lapin::ConnectionProperties;
use lapin::types::LongString;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use redup_bootstrap::WatchMode;
use redup_config::{Config, Report};

use crate::init::MqInit;

/// Порт AMQP без TLS.
pub const DEFAULT_PORT: u16 = 5672;
/// Порт AMQP поверх TLS.
pub const DEFAULT_TLS_PORT: u16 = 5671;

/// Подключение к RabbitMQ — секция `mq`.
///
/// Наличие секции включает модуль [`crate::MqModule`]; без неё модуль выключен. Служба, которой
/// брокер нужен обязательно, добавляет модуль через [`redup_bootstrap::Builder::add`]: отсутствие
/// секции тогда роняет старт. Пароль — отдельное поле: в сведениях и выгрузке конфигурации его
/// значение скрывается.
#[derive(Clone, PartialEq, Eq, Config)]
#[config(validate)]
pub struct MqConfig {
    /// Сервер RabbitMQ.
    host: String,
    /// Порт; `~` — 5672, при `tls` — 5671.
    port: Option<u16>,
    /// Virtual host.
    virtual_host: String,
    /// Имя пользователя.
    username: String,
    /// Пароль. Обязателен: анонимный вход и доверительная аутентификация не поддерживаются.
    #[config(required)]
    password: Option<String>,
    /// Соединение поверх TLS с проверкой сертификата сервера.
    tls: bool,
    /// Имя соединения в management UI; `~` — `{служба}@{hostname}`.
    connection_name: Option<String>,
    /// Heartbeat соединения.
    heartbeat: Duration,
    /// Таймаут установления соединения.
    connect_timeout: Duration,
    /// Пауза между попытками восстановления соединения.
    recovery_interval: Duration,
    /// Политика применения топологии при старте.
    init: MqInit,
    /// Режим опроса зависимости `rabbitmq:{vhost}`; `~` — режим наблюдения инстанса.
    watch: Option<WatchMode>,
    /// Предел на один прогон инициализации: соединение и объявление топологии.
    init_timeout: Duration,
    /// Предел ожидания подтверждения одной публикации и открытия соединения для неё.
    publish_timeout: Duration,
}

impl Default for MqConfig {
    fn default() -> Self {
        Self {
            host: "rabbitmq".to_owned(),
            port: None,
            virtual_host: "/".to_owned(),
            username: "rabbitmq".to_owned(),
            password: None,
            tls: false,
            connection_name: None,
            heartbeat: Duration::from_secs(60),
            connect_timeout: Duration::from_secs(15),
            recovery_interval: Duration::from_secs(5),
            init: MqInit::Declare,
            watch: None,
            init_timeout: Duration::from_secs(60),
            publish_timeout: Duration::from_secs(30),
        }
    }
}

impl MqConfig {
    /// Сервер RabbitMQ.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт; `None` — по умолчанию для выбранного режима TLS.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Действующий порт с учётом TLS.
    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or(if self.tls {
            DEFAULT_TLS_PORT
        } else {
            DEFAULT_PORT
        })
    }

    /// Virtual host.
    pub fn virtual_host(&self) -> &str {
        &self.virtual_host
    }

    /// Имя пользователя.
    pub fn username(&self) -> &str {
        &self.username
    }

    /// Пароль, если задан. В журнал и сведения не попадает.
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Включён ли TLS.
    pub fn tls(&self) -> bool {
        self.tls
    }

    /// Имя соединения; `None` — `{служба}@{hostname}`.
    pub fn connection_name(&self) -> Option<&str> {
        self.connection_name.as_deref()
    }

    /// Heartbeat соединения.
    pub fn heartbeat(&self) -> Duration {
        self.heartbeat
    }

    /// Таймаут установления соединения.
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Пауза между попытками восстановления соединения.
    pub fn recovery_interval(&self) -> Duration {
        self.recovery_interval
    }

    /// Политика применения топологии.
    pub fn init(&self) -> MqInit {
        self.init
    }

    /// Режим опроса зависимости.
    pub fn watch(&self) -> Option<WatchMode> {
        self.watch
    }

    /// Предел инициализации.
    pub fn init_timeout(&self) -> Duration {
        self.init_timeout
    }

    /// Предел публикации.
    pub fn publish_timeout(&self) -> Duration {
        self.publish_timeout
    }

    /// Имя зависимости: `rabbitmq:{vhost}`; для vhost `/` — просто `rabbitmq`.
    pub fn dependency_name(&self) -> String {
        if self.virtual_host == "/" {
            "rabbitmq".to_owned()
        } else {
            format!("rabbitmq:{}", self.virtual_host)
        }
    }

    /// Имя соединения для журнала и management UI.
    pub fn resolved_connection_name(&self, service: &str) -> String {
        self.connection_name.clone().unwrap_or_else(|| {
            let hostname = hostname();
            format!("{service}@{hostname}")
        })
    }

    /// Краткое описание подключения без пароля: `host:port/vhost (user, tls)`.
    pub fn describe(&self) -> String {
        format!(
            "{}:{}/{} ({}{})",
            self.host,
            self.effective_port(),
            self.virtual_host,
            self.username,
            if self.tls { ", tls" } else { "" }
        )
    }

    /// Настройки из разобранных частей: стенд службы и тестовая инфраструктура.
    #[cfg(feature = "testing")]
    pub(crate) fn from_parts(
        tls: bool,
        host: String,
        port: Option<u16>,
        virtual_host: String,
        username: String,
        password: String,
    ) -> Self {
        Self {
            host,
            port,
            virtual_host,
            username,
            password: Some(password),
            tls,
            ..Self::default()
        }
    }

    /// Строка подключения AMQP. Содержит пароль: в журнал и сообщения не выводить.
    pub(crate) fn uri(&self) -> String {
        let scheme = if self.tls { "amqps" } else { "amqp" };
        let username = utf8_percent_encode(&self.username, NON_ALPHANUMERIC);
        let password = utf8_percent_encode(self.password().unwrap_or_default(), NON_ALPHANUMERIC);
        let vhost = utf8_percent_encode(&self.virtual_host, NON_ALPHANUMERIC);
        let host = if self.host.parse::<Ipv6Addr>().is_ok() {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!(
            "{scheme}://{username}:{password}@{host}:{}/{vhost}?heartbeat={}&connection_timeout={}",
            self.effective_port(),
            self.heartbeat.as_secs(),
            self.connect_timeout.as_millis()
        )
    }

    /// Свойства соединения: имя, автоматическое восстановление и пауза между попытками.
    pub(crate) fn connection_properties(&self, connection_name: &str) -> ConnectionProperties {
        let interval = self.recovery_interval;
        ConnectionProperties::default()
            .with_connection_name(LongString::from(connection_name.as_bytes().to_vec()))
            .configure_backoff(move |backoff| {
                backoff
                    .with_min_delay(interval)
                    .with_max_delay(interval)
                    .with_factor(1.0)
                    .without_max_times()
            })
            .enable_auto_recover()
    }

    fn validate(&self, report: &mut Report) {
        if self.host.trim().is_empty() {
            report.error("host", "Host must not be empty.");
        }
        if self.host.contains(char::is_whitespace) {
            report.error("host", "Host must not contain whitespace.");
        }
        if self.port == Some(0) {
            report.error("port", "Port must be null or in range 1..65535.");
        }
        if self.virtual_host.is_empty() {
            report.error(
                "virtualHost",
                "VirtualHost must not be empty ('/' is the default one).",
            );
        }
        if self.username.trim().is_empty() {
            report.error("username", "Username must not be empty.");
        }
        if self.password.as_deref().is_some_and(str::is_empty) {
            report.error(
                "password",
                "Password must not be empty: anonymous access is not supported.",
            );
        }
        if self
            .connection_name
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
        {
            report.error(
                "connectionName",
                "ConnectionName must be null or non-empty.",
            );
        }
        for (name, value, label) in [
            ("heartbeat", self.heartbeat, "Heartbeat"),
            ("connectTimeout", self.connect_timeout, "ConnectTimeout"),
            (
                "recoveryInterval",
                self.recovery_interval,
                "RecoveryInterval",
            ),
            ("initTimeout", self.init_timeout, "InitTimeout"),
            ("publishTimeout", self.publish_timeout, "PublishTimeout"),
        ] {
            if value.is_zero() {
                report.error(name, format!("{label} must be positive."));
            }
        }
    }
}

impl fmt::Debug for MqConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MqConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("virtual_host", &self.virtual_host)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("tls", &self.tls)
            .field("connection_name", &self.connection_name)
            .field("heartbeat", &self.heartbeat)
            .field("connect_timeout", &self.connect_timeout)
            .field("recovery_interval", &self.recovery_interval)
            .field("init", &self.init)
            .field("watch", &self.watch)
            .field("init_timeout", &self.init_timeout)
            .field("publish_timeout", &self.publish_timeout)
            .finish()
    }
}

/// Имя машины для имени соединения: `HOSTNAME`, затем `/etc/hostname`, затем `localhost`.
fn hostname() -> String {
    if let Ok(name) = std::env::var("HOSTNAME")
        && !name.trim().is_empty()
    {
        return name;
    }
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "localhost".to_owned())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use redup_config::{Config, Source, load};

    use super::{DEFAULT_PORT, DEFAULT_TLS_PORT, MqConfig};
    use crate::init::MqInit;

    fn valid() -> MqConfig {
        MqConfig {
            password: Some("secret".to_owned()),
            ..MqConfig::default()
        }
    }

    fn section(text: &str) -> Result<MqConfig, String> {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(directory.path().join("config.yaml"), text).expect("a file");
        load::<MqConfig>(&Source::directory(directory.path()))
            .map(|loaded| loaded.value)
            .map_err(|problems| problems.to_string())
    }

    #[test]
    fn defaults_match_the_documented_contract() {
        let config = MqConfig::default();
        assert_eq!(config.host(), "rabbitmq");
        assert_eq!(config.port(), None);
        assert_eq!(config.effective_port(), DEFAULT_PORT);
        assert_eq!(config.virtual_host(), "/");
        assert_eq!(config.username(), "rabbitmq");
        assert_eq!(config.heartbeat(), Duration::from_secs(60));
        assert_eq!(config.connect_timeout(), Duration::from_secs(15));
        assert_eq!(config.recovery_interval(), Duration::from_secs(5));
        assert_eq!(config.init(), MqInit::Declare);
        assert_eq!(config.watch(), None);
        assert_eq!(config.init_timeout(), Duration::from_secs(60));
        assert_eq!(config.publish_timeout(), Duration::from_secs(30));
        assert_eq!(config.dependency_name(), "rabbitmq");
    }

    #[test]
    fn tls_selects_the_default_port_and_scheme() {
        let mut config = valid();
        config.tls = true;
        assert_eq!(config.effective_port(), DEFAULT_TLS_PORT);
        assert!(config.uri().starts_with("amqps://"));
        assert!(config.describe().contains(", tls"));
        config.port = Some(1234);
        assert_eq!(config.effective_port(), 1234);
    }

    #[test]
    fn the_uri_percent_encodes_credentials_and_the_vhost() {
        let mut config = valid();
        config.username = "user@host".to_owned();
        config.password = Some("p@ss:/word".to_owned());
        config.virtual_host = "svc app".to_owned();
        let uri = config.uri();
        assert!(uri.contains("user%40host"), "{uri}");
        assert!(uri.contains("p%40ss%3A%2Fword"), "{uri}");
        assert!(uri.contains("/svc%20app?"), "{uri}");
        assert!(!uri.contains("p@ss"), "{uri}");
    }

    #[test]
    fn an_ipv6_host_is_bracketed() {
        let mut config = valid();
        config.host = "::1".to_owned();
        assert!(config.uri().contains("]:"), "{}", config.uri());
    }

    #[test]
    fn password_is_required_and_invalid_values_are_reported() {
        let text = section("mq: {}\n").expect_err("a required password");
        assert!(text.contains("password"), "{text}");

        let text = section(
            "mq:\n\
             \x20 host: ''\n\
             \x20 port: 0\n\
             \x20 virtualHost: ''\n\
             \x20 username: ''\n\
             \x20 password: ''\n\
             \x20 connectionName: '  '\n\
             \x20 heartbeat: 0s\n\
             \x20 connectTimeout: 0s\n\
             \x20 recoveryInterval: 0s\n\
             \x20 initTimeout: 0s\n\
             \x20 publishTimeout: 0s\n",
        )
        .expect_err("invalid values");
        for field in [
            "host",
            "port",
            "virtualHost",
            "username",
            "password",
            "connectionName",
            "heartbeat",
            "connectTimeout",
            "recoveryInterval",
            "initTimeout",
            "publishTimeout",
        ] {
            assert!(text.contains(field), "{field} is missing in: {text}");
        }
    }

    #[test]
    fn description_and_debug_hide_the_password() {
        let config = valid();
        assert!(!config.describe().contains("secret"));
        let shown = format!("{config:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn configuration_is_read_from_the_mq_section() {
        let value = section(
            "mq:\n\
             \x20 host: broker.example\n\
             \x20 port: 5673\n\
             \x20 virtualHost: service\n\
             \x20 password: pw\n\
             \x20 tls: true\n\
             \x20 init: verify\n\
             \x20 connectionName: custom\n",
        )
        .expect("a section");
        assert_eq!(value.host(), "broker.example");
        assert_eq!(value.effective_port(), 5673);
        assert_eq!(value.virtual_host(), "service");
        assert_eq!(value.init(), MqInit::Verify);
        assert_eq!(value.resolved_connection_name("svc"), "custom");
        assert_eq!(value.dependency_name(), "rabbitmq:service");
        assert_eq!(<MqConfig as Config>::KEY, "mq");
    }
}
