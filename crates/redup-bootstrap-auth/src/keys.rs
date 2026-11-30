//! Ключи издателя: discovery, JWKS, срок жизни кэша и обновление по неизвестному `kid`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use jsonwebtoken::DecodingKey;
use jsonwebtoken::jwk::{AlgorithmParameters, JwkSet, PublicKeyUse};
use serde::Deserialize;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

/// Срок жизни набора ключей: после него discovery и JWKS запрашиваются заново.
const KEY_TTL: Duration = Duration::from_secs(300);

/// Предел ожидания ответа издателя.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Предел размера документа discovery или JWKS.
const BODY_LIMIT: usize = 1024 * 1024;

/// Ошибка получения ключей.
#[derive(Debug)]
pub(crate) enum KeyError {
    /// Издатель недоступен или ответил не тем, что нужно.
    Unavailable(String),
    /// Вызов отменён.
    Cancelled,
}

impl fmt::Display for KeyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(message) => formatter.write_str(message),
            Self::Cancelled => formatter.write_str("the key request is cancelled"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Кэш ключей по издателям.
pub(crate) struct KeyRegistry {
    client: reqwest::Client,
    cooldown: Duration,
    issuers: Mutex<HashMap<String, Arc<IssuerSlot>>>,
}

/// Состояние одного издателя: снимок ключей, замок загрузки и время последнего обновления.
struct IssuerSlot {
    snapshot: RwLock<Option<Arc<Snapshot>>>,
    fetch: AsyncMutex<()>,
    last_forced: Mutex<Option<Instant>>,
}

/// Набор проверочных ключей издателя.
pub(crate) struct Snapshot {
    keys: Vec<VerificationKey>,
    fetched: Instant,
}

/// Ключ с необязательным `kid`.
pub(crate) struct VerificationKey {
    pub(crate) kid: Option<String>,
    pub(crate) key: DecodingKey,
}

/// Документ discovery OpenID Connect.
#[derive(Deserialize)]
struct Discovery {
    jwks_uri: String,
}

impl KeyRegistry {
    /// Реестр с паузой между внеплановыми обновлениями `cooldown`.
    ///
    /// # Ошибки
    ///
    /// HTTP-клиент не создался.
    pub(crate) fn new(cooldown: Duration) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(|error| format!("the authentication HTTP client is not created: {error}"))?;
        Ok(Self {
            client,
            cooldown,
            issuers: Mutex::new(HashMap::new()),
        })
    }

    /// Ключи издателя. Свежий снимок отдаётся без запроса; устаревший обновляется, а при
    /// недоступности издателя остаётся в работе — служба со свежим кэшем работоспособна.
    ///
    /// # Ошибки
    ///
    /// [`KeyError::Unavailable`] — ключей нет и получить их не удалось; [`KeyError::Cancelled`] —
    /// вызов отменён.
    pub(crate) async fn keys(
        &self,
        issuer: &str,
        cancel: &CancellationToken,
    ) -> Result<Arc<Snapshot>, KeyError> {
        let slot = self.slot(issuer);
        if let Some(snapshot) = read_snapshot(&slot)
            && snapshot.fetched.elapsed() < KEY_TTL
        {
            return Ok(snapshot);
        }
        self.load(issuer, &slot, cancel, false).await
    }

    /// Внеплановое обновление после токена с неизвестным `kid`. Обновление выполняется не чаще
    /// паузы `cooldown`: иначе поток чужих токенов устроил бы шторм запросов к издателю.
    ///
    /// # Ошибки
    ///
    /// [`KeyError::Unavailable`] — ключей нет и получить их не удалось; [`KeyError::Cancelled`] —
    /// вызов отменён.
    pub(crate) async fn refresh(
        &self,
        issuer: &str,
        cancel: &CancellationToken,
    ) -> Result<Arc<Snapshot>, KeyError> {
        let slot = self.slot(issuer);
        {
            let mut last = lock(&slot.last_forced);
            if last.is_some_and(|time| time.elapsed() < self.cooldown) {
                return read_snapshot(&slot).ok_or_else(|| {
                    KeyError::Unavailable(format!(
                        "the signing keys of the issuer '{issuer}' are not available"
                    ))
                });
            }
            *last = Some(Instant::now());
        }
        self.load(issuer, &slot, cancel, true).await
    }

    /// Загрузить снимок: вызывается под замком одного издателя; при ошибке остаётся текущий.
    async fn load(
        &self,
        issuer: &str,
        slot: &Arc<IssuerSlot>,
        cancel: &CancellationToken,
        force: bool,
    ) -> Result<Arc<Snapshot>, KeyError> {
        let _loading = slot.fetch.lock().await;
        if !force
            && let Some(snapshot) = read_snapshot(slot)
            && snapshot.fetched.elapsed() < KEY_TTL
        {
            return Ok(snapshot);
        }
        match self.fetch(issuer, cancel).await {
            Ok(snapshot) => {
                let snapshot = Arc::new(snapshot);
                *write_snapshot(slot) = Some(Arc::clone(&snapshot));
                Ok(snapshot)
            }
            Err(KeyError::Cancelled) => Err(KeyError::Cancelled),
            Err(error) => {
                if let Some(current) = read_snapshot(slot) {
                    tracing::warn!(
                        issuer,
                        error = %error,
                        "the issuer keys are not refreshed; the cached keys are used"
                    );
                    Ok(current)
                } else {
                    Err(error)
                }
            }
        }
    }

    /// Запросить discovery и JWKS и собрать набор ключей.
    async fn fetch(&self, issuer: &str, cancel: &CancellationToken) -> Result<Snapshot, KeyError> {
        let discovery_url = format!(
            "{}/.well-known/openid-configuration",
            issuer.trim_end_matches('/')
        );
        let discovery: Discovery = self.get_json(&discovery_url, cancel).await?;
        let jwks_uri = absolute_http(&discovery.jwks_uri).ok_or_else(|| {
            KeyError::Unavailable(format!(
                "the discovery document of '{issuer}' has no absolute jwks_uri"
            ))
        })?;
        let jwks: JwkSet = self.get_json(&jwks_uri, cancel).await?;
        let mut keys = Vec::new();
        for jwk in jwks.keys {
            if !matches!(jwk.algorithm, AlgorithmParameters::RSA(_)) {
                continue;
            }
            if matches!(jwk.common.public_key_use, Some(PublicKeyUse::Encryption)) {
                continue;
            }
            let Ok(key) = DecodingKey::from_jwk(&jwk) else {
                continue;
            };
            keys.push(VerificationKey {
                kid: jwk.common.key_id.clone(),
                key,
            });
        }
        if keys.is_empty() {
            return Err(KeyError::Unavailable(format!(
                "the issuer '{issuer}' has no RSA signing keys"
            )));
        }
        Ok(Snapshot {
            keys,
            fetched: Instant::now(),
        })
    }

    /// Запрос JSON-документа с ограничениями и отменой.
    async fn get_json<T>(&self, url: &str, cancel: &CancellationToken) -> Result<T, KeyError>
    where
        T: serde::de::DeserializeOwned,
    {
        let response = tokio::select! {
            _ = cancel.cancelled() => return Err(KeyError::Cancelled),
            response = self.client.get(url).send() => response.map_err(|error| {
                KeyError::Unavailable(format!("'{url}' is not fetched: {error}"))
            })?,
        };
        if !response.status().is_success() {
            return Err(KeyError::Unavailable(format!(
                "'{url}' is answered with {}",
                response.status()
            )));
        }
        let bytes = tokio::select! {
            _ = cancel.cancelled() => return Err(KeyError::Cancelled),
            bytes = response.bytes() => bytes.map_err(|error| {
                KeyError::Unavailable(format!("'{url}' is not read: {error}"))
            })?,
        };
        if bytes.len() > BODY_LIMIT {
            return Err(KeyError::Unavailable(format!(
                "'{url}' is larger than {BODY_LIMIT} bytes"
            )));
        }
        serde_json::from_slice(&bytes).map_err(|error| {
            KeyError::Unavailable(format!("'{url}' is not a JSON document: {error}"))
        })
    }

    /// Состояние издателя из реестра.
    fn slot(&self, issuer: &str) -> Arc<IssuerSlot> {
        let mut issuers = lock(&self.issuers);
        Arc::clone(issuers.entry(issuer.to_owned()).or_insert_with(|| {
            Arc::new(IssuerSlot {
                snapshot: RwLock::new(None),
                fetch: AsyncMutex::new(()),
                last_forced: Mutex::new(None),
            })
        }))
    }
}

impl Snapshot {
    /// Ключ по идентификатору; `None` — идентификатора нет в наборе.
    pub(crate) fn find(&self, kid: &str) -> Option<&VerificationKey> {
        self.keys.iter().find(|key| key.kid.as_deref() == Some(kid))
    }

    /// Все ключи набора.
    pub(crate) fn all(&self) -> &[VerificationKey] {
        &self.keys
    }
}

/// Абсолютный http(s)-адрес.
fn absolute_http(text: &str) -> Option<String> {
    let url = reqwest::Url::parse(text).ok()?;
    match url.scheme() {
        "http" | "https" => Some(url.to_string()),
        _ => None,
    }
}

fn read_snapshot(slot: &IssuerSlot) -> Option<Arc<Snapshot>> {
    slot.snapshot
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn write_snapshot(slot: &IssuerSlot) -> std::sync::RwLockWriteGuard<'_, Option<Arc<Snapshot>>> {
    slot.snapshot
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
