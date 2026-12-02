//! Пределы сообщений сервера gRPC.

/// Предел принимаемого и отправляемого сообщения по умолчанию.
///
/// Контракты служб передают документы и изображения в десятки мегабайт, а умолчание транспорта
/// для приёма — 4 МиБ. Гигабайт с запасом покрывает такие тела и совпадает с пределом,
/// который службы видят на HTTP-границе.
pub const DEFAULT_MESSAGE_SIZE: usize = 1024 * 1024 * 1024;

/// Пределы сообщений, которые сервер применяет к каждой привязанной службе.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageLimits {
    max_receive_message_size: usize,
    max_send_message_size: usize,
}

impl Default for MessageLimits {
    fn default() -> Self {
        Self {
            max_receive_message_size: DEFAULT_MESSAGE_SIZE,
            max_send_message_size: DEFAULT_MESSAGE_SIZE,
        }
    }
}

impl MessageLimits {
    /// Пределы `max_receive_message_size` и `max_send_message_size`.
    pub fn new(max_receive_message_size: usize, max_send_message_size: usize) -> Self {
        Self {
            max_receive_message_size,
            max_send_message_size,
        }
    }

    /// Предел принимаемого сообщения, в байтах.
    pub fn max_receive_message_size(&self) -> usize {
        self.max_receive_message_size
    }

    /// Предел отправляемого сообщения, в байтах.
    pub fn max_send_message_size(&self) -> usize {
        self.max_send_message_size
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_MESSAGE_SIZE, MessageLimits};

    #[test]
    fn defaults_allow_large_documents() {
        let limits = MessageLimits::default();
        assert_eq!(limits.max_receive_message_size(), DEFAULT_MESSAGE_SIZE);
        assert_eq!(limits.max_send_message_size(), DEFAULT_MESSAGE_SIZE);
        assert_eq!(DEFAULT_MESSAGE_SIZE, 1024 * 1024 * 1024);
    }

    #[test]
    fn explicit_limits_are_kept() {
        let limits = MessageLimits::new(4096, 8192);
        assert_eq!(limits.max_receive_message_size(), 4096);
        assert_eq!(limits.max_send_message_size(), 8192);
    }
}
