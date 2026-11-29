//! Вид работы в нагрузке.

/// Вид работы, время которой учитывается в нагрузке службы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadKind {
    /// Вызов службы соседом.
    Incoming,
    /// Вызов соседа службой.
    Outgoing,
    /// Фоновая работа модуля.
    Worker,
}

impl LoadKind {
    /// Все виды в порядке нумерации.
    pub(crate) const ALL: [Self; 3] = [Self::Incoming, Self::Outgoing, Self::Worker];

    /// Номер вида: индекс в хранилище нагрузки.
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Incoming => 0,
            Self::Outgoing => 1,
            Self::Worker => 2,
        }
    }
}
