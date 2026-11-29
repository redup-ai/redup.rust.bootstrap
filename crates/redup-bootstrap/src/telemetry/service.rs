//! Служба на платформе: имя и версия.

/// Служба, собранная на платформе: имя и версия из манифеста её крейта.
///
/// Имя и версия попадают в строку журнала (`Service`), в метрики (`target_info`, `build_info`) и на
/// страницу сведений; имя задаёт и префикс метрик службы.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Service {
    name: String,
    version: String,
}

impl Service {
    /// Служба с именем `name` и версией `version` из манифеста крейта службы:
    /// `Service::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))`.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }

    /// Имя службы.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Версия службы.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Префикс имён метрик службы: имя в нижнем регистре, всё небуквенно-цифровое заменено на
    /// подчёркивание.
    pub(crate) fn metric_prefix(&self) -> String {
        let mut prefix = String::with_capacity(self.name.len());
        for character in self.name.chars() {
            if character.is_ascii_alphanumeric() {
                prefix.push(character.to_ascii_lowercase());
            } else {
                prefix.push('_');
            }
        }
        prefix
    }
}

/// Имя узла, на котором работает процесс. В контейнере это имя пода.
pub(crate) fn hostname() -> String {
    for path in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(name) = std::fs::read_to_string(path)
            && let Some(name) = name.split_whitespace().next()
            && !name.is_empty()
        {
            return name.to_owned();
        }
    }
    std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Service, hostname};

    #[test]
    fn prefix_is_lower_case_with_underscores() {
        assert_eq!(
            Service::new("blobpacker", "1").metric_prefix(),
            "blobpacker"
        );
        assert_eq!(
            Service::new("Distributed.HashIndex", "1").metric_prefix(),
            "distributed_hashindex"
        );
        assert_eq!(
            Service::new("task-controller", "1").metric_prefix(),
            "task_controller"
        );
        assert_eq!(
            Service::new("Text Checker", "1").metric_prefix(),
            "text_checker"
        );
    }

    #[test]
    fn service_keeps_name_and_version() {
        let service = Service::new("trial", "1.2.3");
        assert_eq!(service.name(), "trial");
        assert_eq!(service.version(), "1.2.3");
    }

    #[test]
    fn hostname_is_not_empty() {
        assert!(!hostname().is_empty());
    }
}
