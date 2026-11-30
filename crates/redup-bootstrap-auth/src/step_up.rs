//! Step-up: свежесть повторной аутентификации по политике из claim токена.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::principal::Principal;
use crate::reason::Reason;

/// Проверка политики step-up.
pub(crate) struct StepUp {
    claim: String,
    clock_skew: Duration,
}

impl StepUp {
    /// Проверка по claim `claim` с допуском часов `clock_skew`.
    pub(crate) fn new(claim: impl Into<String>, clock_skew: Duration) -> Self {
        Self {
            claim: claim.into(),
            clock_skew,
        }
    }

    /// Проверить требование. `Ok(())` — требование выполнено или в realm'е выключено;
    /// иначе — причина отказа.
    pub(crate) fn check(&self, principal: &Principal, method: &str) -> Result<(), Reason> {
        let Some(policy) = principal.claim(&self.claim) else {
            // Нет claim — step-up в этом realm'е выключен.
            return Ok(());
        };
        let Some((acr, max_age)) = parse_policy(policy) else {
            tracing::error!(
                claim = self.claim,
                issuer = principal.issuer(),
                method,
                "the step-up policy claim is malformed; the call is rejected"
            );
            return Err(Reason::StepUpPolicyInvalid);
        };
        let token_acr = principal.claim("acr").and_then(Value::as_str);
        let auth_time = principal.claim("auth_time").and_then(timestamp);
        let fresh = auth_time.is_some_and(|auth_time| {
            let auth_time = u64::try_from(auth_time).unwrap_or(0);
            now().as_secs().saturating_sub(auth_time)
                <= max_age.saturating_add(self.clock_skew).as_secs()
        });
        if token_acr == Some(acr.as_str()) && fresh {
            return Ok(());
        }
        tracing::debug!(
            method,
            token_acr = ?token_acr,
            auth_time = ?auth_time,
            policy_acr = acr,
            max_age = max_age.as_secs(),
            "the token has no fresh re-authentication"
        );
        Err(Reason::StepUpRequired)
    }
}

/// Разобрать claim политики: объект `{"acr": "...", "max_age": N}` или строка с его JSON.
fn parse_policy(value: &Value) -> Option<(String, Duration)> {
    let object = match value {
        Value::Object(object) => object.clone(),
        Value::String(text) => serde_json::from_str::<Value>(text)
            .ok()?
            .as_object()?
            .clone(),
        _ => return None,
    };
    let acr = object.get("acr")?.as_str()?.trim().to_owned();
    if acr.is_empty() {
        return None;
    }
    let seconds = object.get("max_age")?.as_i64()?;
    if seconds <= 0 || seconds > i64::from(i32::MAX) {
        return None;
    }
    Some((acr, Duration::from_secs(seconds as u64)))
}

/// Момент `auth_time` в секундах Unix: число или строка с целым.
fn timestamp(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// Текущее время в секундах Unix.
fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Map, Value};

    use super::{StepUp, parse_policy};
    use crate::principal::Principal;
    use crate::reason::Reason;

    fn principal(claims: Map<String, Value>) -> Principal {
        Principal::new(
            "https://idp.example/realms/main".to_owned(),
            "user-1".to_owned(),
            claims,
            "token".to_owned(),
        )
    }

    fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock")
            .as_secs() as i64
    }

    fn claims(
        policy: Option<Value>,
        acr: Option<&str>,
        auth_time: Option<i64>,
    ) -> Map<String, Value> {
        let mut claims = Map::new();
        if let Some(policy) = policy {
            claims.insert("step_up".to_owned(), policy);
        }
        if let Some(acr) = acr {
            claims.insert("acr".to_owned(), Value::String(acr.to_owned()));
        }
        if let Some(auth_time) = auth_time {
            claims.insert("auth_time".to_owned(), Value::from(auth_time));
        }
        claims
    }

    #[test]
    fn no_policy_claim_means_step_up_is_off() {
        let step_up = StepUp::new("step_up", Default::default());
        let principal = principal(claims(None, Some("pwd"), Some(now())));
        assert_eq!(step_up.check(&principal, "/svc/Method"), Ok(()));
    }

    #[test]
    fn malformed_policy_is_rejected() {
        let step_up = StepUp::new("step_up", Default::default());
        let principal = principal(claims(Some(Value::String("oops".to_owned())), None, None));
        assert_eq!(
            step_up.check(&principal, "/svc/Method"),
            Err(Reason::StepUpPolicyInvalid)
        );
    }

    #[test]
    fn matching_acr_within_the_window_passes() {
        let step_up = StepUp::new("step_up", Default::default());
        let policy = Value::Object(
            [
                ("acr".to_owned(), Value::String("otp".to_owned())),
                ("max_age".to_owned(), Value::from(300)),
            ]
            .into_iter()
            .collect(),
        );
        let principal = principal(claims(Some(policy), Some("otp"), Some(now() - 10)));
        assert_eq!(step_up.check(&principal, "/svc/Method"), Ok(()));
    }

    #[test]
    fn wrong_acr_or_stale_authentication_requires_step_up() {
        let step_up = StepUp::new("step_up", Default::default());
        let policy = Value::Object(
            [
                ("acr".to_owned(), Value::String("otp".to_owned())),
                ("max_age".to_owned(), Value::from(300)),
            ]
            .into_iter()
            .collect(),
        );
        let wrong_acr = principal(claims(Some(policy.clone()), Some("pwd"), Some(now() - 10)));
        assert_eq!(
            step_up.check(&wrong_acr, "/svc/Method"),
            Err(Reason::StepUpRequired)
        );
        let stale = principal(claims(Some(policy), Some("otp"), Some(now() - 900)));
        assert_eq!(
            step_up.check(&stale, "/svc/Method"),
            Err(Reason::StepUpRequired)
        );
    }

    #[test]
    fn policy_is_parsed_from_object_and_string() {
        let object = Value::Object(
            [
                ("acr".to_owned(), Value::String("otp".to_owned())),
                ("max_age".to_owned(), Value::from(60)),
            ]
            .into_iter()
            .collect(),
        );
        assert!(parse_policy(&object).is_some());
        assert!(parse_policy(&Value::String(object.to_string())).is_some());
        assert!(parse_policy(&Value::String("no".to_owned())).is_none());
    }
}
