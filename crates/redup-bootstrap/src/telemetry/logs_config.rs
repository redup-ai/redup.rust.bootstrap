//! Настройки журнала.

use redup_config::Config;

use crate::telemetry::level::Level;
use crate::telemetry::template::Template;

/// Журнал службы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct LogsConfig {
    /// Нижняя граница уровня: сообщения ниже не записываются.
    level: Level,
    /// Формат строки журнала.
    template: Template,
}

impl Default for LogsConfig {
    fn default() -> Self {
        Self {
            level: Level::Info,
            template: Template::Auto,
        }
    }
}

impl LogsConfig {
    /// Настройки с заданной границей уровня и форматом — для проверок.
    #[cfg(test)]
    pub(crate) fn with(level: Level, template: Template) -> Self {
        Self { level, template }
    }

    /// Нижняя граница уровня.
    pub fn level(&self) -> Level {
        self.level
    }

    /// Формат строки журнала, как задан в конфигурации.
    pub fn template(&self) -> Template {
        self.template
    }
}

#[cfg(test)]
mod tests {
    use redup_config::{Source, load};

    use super::{Level, LogsConfig, Template};

    #[test]
    fn defaults_apply_without_a_section() {
        let config = LogsConfig::default();
        assert_eq!(config.level(), Level::Info);
        assert_eq!(config.template(), Template::Auto);
    }

    #[test]
    fn section_is_read_from_the_common_file() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "logs:\n  level: debug\n  template: json\n",
        )
        .expect("the configuration file");
        let loaded = load::<LogsConfig>(&Source::directory(directory.path()))
            .expect("the configuration is accepted");
        assert_eq!(loaded.value.level(), Level::Debug);
        assert_eq!(loaded.value.template(), Template::Json);
    }
}
