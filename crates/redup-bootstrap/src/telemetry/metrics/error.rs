//! Ошибка в описании метрики.

/// Ошибка в описании метрики: автор нарушил правила имён или меток, либо имя занято.
#[derive(Debug)]
pub struct MetricError {
    /// Текст ошибки, на английском.
    message: String,
}

impl MetricError {
    /// Ошибка с сообщением `message`.
    pub(crate) fn new(message: impl std::fmt::Display) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for MetricError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MetricError {}
