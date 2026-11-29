//! Строка журнала: собранные данные одного события для любого формата.

use time::OffsetDateTime;

use super::event_data::ExceptionData;
use super::event_data::PropValue;
use crate::telemetry::level::Level;

/// Данные одного события, собранные к записи.
pub(crate) struct Row {
    /// Момент по часам журнала.
    pub(crate) moment: OffsetDateTime,
    /// Уровень: `Fatal` — у событий с маркером.
    pub(crate) level: Level,
    /// Цель события (`target`).
    pub(crate) target: String,
    /// Текст сообщения; поля `message` нет — пустая строка.
    pub(crate) message: String,
    /// Идентификатор корреляции из контекста запроса, если есть.
    pub(crate) correlation_id: Option<String>,
    /// Идентификатор трассировки из контекста запроса, если есть.
    pub(crate) trace_id: Option<String>,
    /// Идентификатор отрезка из контекста запроса, если есть.
    pub(crate) span_id: Option<String>,
    /// Ошибка события, если есть.
    pub(crate) exception: Option<ExceptionData>,
    /// Свойства события в порядке записи.
    pub(crate) properties: Vec<(String, PropValue)>,
}
