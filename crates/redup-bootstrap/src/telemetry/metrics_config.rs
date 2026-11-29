//! Настройки метрик.

use redup_config::{Config, Report};

use crate::telemetry::histogram_config::HistogramConfig;
use crate::telemetry::load_weights::LoadWeights;

/// Метрики службы.
#[derive(Debug, Clone, Default, Config)]
#[config(validate)]
pub struct MetricsConfig {
    /// Целевая нагрузка автоскейлинга: линия на графике скользящих средних. Нет значения — метрика
    /// `load_average_optimal` не публикуется.
    optimal_average_load: Option<f64>,
    /// Веса обобщённой нагрузки `load_total`.
    load: LoadWeights,
    /// Сетки корзин гистограмм.
    histogram: HistogramConfig,
}

impl MetricsConfig {
    /// Целевая нагрузка автоскейлинга, если задана.
    pub fn optimal_average_load(&self) -> Option<f64> {
        self.optimal_average_load
    }

    /// Веса обобщённой нагрузки.
    pub fn load(&self) -> LoadWeights {
        self.load
    }

    /// Сетки корзин гистограмм.
    pub fn histogram(&self) -> &HistogramConfig {
        &self.histogram
    }

    fn validate(&self, report: &mut Report) {
        if self.load.denominator() == 0.0 {
            report.error(
                "load",
                "The denominator of the composite load must not be zero.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use redup_config::{Source, load};

    use super::MetricsConfig;

    #[test]
    fn defaults_apply_without_a_section() {
        let config = MetricsConfig::default();
        assert_eq!(config.optimal_average_load(), None);
        assert_eq!(config.load().incoming_weight(), 1.0);
        assert_eq!(config.histogram().seconds().len(), 13);
    }

    #[test]
    fn section_is_read_from_the_common_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "metrics:\n\
             \x20 optimalAverageLoad: 0.7\n\
             \x20 load:\n\
             \x20   outgoingWeight: 0.5\n\
             \x20   denominator: 2\n\
             \x20 histogram:\n\
             \x20   bucketsByUnit:\n\
             \x20     bytes: [1, 1ki, 1Mi]\n\
             \x20   bucketsBySubstring:\n\
             \x20     pack_ratio: [1, 5, 25]\n",
        )
        .expect("the configuration file");
        let loaded = load::<MetricsConfig>(&Source::directory(directory.path()))
            .expect("the configuration is accepted");
        let value = loaded.value;
        assert_eq!(value.optimal_average_load(), Some(0.7));
        assert_eq!(value.load().outgoing_weight(), 0.5);
        assert_eq!(value.load().denominator(), 2.0);
        assert_eq!(value.histogram().bytes(), &[1, 1024, 1_048_576]);
        assert_eq!(
            value.histogram().buckets_by_substring()["pack_ratio"],
            &[1.0, 5.0, 25.0]
        );
    }

    #[test]
    fn zero_denominator_is_rejected() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "metrics:\n  load:\n    denominator: 0\n",
        )
        .expect("the configuration file");
        let problems = load::<MetricsConfig>(&Source::directory(directory.path()))
            .expect_err("the configuration is rejected");
        assert!(problems.to_string().contains("denominator"), "{problems}");
    }
}
