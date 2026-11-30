//! Проверка JWT: извлечение из заголовков, подпись, срок, издатель и аудитория.

use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::HeaderMap;
use jsonwebtoken::errors::{Error, ErrorKind};
use jsonwebtoken::{Algorithm, Validation, decode, decode_header};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

use crate::config::AuthConfig;
use crate::keys::{KeyError, KeyRegistry, Snapshot, VerificationKey};
use crate::pattern::IssuerPattern;
use crate::principal::Principal;
use crate::reason::Reason;

/// Отказ проверки токена.
#[derive(Debug)]
pub(crate) enum Failure {
    /// Токен не принят.
    Rejected(Reason),
    /// Ключи издателя недоступны.
    Unavailable,
    /// Вызов отменён.
    Cancelled,
}

/// Проверка токенов по настройкам `config`.
pub(crate) struct TokenAuthenticator {
    config: AuthConfig,
    patterns: Vec<IssuerPattern>,
    algorithms: Vec<Algorithm>,
    keys: KeyRegistry,
}

impl TokenAuthenticator {
    /// Аутентификатор с кэшем ключей издателей.
    ///
    /// # Ошибки
    ///
    /// Шаблон издателя, алгоритм или HTTP-клиент не разбираются.
    pub(crate) fn new(config: &AuthConfig) -> Result<Self, String> {
        let patterns = config
            .trusted_issuers()
            .iter()
            .map(|issuer| IssuerPattern::parse(issuer))
            .collect::<Result<Vec<_>, _>>()?;
        let algorithms = config
            .valid_algorithms()
            .iter()
            .map(|algorithm| {
                Algorithm::from_str(algorithm)
                    .map_err(|_| format!("the signature algorithm '{algorithm}' is unknown"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let keys = KeyRegistry::new(config.keys_refresh_cooldown())?;
        Ok(Self {
            config: config.clone(),
            patterns,
            algorithms,
            keys,
        })
    }

    /// Доверенный ли издатель.
    pub(crate) fn is_trusted(&self, issuer: &str) -> bool {
        self.patterns.iter().any(|pattern| pattern.matches(issuer))
    }

    /// Извлечь токен из заголовков в порядке `headerNames`; `Bearer ` срезается.
    pub(crate) fn extract(&self, headers: &HeaderMap) -> Option<String> {
        for name in self.config.header_names() {
            let Some(value) = headers.get(name) else {
                continue;
            };
            let Ok(text) = value.to_str() else {
                continue;
            };
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let text = match text.get(..7) {
                Some(prefix) if prefix.eq_ignore_ascii_case("bearer ") => &text[7..],
                _ => text,
            };
            let text = text.trim();
            if !text.is_empty() {
                return Some(text.to_owned());
            }
        }
        None
    }

    /// Полная проверка токена.
    ///
    /// # Ошибки
    ///
    /// [`Failure`] — токен отклонён, ключи недоступны или вызов отменён.
    pub(crate) async fn authenticate(
        &self,
        token: &str,
        cancel: &CancellationToken,
    ) -> Result<Principal, Failure> {
        self.verify(token, cancel, true).await
    }

    /// Проверка «по всем правилам, кроме срока»: подпись, издатель и аудитория. `None` — токен
    /// плох не только сроком.
    ///
    /// # Ошибки
    ///
    /// [`Failure::Unavailable`] — ключи недоступны; [`Failure::Cancelled`] — вызов отменён.
    pub(crate) async fn authenticate_expired(
        &self,
        token: &str,
        cancel: &CancellationToken,
    ) -> Result<Option<Principal>, Failure> {
        match self.verify(token, cancel, false).await {
            Ok(principal) => Ok(Some(principal)),
            Err(Failure::Rejected(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Проверка с выбором набора ключей по `kid` и обновлением по неизвестному `kid`.
    async fn verify(
        &self,
        token: &str,
        cancel: &CancellationToken,
        validate_lifetime: bool,
    ) -> Result<Principal, Failure> {
        let header = decode_header(token).map_err(|error| {
            tracing::debug!(error = %error, "the token header is not parsed");
            Failure::Rejected(Reason::JwtInvalid)
        })?;
        if !self.algorithms.contains(&header.alg) {
            tracing::debug!(algorithm = ?header.alg, "the token algorithm is not allowed");
            return Err(Failure::Rejected(Reason::JwtInvalid));
        }
        let claims = payload(token).ok_or_else(|| {
            tracing::debug!("the token payload is not parsed");
            Failure::Rejected(Reason::JwtInvalid)
        })?;
        let issuer = claims
            .get("iss")
            .and_then(Value::as_str)
            .filter(|issuer| !issuer.is_empty())
            .ok_or_else(|| {
                tracing::debug!("the token has no issuer");
                Failure::Rejected(Reason::IssuerUntrusted)
            })?;
        if !self.is_trusted(issuer) {
            tracing::debug!(issuer, "the token issuer is not trusted");
            return Err(Failure::Rejected(Reason::IssuerUntrusted));
        }

        let mut snapshot = self.keys.keys(issuer, cancel).await.map_err(key_failure)?;
        if let Some(kid) = header.kid.as_deref()
            && snapshot.find(kid).is_none()
        {
            // Вероятна ротация ключей: одно внеплановое обновление и повтор.
            snapshot = self
                .keys
                .refresh(issuer, cancel)
                .await
                .map_err(key_failure)?;
        }
        let candidates = candidates(&snapshot, header.kid.as_deref());
        if candidates.is_empty() {
            tracing::debug!(issuer, kid = ?header.kid, "the token key is not found");
            return Err(Failure::Rejected(Reason::JwtInvalid));
        }

        let validation = self.validation(header.alg, issuer, validate_lifetime);
        let mut rejection = None;
        for key in candidates {
            match decode::<Map<String, Value>>(token, &key.key, &validation) {
                Ok(data) => {
                    let subject = data
                        .claims
                        .get("sub")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    return Ok(Principal::new(
                        issuer.to_owned(),
                        subject,
                        data.claims,
                        token.to_owned(),
                    ));
                }
                Err(error) => {
                    rejection = Some(match rejection {
                        Some(current) => prefer(current, error),
                        None => error,
                    });
                }
            }
        }
        let error = rejection.ok_or(Failure::Rejected(Reason::JwtInvalid))?;
        let reason = map_error(error.kind());
        tracing::debug!(reason = reason.as_str(), error = %error, "the token is rejected");
        Err(Failure::Rejected(reason))
    }

    /// Параметры стандартной проверки.
    fn validation(
        &self,
        algorithm: Algorithm,
        issuer: &str,
        validate_lifetime: bool,
    ) -> Validation {
        let mut validation = Validation::new(algorithm);
        validation.leeway = self.config.clock_skew().as_secs();
        validation.validate_nbf = validate_lifetime;
        validation.validate_exp = validate_lifetime;
        validation.set_issuer(&[issuer]);
        match self.config.audience() {
            Some(audience) => {
                validation.validate_aud = true;
                validation.set_audience(&[audience]);
                // Проверка аудитории включена: токен без `aud` не годится.
                validation.required_spec_claims.insert("aud".to_owned());
            }
            None => validation.validate_aud = false,
        }
        validation
    }
}

/// Ключи для проверки: по `kid` либо все, если идентификатора нет.
fn candidates<'a>(snapshot: &'a Snapshot, kid: Option<&str>) -> Vec<&'a VerificationKey> {
    match kid {
        Some(kid) => snapshot.find(kid).into_iter().collect(),
        None => snapshot.all().iter().collect(),
    }
}

/// Отказ получения ключей.
fn key_failure(error: KeyError) -> Failure {
    match error {
        KeyError::Unavailable(message) => {
            tracing::error!(error = %message, "the issuer signing keys are not available");
            Failure::Unavailable
        }
        KeyError::Cancelled => Failure::Cancelled,
    }
}

/// Разобрать payload JWT без проверки подписи.
fn payload(token: &str) -> Option<Map<String, Value>> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload = parts.next()?;
    let _signature = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Причина отказа по ошибке библиотеки.
fn map_error(kind: &ErrorKind) -> Reason {
    match kind {
        ErrorKind::ExpiredSignature => Reason::JwtExpired,
        ErrorKind::InvalidAudience => Reason::AudienceMismatch,
        ErrorKind::InvalidIssuer => Reason::IssuerUntrusted,
        _ => Reason::JwtInvalid,
    }
}

/// Выбрать более точную ошибку из нескольких ключей: срок и аудитория важнее подписи.
fn prefer(current: Error, next: Error) -> Error {
    let rank = |kind: &ErrorKind| match kind {
        ErrorKind::ExpiredSignature => 3,
        ErrorKind::InvalidAudience => 2,
        ErrorKind::InvalidIssuer => 1,
        _ => 0,
    };
    if rank(next.kind()) > rank(current.kind()) {
        next
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use http::HeaderMap;

    use super::{TokenAuthenticator, map_error};
    use crate::config::AuthConfig;
    use crate::reason::Reason;

    fn authenticator() -> TokenAuthenticator {
        let directory = tempfile::tempdir().expect("a directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "auth:\n  trustedIssuers: [https://idp.example/realms/main]\n",
        )
        .expect("a file");
        let source = redup_config::Source::directory(directory.path());
        let loaded = redup_config::load::<AuthConfig>(&source).expect("a configuration");
        TokenAuthenticator::new(&loaded.value).expect("an authenticator")
    }

    #[test]
    fn bearer_prefix_is_stripped() {
        let authenticator = authenticator();
        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            "Bearer abc.def.ghi".parse().expect("a value"),
        );
        assert_eq!(
            authenticator.extract(&headers).as_deref(),
            Some("abc.def.ghi")
        );
        headers.insert("authorization", "abc.def.ghi".parse().expect("a value"));
        assert_eq!(
            authenticator.extract(&headers).as_deref(),
            Some("abc.def.ghi")
        );
        headers.insert("authorization", "bearer abc".parse().expect("a value"));
        assert_eq!(authenticator.extract(&headers).as_deref(), Some("abc"));
    }

    #[test]
    fn missing_token_is_none() {
        let authenticator = authenticator();
        assert!(authenticator.extract(&HeaderMap::new()).is_none());
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "   ".parse().expect("a value"));
        assert!(authenticator.extract(&headers).is_none());
    }

    #[test]
    fn error_kinds_map_to_reasons() {
        assert_eq!(
            map_error(&jsonwebtoken::errors::ErrorKind::ExpiredSignature),
            Reason::JwtExpired
        );
        assert_eq!(
            map_error(&jsonwebtoken::errors::ErrorKind::InvalidAudience),
            Reason::AudienceMismatch
        );
        assert_eq!(
            map_error(&jsonwebtoken::errors::ErrorKind::InvalidToken),
            Reason::JwtInvalid
        );
    }
}
