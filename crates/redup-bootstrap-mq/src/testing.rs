//! Тестовая инфраструктура: брокер из окружения, очистка и удаление очередей.
//!
//! Возможность `testing`; службам в рабочей сборке она не нужна.

use std::fmt;

use lapin::options::{QueueDeleteOptions, QueuePurgeOptions};
use lapin::types::ShortString;
use lapin::{Channel, Connection, ConnectionProperties};
use percent_encoding::percent_decode_str;

use crate::config::MqConfig;
use crate::error::MqError;

/// Переменная окружения со строкой подключения к тестовому брокеру.
pub const TEST_URL_VARIABLE: &str = "REDUP_MQ_TEST_URL";
/// Строка подключения по умолчанию: локальный RabbitMQ из стенда.
pub const DEFAULT_TEST_URL: &str = "amqp://rabbitmq:password@127.0.0.1:5672/%2f";

/// Тестовый брокер: настройки подключения и операции очистки.
///
/// Стенд поднимается вне репозитория (compose или CI-сервис); помощник читает строку
/// подключения из окружения и удаляет за собой объявленные очереди.
///
/// ```
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// use redup_bootstrap_mq::testing::MqTestBroker;
///
/// let broker = MqTestBroker::from_environment("service")?;
/// broker.purge("service.notes").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct MqTestBroker {
    url: String,
    config: MqConfig,
    prefix: String,
}

impl MqTestBroker {
    /// Брокер из [`TEST_URL_VARIABLE`] или адреса по умолчанию.
    ///
    /// `prefix` попадает в имена очередей, если служба строит их через
    /// [`MqTestBroker::queue_name`].
    ///
    /// # Ошибки
    ///
    /// [`MqError::Invalid`] — строка подключения не разобрана.
    pub fn from_environment(prefix: &str) -> Result<Self, MqError> {
        let url = std::env::var(TEST_URL_VARIABLE).unwrap_or_else(|_| DEFAULT_TEST_URL.to_owned());
        Self::from_url(&url, prefix)
    }

    /// Брокер по явной строке подключения.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Invalid`] — строка подключения не разобрана.
    pub fn from_url(url: &str, prefix: &str) -> Result<Self, MqError> {
        let config = parse_url(url)?;
        Ok(Self {
            url: url.to_owned(),
            config,
            prefix: prefix.to_owned(),
        })
    }

    /// Строка подключения. Содержит пароль: в журнал не выводить.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Настройки подключения для модуля службы.
    pub fn config(&self) -> MqConfig {
        self.config.clone()
    }

    /// Имя очереди с префиксом стенда.
    pub fn queue_name(&self, name: &str) -> String {
        if self.prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.prefix)
        }
    }

    /// Открыть соединение без восстановления: для подготовки и проверок.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Connect`] — соединение не установлено.
    pub async fn connection(&self) -> Result<Connection, MqError> {
        Connection::connect(
            self.url(),
            ConnectionProperties::default().with_connection_name(lapin::types::LongString::from(
                b"redup-bootstrap-test".to_vec(),
            )),
        )
        .await
        .map_err(MqError::Connect)
    }

    /// Очистить очередь; отсутствие очереди — ошибка.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Topology`] — очередь не очищена.
    pub async fn purge(&self, queue: &str) -> Result<(), MqError> {
        let connection = self.connection().await?;
        let channel = connection
            .create_channel()
            .await
            .map_err(MqError::Connect)?;
        let result = channel
            .queue_purge(short(queue)?, QueuePurgeOptions::default())
            .await
            .map_err(MqError::Topology);
        let _ = channel.close(200, "test cleanup".into()).await;
        let _ = connection.close(200, "test cleanup".into()).await;
        result.map(|_| ())
    }

    /// Удалить очередь; отсутствие очереди считается успехом.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Topology`] — очередь не удалена по другой причине.
    pub async fn delete(&self, queue: &str) -> Result<(), MqError> {
        let connection = self.connection().await?;
        let channel = connection
            .create_channel()
            .await
            .map_err(MqError::Connect)?;
        let result = channel
            .queue_delete(short(queue)?, QueueDeleteOptions::default())
            .await;
        let _ = channel.close(200, "test cleanup".into()).await;
        let _ = connection.close(200, "test cleanup".into()).await;
        match result {
            Ok(_) => Ok(()),
            Err(error) if is_not_found(&error) => Ok(()),
            Err(error) => Err(MqError::Topology(error)),
        }
    }

    /// Удалить несколько очередей, не останавливаясь на отсутствующих.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Topology`] — очередь не удалена по другой причине.
    pub async fn delete_all<'a>(
        &self,
        queues: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), MqError> {
        for queue in queues {
            self.delete(queue).await?;
        }
        Ok(())
    }

    /// Канал на соединении стенда; закрывается вызывающим.
    ///
    /// # Ошибки
    ///
    /// [`MqError::Connect`] — соединение или канал не открыты.
    pub async fn channel(&self) -> Result<Channel, MqError> {
        self.connection()
            .await?
            .create_channel()
            .await
            .map_err(MqError::Connect)
    }
}

impl fmt::Debug for MqTestBroker {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MqTestBroker")
            .field("url", &"<redacted>")
            .field("config", &self.config.describe())
            .field("prefix", &self.prefix)
            .finish()
    }
}

fn short(name: &str) -> Result<ShortString, MqError> {
    ShortString::try_new(name).map_err(|error| MqError::Invalid(error.to_string()))
}

fn is_not_found(error: &lapin::Error) -> bool {
    match error.kind() {
        lapin::ErrorKind::ProtocolError(error) => error.get_id() == 404,
        _ => false,
    }
}

/// Разобрать `amqp[s]://user:password@host:port/vhost`.
fn parse_url(url: &str) -> Result<MqConfig, MqError> {
    let (tls, rest) = if let Some(rest) = url.strip_prefix("amqps://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("amqp://") {
        (false, rest)
    } else {
        return Err(MqError::Invalid(
            "the test broker URL must start with amqp:// or amqps://".to_owned(),
        ));
    };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = path.split('?').next().unwrap_or_default();
    let vhost = if path.is_empty() {
        "/".to_owned()
    } else {
        decode(path)
    };
    let (userinfo, hostport) = authority
        .rsplit_once('@')
        .ok_or_else(|| MqError::Invalid("the test broker URL has no credentials".to_owned()))?;
    let (username, password) = userinfo
        .split_once(':')
        .ok_or_else(|| MqError::Invalid("the test broker URL has no password".to_owned()))?;
    let (host, port) = split_host_port(hostport)?;
    Ok(MqConfig::from_parts(
        tls,
        decode(&host),
        port,
        vhost,
        decode(username),
        decode(password),
    ))
}

fn split_host_port(hostport: &str) -> Result<(String, Option<u16>), MqError> {
    if let Some(rest) = hostport.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or_else(|| {
            MqError::Invalid("the IPv6 host in the test broker URL is not closed".to_owned())
        })?;
        let port = match tail.strip_prefix(':') {
            Some(port) => Some(port_number(port)?),
            None if tail.is_empty() => None,
            None => {
                return Err(MqError::Invalid(
                    "the test broker URL has an unexpected host suffix".to_owned(),
                ));
            }
        };
        return Ok((host.to_owned(), port));
    }
    match hostport.rsplit_once(':') {
        Some((host, port)) => Ok((host.to_owned(), Some(port_number(port)?))),
        None => Ok((hostport.to_owned(), None)),
    }
}

fn port_number(text: &str) -> Result<u16, MqError> {
    text.parse::<u16>()
        .map_err(|_| MqError::Invalid(format!("the port '{text}' is invalid")))
}

fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_TEST_URL, MqTestBroker, parse_url};

    #[test]
    fn the_default_url_is_parsed() {
        let config = parse_url(DEFAULT_TEST_URL).expect("a URL");
        assert_eq!(config.host(), "127.0.0.1");
        assert_eq!(config.effective_port(), 5672);
        assert_eq!(config.virtual_host(), "/");
        assert_eq!(config.username(), "rabbitmq");
        assert_eq!(config.password(), Some("password"));
        assert!(!config.tls());
    }

    #[test]
    fn encoded_credentials_and_vhost_are_decoded() {
        let config = parse_url("amqps://u%40x:p%3Aq@host:5671/svc%20app").expect("a URL");
        assert!(config.tls());
        assert_eq!(config.username(), "u@x");
        assert_eq!(config.password(), Some("p:q"));
        assert_eq!(config.virtual_host(), "svc app");
        assert_eq!(config.effective_port(), 5671);
    }

    #[test]
    fn an_ipv6_host_is_supported() {
        let config = parse_url("amqp://u:p@[::1]:5672/%2f").expect("a URL");
        assert_eq!(config.host(), "::1");
        assert_eq!(config.virtual_host(), "/");
        assert_eq!(config.effective_port(), 5672);
    }

    #[test]
    fn a_malformed_url_is_rejected() {
        for url in ["http://host", "amqp://host/vhost", "amqp://u@host/vhost"] {
            assert!(parse_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn queue_names_get_the_prefix() {
        let broker = MqTestBroker::from_url(DEFAULT_TEST_URL, "svc").expect("a broker");
        assert_eq!(broker.queue_name("notes"), "svc.notes");
        let broker = MqTestBroker::from_url(DEFAULT_TEST_URL, "").expect("a broker");
        assert_eq!(broker.queue_name("notes"), "notes");
    }

    #[test]
    fn debug_does_not_show_the_password() {
        let broker = MqTestBroker::from_url(DEFAULT_TEST_URL, "svc").expect("a broker");
        let shown = format!("{broker:?}");
        assert!(!shown.contains("password"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }
}
