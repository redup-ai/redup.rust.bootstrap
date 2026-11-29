//! Скользящие средние нагрузки.

use std::time::Duration;

/// Период пересчёта средних: с ним связаны коэффициенты сглаживания.
pub(crate) const PERIOD: Duration = Duration::from_secs(5);

/// Окно в одну минуту, в секундах: доля периода от окна даёт коэффициент сглаживания.
const MINUTE: f64 = 60.0;

/// Скользящие средние нагрузки за 1, 5 и 15 минут.
///
/// Среднее — безразмерное: секунды работы в секунду, то есть среднее число одновременно идущих
/// отрезков работы. Как средняя нагрузка в UNIX: каждые 5 секунд прирост суммарного времени
/// делится на период и подмешивается в каждое среднее с коэффициентом `exp(-5 / окно)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Average {
    one: f64,
    five: f64,
    fifteen: f64,
}

impl Average {
    /// Средние до первого наблюдения: нули.
    pub(crate) const ZERO: Self = Self {
        one: 0.0,
        five: 0.0,
        fifteen: 0.0,
    };

    /// Подмешивает наблюдение: за последний период `period` накоплено время работы `delta`.
    pub(crate) fn update(&mut self, delta: Duration, period: Duration) {
        let sample = delta.as_secs_f64() / period.as_secs_f64();
        let sample = if sample.is_finite() {
            sample.max(0.0)
        } else {
            0.0
        };
        self.one = mix(self.one, sample, MINUTE);
        self.five = mix(self.five, sample, 5.0 * MINUTE);
        self.fifteen = mix(self.fifteen, sample, 15.0 * MINUTE);
    }

    /// Среднее за минуту.
    pub fn one_minute(&self) -> f64 {
        self.one
    }

    /// Среднее за 5 минут.
    pub fn five_minutes(&self) -> f64 {
        self.five
    }

    /// Среднее за 15 минут.
    pub fn fifteen_minutes(&self) -> f64 {
        self.fifteen
    }
}

/// Смешивает устоявшееся среднее с наблюдением: вес наблюдения задан окном.
fn mix(previous: f64, sample: f64, window: f64) -> f64 {
    let ratio = PERIOD.as_secs_f64() / window;
    let weight = 1.0 - (-ratio).exp();
    previous * (1.0 - weight) + sample * weight
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Average, PERIOD};

    fn close(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-9
    }

    #[test]
    fn unit_load_fills_the_averages_gradually() {
        // Каждый период — 5 секунд работы: нагрузка равна единице.
        let mut average = Average::ZERO;
        average.update(PERIOD, PERIOD);
        assert!(close(average.one_minute(), 1.0 - (-5.0f64 / 60.0).exp()));
        assert!(close(average.five_minutes(), 1.0 - (-5.0f64 / 300.0).exp()));
        assert!(close(
            average.fifteen_minutes(),
            1.0 - (-5.0f64 / 900.0).exp()
        ));
        for _ in 0..2000 {
            average.update(PERIOD, PERIOD);
        }
        assert!((average.one_minute() - 1.0).abs() < 1e-9);
        assert!((average.five_minutes() - 1.0).abs() < 1e-6);
        assert!((average.fifteen_minutes() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn sample_is_work_per_period() {
        // 2 секунды работы за 5 секунд — нагрузка 0,4.
        let mut average = Average::ZERO;
        average.update(Duration::from_secs(2), PERIOD);
        let expected = 0.4 * (1.0 - (-5.0f64 / 60.0).exp());
        assert!(close(average.one_minute(), expected));
    }

    #[test]
    fn idle_period_pulls_the_average_down() {
        let mut average = Average::ZERO;
        average.update(PERIOD, PERIOD);
        let risen = average.one_minute();
        average.update(Duration::ZERO, PERIOD);
        assert!(average.one_minute() < risen);
        assert!(average.one_minute() > 0.0);
    }

    #[test]
    fn shorter_average_moves_faster() {
        let mut average = Average::ZERO;
        average.update(PERIOD, PERIOD);
        assert!(average.one_minute() > average.five_minutes());
        assert!(average.five_minutes() > average.fifteen_minutes());
    }
}
