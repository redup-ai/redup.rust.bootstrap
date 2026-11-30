//! Локальный издатель для тестов служб: подписывает токены и отдаёт discovery и JWKS.

// Ключ создаётся при запуске, а неразбираемые данные — ошибка теста, поэтому паники здесь уместны.
#![allow(clippy::expect_used, clippy::panic)]

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rsa::PrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::sha2::Sha256;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Ошибка запуска локального издателя.
#[derive(Debug)]
pub struct TestIssuerError {
    message: String,
}

impl TestIssuerError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for TestIssuerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TestIssuerError {}

/// Локальный издатель токенов на `127.0.0.1`.
///
/// Держит сервер discovery/JWKS живым, пока живёт значение. Ключ подписи создаётся при запуске:
/// в репозитории его нет, и он не годится ни для чего, кроме тестов.
pub struct TestIssuer {
    issuer: String,
    key: PrivateKey,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl TestIssuer {
    /// Запустить издателя на свободном порту.
    ///
    /// # Ошибки
    ///
    /// Ключ подписи не создался или слушатель не занял порт.
    pub async fn start() -> Result<Self, TestIssuerError> {
        let key = PrivateKey::new(&mut rand::rng(), 2048).map_err(|error| {
            TestIssuerError::new(format!("the test signing key is not created: {error}"))
        })?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|error| {
                TestIssuerError::new(format!("the test issuer is not bound: {error}"))
            })?;
        let address: SocketAddr = listener
            .local_addr()
            .map_err(|error| TestIssuerError::new(format!("the test issuer address: {error}")))?;
        let issuer = format!("http://{address}");
        let state = Arc::new(Keys {
            issuer: issuer.clone(),
            modulus: encode(&key.n().to_be_bytes_trimmed_vartime()),
            exponent: encode(&key.e().to_be_bytes_trimmed_vartime()),
        });
        let router = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/jwks", get(jwks))
            .with_state(state);
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move { token.cancelled().await })
                .await;
        });
        Ok(Self {
            issuer,
            key,
            shutdown,
            task,
        })
    }

    /// Адрес издателя для `trustedIssuers`.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Токен с claims `claims`. `iss`, `sub`, `exp`, `nbf` и `iat` дополняются, если их нет.
    ///
    /// # Паника
    ///
    /// `claims` не объект: это ошибка теста, а не сценария.
    pub fn token(&self, claims: Value) -> String {
        let mut claims = match claims {
            Value::Object(claims) => claims,
            _ => panic!("the token claims must be an object"),
        };
        let now = now();
        claims
            .entry("iss")
            .or_insert_with(|| Value::String(self.issuer.clone()));
        claims
            .entry("sub")
            .or_insert_with(|| Value::String("test-user".to_owned()));
        claims.entry("iat").or_insert_with(|| Value::from(now));
        claims.entry("nbf").or_insert_with(|| Value::from(now - 1));
        claims
            .entry("exp")
            .or_insert_with(|| Value::from(now + 3600));
        let header = encode(
            &serde_json::to_vec(&json!({"alg": "RS256", "kid": KID, "typ": "JWT"}))
                .expect("the test header is written"),
        );
        let payload = encode(
            &serde_json::to_vec(&Value::Object(claims)).expect("the test claims are written"),
        );
        let message = format!("{header}.{payload}");
        let signing = SigningKey::<Sha256>::new(self.key.clone());
        let signature: rsa::pkcs1v15::Signature = signing.sign(message.as_bytes());
        format!("{message}.{}", encode(&signature.to_bytes()))
    }

    /// Токен субъекта `subject` с умолчаниями.
    pub fn token_for(&self, subject: &str) -> String {
        self.token(json!({"sub": subject}))
    }
}

impl Drop for TestIssuer {
    fn drop(&mut self) {
        self.shutdown.cancel();
        self.task.abort();
    }
}

/// Состояние HTTP-службы издателя.
struct Keys {
    issuer: String,
    modulus: String,
    exponent: String,
}

/// Документ discovery.
async fn discovery(State(keys): State<Arc<Keys>>) -> ([(&'static str, &'static str); 1], String) {
    let body = json!({
        "issuer": keys.issuer,
        "jwks_uri": format!("{}/jwks", keys.issuer),
    });
    (
        [("content-type", "application/json; charset=utf-8")],
        body.to_string(),
    )
}

/// Набор ключей JWKS.
async fn jwks(State(keys): State<Arc<Keys>>) -> ([(&'static str, &'static str); 1], String) {
    let body = json!({
        "keys": [{
            "kty": "RSA",
            "kid": KID,
            "use": "sig",
            "alg": "RS256",
            "n": keys.modulus,
            "e": keys.exponent,
        }],
    });
    (
        [("content-type", "application/json; charset=utf-8")],
        body.to_string(),
    )
}

/// Идентификатор тестового ключа.
const KID: &str = "test";

/// Base64url без выравнивания.
fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Текущее время в секундах Unix.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
