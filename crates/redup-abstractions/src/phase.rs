//! Фаза состояния модуля и инстанса.

use core::fmt;

/// Насколько элемент способен работать. Порядок вариантов — приоритет агрегации: из нескольких
/// фаз выбирается поздняя.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Состояние ещё не сообщено.
    Unknown,
    /// Работает, в том числе с проблемами.
    Serving,
    /// Инициализируется.
    Starting,
    /// Временно не может работать.
    NotServing,
    /// Не заработает без перезапуска.
    Failed,
}

impl Phase {
    /// Элемент работает.
    pub fn is_serving(self) -> bool {
        self == Self::Serving
    }

    /// Фаза в агрегате инстанса: `Unknown` считается `Starting`, чтобы не маскировался чужим `Serving`.
    fn counted(self) -> Self {
        match self {
            Self::Unknown => Self::Starting,
            other => other,
        }
    }

    /// Агрегат ряда фаз — наихудшая. Ряд без элементов даёт `Serving`.
    pub fn worst(phases: impl IntoIterator<Item = Self>) -> Self {
        phases
            .into_iter()
            .fold(Self::Serving, |worst, phase| worst.max(phase.counted()))
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Unknown => "Unknown",
            Self::Serving => "Serving",
            Self::Starting => "Starting",
            Self::NotServing => "NotServing",
            Self::Failed => "Failed",
        };
        f.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::Phase;

    #[test]
    fn later_phase_wins() {
        assert_eq!(Phase::Starting.max(Phase::Serving), Phase::Starting);
        assert_eq!(Phase::Failed.max(Phase::NotServing), Phase::Failed);
        assert!(Phase::Serving < Phase::Starting);
    }

    #[test]
    fn unknown_counts_as_starting_in_aggregate() {
        assert_eq!(
            Phase::worst([Phase::Serving, Phase::Unknown]),
            Phase::Starting
        );
        assert_eq!(Phase::worst([Phase::Unknown]), Phase::Starting);
        assert_eq!(
            Phase::worst([Phase::Serving, Phase::Serving]),
            Phase::Serving
        );
    }

    #[test]
    fn empty_aggregate_is_serving() {
        assert_eq!(Phase::worst([]), Phase::Serving);
    }
}
