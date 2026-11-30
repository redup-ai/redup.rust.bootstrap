//! Свойства сообщения, снятые с доставки.

use lapin::BasicProperties;

use crate::headers::MqHeaders;

/// Свойства сообщения: content type, идентификаторы, приоритет и срок жизни.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MqProperties {
    content_type: Option<String>,
    content_encoding: Option<String>,
    delivery_mode: Option<u8>,
    priority: Option<u8>,
    correlation_id: Option<String>,
    reply_to: Option<String>,
    expiration: Option<String>,
    message_id: Option<String>,
    timestamp: Option<u64>,
    kind: Option<String>,
    user_id: Option<String>,
    app_id: Option<String>,
}

impl MqProperties {
    /// Content type.
    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    /// Кодировка содержимого.
    pub fn content_encoding(&self) -> Option<&str> {
        self.content_encoding.as_deref()
    }

    /// Режим доставки: 2 — persistent, 1 — transient.
    pub fn delivery_mode(&self) -> Option<u8> {
        self.delivery_mode
    }

    /// Сообщение persistent.
    pub fn is_persistent(&self) -> bool {
        self.delivery_mode == Some(2)
    }

    /// Приоритет.
    pub fn priority(&self) -> Option<u8> {
        self.priority
    }

    /// Идентификатор корреляции.
    pub fn correlation_id(&self) -> Option<&str> {
        self.correlation_id.as_deref()
    }

    /// Адрес ответа.
    pub fn reply_to(&self) -> Option<&str> {
        self.reply_to.as_deref()
    }

    /// Срок жизни сообщения в строке AMQP, миллисекунды.
    pub fn expiration(&self) -> Option<&str> {
        self.expiration.as_deref()
    }

    /// Идентификатор сообщения.
    pub fn message_id(&self) -> Option<&str> {
        self.message_id.as_deref()
    }

    /// Момент публикации: секунды Unix.
    pub fn timestamp(&self) -> Option<u64> {
        self.timestamp
    }

    /// Прикладная метка типа.
    pub fn kind(&self) -> Option<&str> {
        self.kind.as_deref()
    }

    /// Пользователь, опубликовавший сообщение.
    pub fn user_id(&self) -> Option<&str> {
        self.user_id.as_deref()
    }

    /// Приложение, опубликовавшее сообщение.
    pub fn app_id(&self) -> Option<&str> {
        self.app_id.as_deref()
    }

    /// Свойства из AMQP.
    pub(crate) fn from_basic(properties: &BasicProperties) -> Self {
        Self {
            content_type: properties
                .content_type()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            content_encoding: properties
                .content_encoding()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            delivery_mode: *properties.delivery_mode(),
            priority: *properties.priority(),
            correlation_id: properties
                .correlation_id()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            reply_to: properties
                .reply_to()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            expiration: properties
                .expiration()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            message_id: properties
                .message_id()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            timestamp: *properties.timestamp(),
            kind: properties
                .kind()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            user_id: properties
                .user_id()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            app_id: properties
                .app_id()
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        }
    }

    /// Свойства AMQP с заголовками `headers`.
    pub(crate) fn to_basic(&self, headers: &MqHeaders) -> BasicProperties {
        let mut properties = BasicProperties::default();
        if let Some(value) = &self.content_type {
            properties = properties.with_content_type(value.as_str().into());
        }
        if let Some(value) = &self.content_encoding {
            properties = properties.with_content_encoding(value.as_str().into());
        }
        if let Some(value) = self.delivery_mode {
            properties = properties.with_delivery_mode(value);
        }
        if let Some(value) = self.priority {
            properties = properties.with_priority(value);
        }
        if let Some(value) = &self.correlation_id {
            properties = properties.with_correlation_id(value.as_str().into());
        }
        if let Some(value) = &self.reply_to {
            properties = properties.with_reply_to(value.as_str().into());
        }
        if let Some(value) = &self.expiration {
            properties = properties.with_expiration(value.as_str().into());
        }
        if let Some(value) = &self.message_id {
            properties = properties.with_message_id(value.as_str().into());
        }
        if let Some(value) = self.timestamp {
            properties = properties.with_timestamp(value);
        }
        if let Some(value) = &self.kind {
            properties = properties.with_type(value.as_str().into());
        }
        if let Some(value) = &self.user_id {
            properties = properties.with_user_id(value.as_str().into());
        }
        if let Some(value) = &self.app_id {
            properties = properties.with_app_id(value.as_str().into());
        }
        let headers = headers.to_arguments().to_field_table();
        if !headers.inner().is_empty() {
            properties = properties.with_headers(headers);
        }
        properties
    }
}

#[cfg(test)]
mod tests {
    use lapin::BasicProperties;

    use super::MqProperties;

    #[test]
    fn properties_survive_the_amqp_round_trip() {
        let basic = BasicProperties::default()
            .with_content_type("application/json".into())
            .with_delivery_mode(2)
            .with_priority(3)
            .with_correlation_id("correlation".into())
            .with_message_id("message".into())
            .with_timestamp(42)
            .with_type("note".into());
        let properties = MqProperties::from_basic(&basic);
        assert_eq!(properties.content_type(), Some("application/json"));
        assert!(properties.is_persistent());
        assert_eq!(properties.priority(), Some(3));
        assert_eq!(properties.correlation_id(), Some("correlation"));
        assert_eq!(properties.message_id(), Some("message"));
        assert_eq!(properties.timestamp(), Some(42));
        assert_eq!(properties.kind(), Some("note"));

        let restored = MqProperties::from_basic(&properties.to_basic(&Default::default()));
        assert_eq!(restored, properties);
    }
}
