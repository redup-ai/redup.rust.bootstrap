//! Поля события `tracing`, нужные строке журнала утилиты.

use tracing::field::{Field, Visit};

/// Содержимое события: сообщение, ошибка и маркер неисправимой ошибки.
#[derive(Debug, Default)]
pub(crate) struct Fields {
    /// Текст сообщения.
    pub(crate) message: String,
    /// Текст ошибки, если поле записано.
    pub(crate) error: Option<String>,
    /// Маркер уровня `Fatal`.
    pub(crate) fatal: bool,
}

impl Fields {
    /// Собрать поля события.
    pub(crate) fn collect(event: &tracing::Event<'_>) -> Self {
        let mut fields = Self::default();
        event.record(&mut fields);
        fields
    }

    fn message(&mut self, text: String) {
        if self.message.is_empty() {
            self.message = text;
        }
    }

    fn error(&mut self, text: String) {
        if self.error.is_none() {
            self.error = Some(text);
        }
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.message(value.to_owned()),
            "error" => self.error(value.to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message(format!("{value:?}")),
            "error" => self.error(format!("{value:?}")),
            _ => {}
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        if field.name() == "fatal" {
            self.fatal = value;
        }
    }
}
