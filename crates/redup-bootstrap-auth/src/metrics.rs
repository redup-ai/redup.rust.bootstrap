//! Метрики аутентификации: исходы вызовов и длительность проверки токена.

use redup_bootstrap::{Counter, Histogram, Labels, Meter, MetricError, Unit};

/// Исход аутентификации вызова.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Токен проверен.
    Ok,
    /// Метод объявлен анонимным.
    Anonymous,
    /// Метод опциональный, токена нет.
    Optional,
    /// Просроченный подлинный токен отброшен; для атрибуции остаётся `ExpiredPrincipal`.
    Expired,
    /// Невалидный токен на опциональном методе отброшен.
    Ignored,
    /// Отказ в enforce и shadow.
    Rejected,
    /// Ключи издателя недоступны.
    Unavailable,
    /// Валидный токен без свежей повторной аутентификации.
    StepUpRequired,
}

impl Outcome {
    /// Значение метки `outcome`.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Anonymous => "anonymous",
            Self::Optional => "optional",
            Self::Expired => "expired",
            Self::Ignored => "ignored",
            Self::Rejected => "rejected",
            Self::Unavailable => "unavailable",
            Self::StepUpRequired => "step_up_required",
        }
    }
}

/// Инструменты метрик аутентификации.
pub(crate) struct Metrics {
    ok: Counter,
    anonymous: Counter,
    optional: Counter,
    expired: Counter,
    ignored: Counter,
    rejected: Counter,
    unavailable: Counter,
    step_up_required: Counter,
    validation: Histogram,
}

impl Metrics {
    /// Заводит инструменты на счётчике метрик службы.
    pub(crate) fn new(meter: &Meter) -> Result<Self, MetricError> {
        let requests = meter.counter(
            "auth_requests",
            Unit::Count,
            "Authenticated requests by outcome.",
        )?;
        let bind =
            |outcome: Outcome| requests.with(Labels::new().with("outcome", outcome.as_str()));
        Ok(Self {
            ok: bind(Outcome::Ok)?,
            anonymous: bind(Outcome::Anonymous)?,
            optional: bind(Outcome::Optional)?,
            expired: bind(Outcome::Expired)?,
            ignored: bind(Outcome::Ignored)?,
            rejected: bind(Outcome::Rejected)?,
            unavailable: bind(Outcome::Unavailable)?,
            step_up_required: bind(Outcome::StepUpRequired)?,
            validation: meter.histogram(
                "auth_token_validation",
                Unit::Seconds,
                "Token validation duration.",
            )?,
        })
    }

    /// Записать исход вызова.
    pub(crate) fn observe(&self, outcome: Outcome) {
        let counter = match outcome {
            Outcome::Ok => &self.ok,
            Outcome::Anonymous => &self.anonymous,
            Outcome::Optional => &self.optional,
            Outcome::Expired => &self.expired,
            Outcome::Ignored => &self.ignored,
            Outcome::Rejected => &self.rejected,
            Outcome::Unavailable => &self.unavailable,
            Outcome::StepUpRequired => &self.step_up_required,
        };
        counter.increment(1);
    }

    /// Записать длительность проверки токена.
    pub(crate) fn validation(&self, seconds: f64) {
        self.validation.observe(seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::Outcome;

    #[test]
    fn outcome_names_follow_the_contract() {
        assert_eq!(Outcome::Ok.as_str(), "ok");
        assert_eq!(Outcome::Anonymous.as_str(), "anonymous");
        assert_eq!(Outcome::Optional.as_str(), "optional");
        assert_eq!(Outcome::Expired.as_str(), "expired");
        assert_eq!(Outcome::Ignored.as_str(), "ignored");
        assert_eq!(Outcome::Rejected.as_str(), "rejected");
        assert_eq!(Outcome::Unavailable.as_str(), "unavailable");
        assert_eq!(Outcome::StepUpRequired.as_str(), "step_up_required");
    }
}
