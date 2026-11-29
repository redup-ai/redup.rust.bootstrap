//! Правила имён метрик и меток.

use crate::telemetry::metrics::error::MetricError;

/// Проверяет имя метрики модуля: непустое, из строчных латинских букв, цифр и `_`, начинается с
/// буквы, без `_` в начале и в конце и без двух `_` подряд.
pub(crate) fn check_metric_name(name: &str) -> Result<(), MetricError> {
    if name.is_empty() {
        return Err(MetricError::new("metric name is empty"));
    }
    match name.chars().next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => {
            return Err(MetricError::new(format!(
                "metric name '{name}' must start with a lowercase latin letter"
            )));
        }
    }
    let characters_ok = name.chars().all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
    });
    if !characters_ok {
        return Err(MetricError::new(format!(
            "metric name '{name}' must contain only lowercase latin letters, digits and '_'"
        )));
    }
    if name.ends_with('_') {
        return Err(MetricError::new(format!(
            "metric name '{name}' must not end with '_'"
        )));
    }
    if name.contains("__") {
        return Err(MetricError::new(format!(
            "metric name '{name}' must not contain two '_' in a row"
        )));
    }
    Ok(())
}

/// Проверяет, что имя метрики не кончается на зарезервированный суффикс `suffix`; `reason`
/// объясняет, за кем суффикс закреплён.
pub(crate) fn check_reserved_suffix(
    name: &str,
    suffix: &str,
    reason: &str,
) -> Result<(), MetricError> {
    if name.ends_with(suffix) {
        Err(MetricError::new(format!(
            "metric name '{name}' must not end with '{suffix}': {reason}"
        )))
    } else {
        Ok(())
    }
}

/// Проверяет имя метки: строчные латинские буквы, цифры и `_`, начинается с буквы; имена,
/// зарезервированные за сборщиком метрик (`pod`, `namespace`, `service`, `instance`, `job`),
/// отклоняются.
pub(crate) fn check_label_name(name: &str) -> Result<(), MetricError> {
    if matches!(name, "pod" | "namespace" | "service" | "instance" | "job") {
        return Err(MetricError::new(format!(
            "label name '{name}' is reserved by the metrics scraper"
        )));
    }
    match name.chars().next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => {
            return Err(MetricError::new(format!(
                "label name '{name}' must start with a lowercase latin letter"
            )));
        }
    }
    if !name.chars().all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
    }) {
        return Err(MetricError::new(format!(
            "label name '{name}' must contain only lowercase latin letters, digits and '_'"
        )));
    }
    Ok(())
}
