//! Веса обобщённой нагрузки.

use redup_config::Config;

/// Веса обобщённой нагрузки `load_total`: взвешенная сумма времени трёх видов работы, делённая на
/// знаменатель.
#[derive(Debug, Clone, Copy, Config)]
pub struct LoadWeights {
    /// Вклад времени входящих вызовов.
    incoming_weight: f64,
    /// Вклад времени фоновой работы.
    working_weight: f64,
    /// Вклад времени исходящих вызовов.
    outgoing_weight: f64,
    /// Знаменатель взвешенной суммы.
    denominator: f64,
}

impl Default for LoadWeights {
    fn default() -> Self {
        Self {
            incoming_weight: 1.0,
            working_weight: 1.0,
            outgoing_weight: 0.0,
            denominator: 1.0,
        }
    }
}

impl LoadWeights {
    /// Вклад времени входящих вызовов.
    pub fn incoming_weight(&self) -> f64 {
        self.incoming_weight
    }

    /// Вклад времени фоновой работы.
    pub fn working_weight(&self) -> f64 {
        self.working_weight
    }

    /// Вклад времени исходящих вызовов.
    pub fn outgoing_weight(&self) -> f64 {
        self.outgoing_weight
    }

    /// Знаменатель взвешенной суммы.
    pub fn denominator(&self) -> f64 {
        self.denominator
    }
}
