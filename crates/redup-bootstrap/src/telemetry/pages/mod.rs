//! Страницы сведений для человека: `/info`, `/info/{модуль}`, `/config`, `/config/{имя}`.
//!
//! Контракт модуля. Сигнатуры и поля ниже менять нельзя: на них опирается слушатель
//! инфраструктурных путей. Внутренности (свои функции и файлы) — на усмотрение реализации.

use std::time::Duration;

use redup_abstractions::{DependencyInfo, Phase};

mod config;
mod configs;
mod dependency;
mod escape;
mod format;
mod index;
mod layout;
mod module;
#[cfg(test)]
mod tests;

/// Страница, которую просят.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page<'a> {
    /// `/info`: инстанс целиком.
    Index,
    /// `/info/{имя}`: карточка модуля.
    Module(&'a str),
    /// `/config`: список конфигураций.
    Configs,
    /// `/config/{имя}`: состояние конфигурации.
    Config(&'a str),
}

/// Сведения о службе.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Service {
    /// Имя службы.
    pub name: String,
    /// Версия службы.
    pub version: String,
}

/// Память процесса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Memory {
    /// Резидентная память процесса, если известна.
    pub resident_bytes: Option<u64>,
    /// Предел памяти контейнера, если задан.
    pub container_limit_bytes: Option<u64>,
}

/// Нагрузка одного вида: средние за 1, 5 и 15 минут.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Load {
    /// За минуту.
    pub one_minute: f64,
    /// За 5 минут.
    pub five_minutes: f64,
    /// За 15 минут.
    pub fifteen_minutes: f64,
}

/// Модуль в сведениях.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Module {
    /// Имя модуля.
    pub name: String,
    /// Фаза модуля.
    pub phase: Phase,
    /// Проблемы модуля: источник и текст.
    pub problems: Vec<(String, String)>,
    /// Зависимости модуля: имя и состояние.
    pub dependencies: Vec<(String, DependencyInfo)>,
    /// Справочные сведения модуля.
    pub details: Vec<(String, String)>,
    /// Имя его конфигурации, если модуль читает свою секцию.
    pub config: Option<String>,
}

/// Конфигурация в сведениях.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Config {
    /// Имя конфигурации.
    pub name: String,
    /// Состояние конфигурации: текст с уже скрытыми секретами.
    pub text: String,
    /// Предупреждения, выданные при чтении.
    pub warnings: Vec<String>,
}

/// Сведения инстанса на момент чтения.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Info {
    /// Служба.
    pub service: Service,
    /// Версия платформы.
    pub platform_version: String,
    /// Имя узла.
    pub hostname: String,
    /// Идентификатор инстанса.
    pub instance_id: String,
    /// Время с запуска инстанса.
    pub uptime: Duration,
    /// Состояние инстанса в жизненном цикле.
    pub state: String,
    /// Готовность инстанса.
    pub readiness: Phase,
    /// Живость инстанса.
    pub liveness: Phase,
    /// Нагрузка: входящая, исходящая и фоновая.
    pub load: [Load; 3],
    /// Память процесса.
    pub memory: Memory,
    /// Число процессоров, доступных процессу.
    pub cpus: usize,
    /// Модули в порядке сборки.
    pub modules: Vec<Module>,
    /// Конфигурации в порядке загрузки.
    pub configs: Vec<Config>,
}

/// Собирает страницу `page` из сведений `info`. `None` — модуля или конфигурации с таким именем нет.
pub(crate) fn render(page: Page<'_>, info: &Info) -> Option<String> {
    match page {
        Page::Index => Some(index::render(info)),
        Page::Module(name) => module::render(name, info),
        Page::Configs => Some(configs::render(info)),
        Page::Config(name) => config::render(name, info),
    }
}
