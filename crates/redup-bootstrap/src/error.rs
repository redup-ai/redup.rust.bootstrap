//! Ошибки сборки и запуска инстанса.

use std::fmt;

use redup_config::Problems;

/// Ошибка точки жизненного цикла модуля: любая ошибка модуля с текстом на английском.
pub type ModuleError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Ошибка сборки и запуска инстанса.
#[derive(Debug)]
pub enum Error {
    /// Конфигурацию не приняли: ошибки собраны все сразу, с путём к каждому полю.
    Config {
        /// Кто владеет конфигурацией: платформа или модуль.
        owner: String,
        /// Найденные ошибки.
        problems: Problems,
    },
    /// Модуль не создался.
    Create {
        /// Имя модуля.
        module: &'static str,
        /// Ошибка, которую вернула точка создания.
        source: ModuleError,
    },
    /// Модуль не запустился.
    Start {
        /// Имя модуля.
        module: &'static str,
        /// Ошибка, которую вернула точка запуска.
        source: ModuleError,
    },
    /// Два модуля объявили одно имя.
    DuplicateModule {
        /// Повторившееся имя.
        name: &'static str,
    },
    /// Обязательная связь указывает на выключенный модуль.
    Off {
        /// Имя выключенного модуля-поставщика.
        module: &'static str,
    },
    /// Зависимость зарегистрирована неверно.
    Dependency {
        /// Модуль, который регистрирует зависимость.
        module: &'static str,
        /// Имя зависимости.
        name: String,
        /// Что не так.
        reason: &'static str,
    },
    /// Слушатель не открылся.
    Bind {
        /// Адрес слушателя.
        address: String,
        /// Ошибка сокета.
        source: std::io::Error,
    },
    /// Точка жизненного цикла инстанса вызвана не в своём состоянии.
    State {
        /// Действие, которое невозможно: `be started`, `be stopped`.
        action: &'static str,
    },
    /// gRPC-службы не привязались или отражение не собралось.
    Grpc {
        /// Ошибка привязки инфраструктурных служб.
        source: ModuleError,
    },
    /// REST-поверхность не собралась: маршруты, дескрипторы или общий порт.
    Rest {
        /// Причина.
        source: ModuleError,
    },
    /// HTTP-поверхность интеграции не собралась: маршруты, порт или имя.
    Surface {
        /// Имя поверхности.
        what: &'static str,
        /// Причина.
        reason: String,
    },
    /// Телеметрию не удалось завести.
    Telemetry {
        /// Что не удалось: `register the platform metrics`, `start the trace export`.
        action: &'static str,
        /// Причина.
        source: ModuleError,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config { owner, problems } => {
                write!(f, "the configuration of {owner} is rejected: {problems}")
            }
            Self::Create { module, source } => {
                write!(f, "module '{module}' failed to be created: {source}")
            }
            Self::Start { module, source } => {
                write!(f, "module '{module}' failed to start: {source}")
            }
            Self::DuplicateModule { name } => {
                write!(f, "module name '{name}' is declared twice in the instance")
            }
            Self::Off { module } => write!(
                f,
                "module '{module}' is off: its configuration section is absent or null, \
                 but another module requires it"
            ),
            Self::Dependency {
                module,
                name,
                reason,
            } => {
                write!(f, "dependency '{module}/{name}' {reason}")
            }
            Self::Bind { address, source } => {
                write!(f, "listener '{address}' failed to start: {source}")
            }
            Self::State { action } => {
                write!(f, "the instance cannot {action} in its current state")
            }
            Self::Grpc { source } => write!(f, "the gRPC server failed to start: {source}"),
            Self::Rest { source } => write!(f, "the REST surface failed to start: {source}"),
            Self::Surface { what, reason } => {
                write!(f, "the HTTP surface '{what}' failed to start: {reason}")
            }
            Self::Telemetry { action, source } => {
                write!(f, "telemetry failed to {action}: {source}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config { problems, .. } => Some(problems),
            Self::Create { source, .. }
            | Self::Start { source, .. }
            | Self::Grpc { source }
            | Self::Telemetry { source, .. } => Some(source.as_ref()),
            Self::Bind { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn off_names_the_module() {
        let error = Error::Off { module: "Storage" };
        assert_eq!(
            error.to_string(),
            "module 'Storage' is off: its configuration section is absent or null, but another \
             module requires it"
        );
    }
}
