//! Политика применения топологии при инициализации зависимости.

use redup_config::Config;

/// Что делать с топологией из [`crate::MqSetup`] при старте (`mq.init`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub enum MqInit {
    /// Объявить exchange'и, очереди и биндинги; объявление идемпотентно.
    #[default]
    Declare,
    /// Проверить существование exchange'ей и очередей пассивным объявлением; биндинги AMQP
    /// проверить не позволяет.
    Verify,
    /// Ничего не объявлять и не проверять: инициализация зависимости не регистрируется.
    None,
}

impl MqInit {
    /// Написание политики для журнала и сведений.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Declare => "declare",
            Self::Verify => "verify",
            Self::None => "none",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MqInit;

    #[test]
    fn policies_are_named_as_in_the_configuration() {
        assert_eq!(MqInit::Declare.as_str(), "declare");
        assert_eq!(MqInit::Verify.as_str(), "verify");
        assert_eq!(MqInit::None.as_str(), "none");
        assert_eq!(MqInit::default(), MqInit::Declare);
    }
}
