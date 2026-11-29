//! Зависимость модуля от соседа.

use std::fmt;

use tokio::sync::watch;

use crate::dependency_info::DependencyInfo;
use crate::dependency_state::DependencyState;

/// Зависимость модуля: состояние соседа, которого проверяет зонд. Дескриптор копируется и всегда
/// даёт последнее состояние. Создаётся при регистрации в контексте модуля.
#[derive(Clone)]
pub struct Dependency {
    module: &'static str,
    name: String,
    receiver: watch::Receiver<DependencyInfo>,
}

impl Dependency {
    /// Зависимость `name` модуля `module`, состояние которой публикуется в `receiver`.
    pub fn new(
        module: &'static str,
        name: impl Into<String>,
        receiver: watch::Receiver<DependencyInfo>,
    ) -> Self {
        Self {
            module,
            name: name.into(),
            receiver,
        }
    }

    /// Модуль, который зависит от соседа.
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// Имя, под которым зависимость зарегистрирована в модуле.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Последнее состояние.
    pub fn info(&self) -> DependencyInfo {
        self.receiver.borrow().clone()
    }

    /// Доступность соседа и стадия инициализации.
    pub fn state(&self) -> DependencyState {
        self.receiver.borrow().state()
    }

    /// Канал изменений состояния.
    pub fn subscribe(&self) -> watch::Receiver<DependencyInfo> {
        self.receiver.clone()
    }

    /// Та же зависимость: тот же модуль и то же имя.
    pub fn is_same(&self, other: &Self) -> bool {
        self.module == other.module && self.name == other.name
    }
}

impl fmt::Display for Dependency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.module, self.name)
    }
}

impl fmt::Debug for Dependency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dependency")
            .field("module", &self.module)
            .field("name", &self.name)
            .field("info", &self.info())
            .finish()
    }
}
