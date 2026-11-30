//! Метрики шлюза MCP: вызовы инструментов по исходу и длительность.

use redup_bootstrap::{Counter, Histogram, Labels, Meter, MetricError, Unit};

/// Исход вызова инструмента.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Инструмент вернул результат.
    Ok,
    /// Отказ по вине аргументов или прикладная ошибка, видимая пользователю.
    UserError,
    /// Внутренняя ошибка.
    Error,
    /// Вызов отменён: клиент отключился или истёк предел.
    Cancelled,
}

impl Outcome {
    /// Значение метки `outcome`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::UserError => "user_error",
            Self::Error => "error",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Инструменты метрик шлюза.
pub(crate) struct Metrics {
    calls: Counter,
    duration: Histogram,
}

impl Metrics {
    /// Заводит инструменты на счётчике метрик службы.
    pub(crate) fn new(meter: &Meter) -> Result<Self, MetricError> {
        Ok(Self {
            calls: meter.counter(
                "mcp_tool_calls",
                Unit::Count,
                "MCP tool calls by tool, group and outcome.",
            )?,
            duration: meter.histogram(
                "mcp_tool_call",
                Unit::Seconds,
                "MCP tool call duration by tool and group.",
            )?,
        })
    }

    /// Привязки к одному инструменту и группе.
    pub(crate) fn bind(&self, tool: &str, group: &str) -> Result<ToolMetrics, MetricError> {
        Ok(ToolMetrics {
            ok: self.calls.with(labels(tool, group, Outcome::Ok.name()))?,
            user_error: self
                .calls
                .with(labels(tool, group, Outcome::UserError.name()))?,
            error: self
                .calls
                .with(labels(tool, group, Outcome::Error.name()))?,
            cancelled: self
                .calls
                .with(labels(tool, group, Outcome::Cancelled.name()))?,
            duration: self.duration.with(time_labels(tool, group))?,
        })
    }
}

/// Метрики одного опубликованного инструмента.
pub(crate) struct ToolMetrics {
    ok: Counter,
    user_error: Counter,
    error: Counter,
    cancelled: Counter,
    duration: Histogram,
}

impl ToolMetrics {
    /// Записать исход и длительность вызова.
    pub(crate) fn observe(&self, outcome: Outcome, seconds: f64) {
        let counter = match outcome {
            Outcome::Ok => &self.ok,
            Outcome::UserError => &self.user_error,
            Outcome::Error => &self.error,
            Outcome::Cancelled => &self.cancelled,
        };
        counter.increment(1);
        self.duration.observe(seconds);
    }
}

/// Метки счётчика вызовов.
fn labels(tool: &str, group: &str, outcome: &str) -> Labels {
    Labels::new()
        .with("tool", tool)
        .with("group", group)
        .with("outcome", outcome)
}

/// Метки гистограммы длительности.
fn time_labels(tool: &str, group: &str) -> Labels {
    Labels::new().with("tool", tool).with("group", group)
}

#[cfg(test)]
mod tests {
    use super::{Outcome, time_labels};

    #[test]
    fn outcome_names_follow_the_contract() {
        assert_eq!(Outcome::Ok.name(), "ok");
        assert_eq!(Outcome::UserError.name(), "user_error");
        assert_eq!(Outcome::Error.name(), "error");
        assert_eq!(Outcome::Cancelled.name(), "cancelled");
    }

    #[test]
    fn time_labels_have_the_expected_order() {
        let labels = time_labels("echo", "trial");
        assert_eq!(labels.get("group"), Some("trial"));
        assert_eq!(labels.get("tool"), Some("echo"));
    }
}
