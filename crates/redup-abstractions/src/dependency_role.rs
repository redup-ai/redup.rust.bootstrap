//! Роль зависимости для модуля.

/// Как зависимость влияет на модуль.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DependencyRole {
    /// Без зависимости модуль не может работать: пока она не готова, модуль в `Starting`, когда
    /// недоступна — в `NotServing`.
    Critical,
    /// Зависимость только сообщает о себе проблемой и на фазу не влияет.
    Informational,
}
