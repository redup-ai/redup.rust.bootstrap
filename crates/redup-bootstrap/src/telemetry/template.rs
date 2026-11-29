//! Формат журнала.

use core::fmt;
use redup_config::Config;

/// Формат строки журнала.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Config)]
pub enum Template {
    /// Выбирается по окружению: в кластере Kubernetes — `Json`, вне его — `Human`.
    Auto,
    /// Строка для чтения человеком.
    Human,
    /// Строка JSON: по одной на сообщение.
    Json,
}

/// Переменная окружения, которую kubelet задаёт в каждом поде.
const CLUSTER_VARIABLE: &str = "KUBERNETES_SERVICE_HOST";

impl Template {
    /// Действующий формат: `Auto` в кластере даёт `Json`, вне кластера — `Human`; остальные
    /// форматы не меняются.
    pub fn resolve(self, in_cluster: bool) -> Self {
        match self {
            Self::Auto if in_cluster => Self::Json,
            Self::Auto => Self::Human,
            other => other,
        }
    }

    /// Действующий формат по переменной окружения кластера.
    pub fn resolved(self) -> Self {
        self.resolve(std::env::var_os(CLUSTER_VARIABLE).is_some())
    }
}

impl fmt::Display for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "Auto",
            Self::Human => "Human",
            Self::Json => "Json",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Template;

    #[test]
    fn auto_is_json_in_a_cluster_and_human_outside() {
        assert_eq!(Template::Auto.resolve(true), Template::Json);
        assert_eq!(Template::Auto.resolve(false), Template::Human);
    }

    #[test]
    fn concrete_template_is_kept() {
        assert_eq!(Template::Json.resolve(false), Template::Json);
        assert_eq!(Template::Human.resolve(true), Template::Human);
    }
}
