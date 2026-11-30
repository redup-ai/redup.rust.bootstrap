//! Результат проверки токена: проверенная идентичность вызова.

use std::fmt;

use serde_json::{Map, Value};

/// Проверенная идентичность вызова.
///
/// Кладётся в расширения запроса границей gRPC или шлюзом MCP; обработчик читает её явно —
/// `request.extensions().get::<Principal>()`. Сырой токен нужен для ручного проброса в
/// не-gRPC-вызовы; в журнал он не попадает.
#[derive(Clone)]
pub struct Principal {
    issuer: String,
    subject: String,
    claims: Map<String, Value>,
    raw_token: String,
}

impl Principal {
    /// Идентичность по проверенным данным.
    pub(crate) fn new(
        issuer: String,
        subject: String,
        claims: Map<String, Value>,
        raw_token: String,
    ) -> Self {
        Self {
            issuer,
            subject,
            claims,
            raw_token,
        }
    }

    /// Издатель токена (проверенный `iss`).
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Субъект токена (`sub` как есть).
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Все claims токена для доменного маппинга.
    pub fn claims(&self) -> &Map<String, Value> {
        &self.claims
    }

    /// Claim по имени.
    pub fn claim(&self, name: &str) -> Option<&Value> {
        self.claims.get(name)
    }

    /// Исходный compact-JWT.
    pub fn raw_token(&self) -> &str {
        &self.raw_token
    }
}

impl fmt::Debug for Principal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Principal")
            .field("issuer", &self.issuer)
            .field("subject", &self.subject)
            .field("claims", &self.claims.keys().collect::<Vec<_>>())
            .field("raw_token", &"<redacted>")
            .finish()
    }
}

/// Принципал или отказ `UNAUTHENTICATED`/`AUTH_REQUIRED`.
///
/// Обработчик передаёт сюда то, что прочитал из расширений запроса, когда идентичность
/// обязательна, а метод объявлен опциональным.
///
/// # Ошибки
///
/// [`Reason::AuthRequired`](crate::Reason::AuthRequired): принципала нет.
pub fn require(principal: Option<&Principal>) -> Result<&Principal, tonic::Status> {
    principal.ok_or_else(|| crate::reason::Reason::AuthRequired.status())
}

/// Устаревшая, но подлинная идентичность просроченного токена.
///
/// Появляется только на методе с опциональной аутентификацией: подпись, издатель и аудитория
/// сошлись, срок истёк. Прав из неё не бывает — [`Principal`] в этом случае отсутствует.
/// Годится для атрибуции, когда доступ подтверждён другим фактором.
#[derive(Debug, Clone)]
pub struct ExpiredPrincipal(pub Principal);

impl ExpiredPrincipal {
    /// Идентичность просроченного токена.
    pub fn principal(&self) -> &Principal {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value};

    use super::{ExpiredPrincipal, Principal};

    fn principal() -> Principal {
        let mut claims = Map::new();
        claims.insert("role".to_owned(), Value::String("admin".to_owned()));
        Principal::new(
            "https://idp.example/realms/main".to_owned(),
            "user-1".to_owned(),
            claims,
            "header.payload.signature".to_owned(),
        )
    }

    #[test]
    fn claims_are_readable() {
        let principal = principal();
        assert_eq!(principal.issuer(), "https://idp.example/realms/main");
        assert_eq!(principal.subject(), "user-1");
        assert_eq!(
            principal.claim("role"),
            Some(&Value::String("admin".to_owned()))
        );
    }

    #[test]
    fn debug_does_not_show_the_raw_token() {
        let shown = format!("{:?}", principal());
        assert!(!shown.contains("header.payload.signature"), "{shown}");
        assert!(shown.contains("<redacted>"));
    }

    #[test]
    fn expired_identity_wraps_the_principal() {
        let expired = ExpiredPrincipal(principal());
        assert_eq!(expired.principal().subject(), "user-1");
    }

    #[test]
    fn require_rejects_an_anonymous_call() {
        let status = super::require(None).expect_err("no principal");
        assert_eq!(
            redup_bootstrap_grpc::details(&status).reason.as_deref(),
            Some("AUTH_REQUIRED")
        );
        let principal = principal();
        assert_eq!(
            super::require(Some(&principal))
                .expect("a principal")
                .subject(),
            "user-1"
        );
    }
}
