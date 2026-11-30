//! Переопределения умолчаний публикации.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lapin::BasicProperties;
use redup_bootstrap_grpc::CallContext;
use tonic::metadata::KeyAndValueRef;
use uuid::Uuid;

use crate::value::MqArguments;

/// Переопределения умолчаний публикации.
///
/// Незаданное поле — умолчание: persistent, новый message id, текущий момент, content type
/// сериализатора, без корреляции и заголовков. [`MqMessage::from_context`] переносит в сообщение
/// корреляцию и транзитные строковые заголовки текущего вызова.
#[derive(Clone, Debug, Default)]
pub struct MqMessage {
    persistent: Option<bool>,
    message_id: Option<String>,
    correlation_id: Option<String>,
    content_type: Option<String>,
    kind: Option<String>,
    priority: Option<u8>,
    expiration: Option<Duration>,
    headers: MqArguments,
}

impl MqMessage {
    /// Пустые переопределения: всё по умолчаниям.
    pub fn new() -> Self {
        Self::default()
    }

    /// Сообщение из контекста вызова: корреляция и транзитные строковые заголовки.
    ///
    /// Служебные заголовки вызова (`x-correlation-id`, `traceparent`, ...) в сообщение не
    /// переносятся: их место занимают свойства и собственные заголовки пакета.
    pub fn from_context(context: &CallContext) -> Self {
        let mut headers = MqArguments::new();
        for entry in context.transit().iter() {
            if let KeyAndValueRef::Ascii(key, value) = entry
                && let Ok(text) = value.to_str()
            {
                headers.insert(key.as_str(), text);
            }
        }
        Self {
            correlation_id: Some(context.correlation_id().to_owned()),
            headers,
            ..Self::default()
        }
    }

    /// Persistent (режим доставки 2); `false` — transient.
    pub fn persistent(mut self, persistent: bool) -> Self {
        self.persistent = Some(persistent);
        self
    }

    /// Идентификатор сообщения; по умолчанию новый UUID.
    pub fn message_id(mut self, message_id: impl Into<String>) -> Self {
        self.message_id = Some(message_id.into());
        self
    }

    /// Идентификатор корреляции; по умолчанию отсутствует.
    pub fn correlation_id(mut self, correlation_id: impl Into<String>) -> Self {
        self.correlation_id = Some(correlation_id.into());
        self
    }

    /// Content type; по умолчанию от сериализатора.
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }

    /// Прикладная метка типа.
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Приоритет для очередей с `x-max-priority`.
    pub fn priority(mut self, priority: u8) -> Self {
        self.priority = Some(priority);
        self
    }

    /// Срок жизни сообщения.
    pub fn expiration(mut self, expiration: Duration) -> Self {
        self.expiration = Some(expiration);
        self
    }

    /// Собственный заголовок сообщения; поверх заголовков контекста.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<crate::MqValue>) -> Self {
        self.headers.insert(name, value);
        self
    }

    /// Собственные заголовки сообщения; заменяют накопленные.
    pub fn headers(mut self, headers: MqArguments) -> Self {
        self.headers = headers;
        self
    }

    /// Свойства AMQP с умолчаниями пакета.
    pub(crate) fn to_basic(&self, default_content_type: &str) -> BasicProperties {
        let message_id = self
            .message_id
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let content_type = self
            .content_type
            .clone()
            .unwrap_or_else(|| default_content_type.to_owned());
        let mut properties = BasicProperties::default()
            .with_delivery_mode(if self.persistent.unwrap_or(true) {
                2
            } else {
                1
            })
            .with_message_id(message_id.as_str().into())
            .with_timestamp(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            )
            .with_content_type(content_type.as_str().into());
        if let Some(correlation_id) = &self.correlation_id {
            properties = properties.with_correlation_id(correlation_id.as_str().into());
        }
        if let Some(kind) = &self.kind {
            properties = properties.with_type(kind.as_str().into());
        }
        if let Some(priority) = self.priority {
            properties = properties.with_priority(priority);
        }
        if let Some(expiration) = self.expiration {
            let expiration = i64::try_from(expiration.as_millis())
                .unwrap_or(i64::MAX)
                .to_string();
            properties = properties.with_expiration(expiration.as_str().into());
        }
        if !self.headers.is_empty() {
            properties = properties.with_headers(self.headers.to_field_table());
        }
        properties
    }
}
