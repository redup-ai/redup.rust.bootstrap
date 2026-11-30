//! Настройки аутентификации: секция `auth`.

use std::str::FromStr;
use std::time::Duration;

use http::header::HeaderName;
use jsonwebtoken::{Algorithm, AlgorithmFamily};
use redup_config::{Config, Report};

use crate::pattern::IssuerPattern;
use crate::surface::{AuthSurface, SurfaceMode};

/// Режимы поверхностей.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Config)]
pub struct SurfacesConfig {
    /// Слушатель gRPC.
    grpc: SurfaceMode,
    /// Транскодер gRPC в REST.
    transcoding: SurfaceMode,
    /// Шлюз MCP.
    mcp: SurfaceMode,
    /// Нативный REST-порт.
    rest: SurfaceMode,
}

impl Default for SurfacesConfig {
    fn default() -> Self {
        Self {
            grpc: SurfaceMode::Enforce,
            transcoding: SurfaceMode::Enforce,
            mcp: SurfaceMode::Enforce,
            rest: SurfaceMode::Enforce,
        }
    }
}

impl SurfacesConfig {
    /// Режим поверхности.
    pub fn mode(self, surface: AuthSurface) -> SurfaceMode {
        match surface {
            AuthSurface::Grpc => self.grpc,
            AuthSurface::Transcoding => self.transcoding,
            AuthSurface::Mcp => self.mcp,
            AuthSurface::Rest => self.rest,
        }
    }
}

/// Аутентификация входящих запросов по JWT.
///
/// Секция `auth`. Нет секции — модуль выключен и все вызовы анонимны; для публичной службы
/// секцию делают обязательной, добавляя модуль через [`redup_bootstrap::Builder::add`].
#[derive(Debug, Clone, PartialEq, Eq, Config)]
#[config(validate)]
pub struct AuthConfig {
    /// Режимы поверхностей. Непомеченная поверхность требует токен.
    surfaces: SurfacesConfig,
    /// Доверенные издатели токенов (`iss`).
    trusted_issuers: Vec<String>,
    /// Проверяемая аудитория (`aud`). `~` — проверка отключена.
    audience: Option<String>,
    /// Допустимые алгоритмы подписи.
    valid_algorithms: Vec<String>,
    /// Заголовки, в которых ищется токен.
    header_names: Vec<String>,
    /// Допуск рассинхронизации часов при проверке `exp` и `nbf`.
    clock_skew: Duration,
    /// Минимальный интервал между внеплановыми обновлениями ключей издателя.
    keys_refresh_cooldown: Duration,
    /// Методы, доступные без токена. Формат: полное имя или `служба/*`.
    anonymous_methods: Vec<String>,
    /// Методы с опциональной аутентификацией.
    optional_methods: Vec<String>,
    /// Методы со step-up.
    step_up_methods: Vec<String>,
    /// Имя claim токена с политикой step-up.
    step_up_claim: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            surfaces: SurfacesConfig::default(),
            trusted_issuers: Vec::new(),
            audience: None,
            valid_algorithms: vec!["RS256".to_owned()],
            header_names: vec!["authorization".to_owned()],
            clock_skew: Duration::ZERO,
            keys_refresh_cooldown: Duration::from_secs(30),
            anonymous_methods: Vec::new(),
            optional_methods: Vec::new(),
            step_up_methods: Vec::new(),
            step_up_claim: "step_up".to_owned(),
        }
    }
}

impl AuthConfig {
    /// Режимы поверхностей.
    pub fn surfaces(&self) -> SurfacesConfig {
        self.surfaces
    }

    /// Доверенные издатели.
    pub fn trusted_issuers(&self) -> &[String] {
        &self.trusted_issuers
    }

    /// Проверяемая аудитория.
    pub fn audience(&self) -> Option<&str> {
        self.audience.as_deref()
    }

    /// Допустимые алгоритмы подписи.
    pub fn valid_algorithms(&self) -> &[String] {
        &self.valid_algorithms
    }

    /// Заголовки с токеном.
    pub fn header_names(&self) -> &[String] {
        &self.header_names
    }

    /// Допуск рассинхронизации часов.
    pub fn clock_skew(&self) -> Duration {
        self.clock_skew
    }

    /// Пауза между внеплановыми обновлениями ключей.
    pub fn keys_refresh_cooldown(&self) -> Duration {
        self.keys_refresh_cooldown
    }

    /// Методы без токена.
    pub fn anonymous_methods(&self) -> &[String] {
        &self.anonymous_methods
    }

    /// Методы с опциональной аутентификацией.
    pub fn optional_methods(&self) -> &[String] {
        &self.optional_methods
    }

    /// Методы со step-up.
    pub fn step_up_methods(&self) -> &[String] {
        &self.step_up_methods
    }

    /// Имя claim с политикой step-up.
    pub fn step_up_claim(&self) -> &str {
        &self.step_up_claim
    }

    fn validate(&self, report: &mut Report) {
        if self.trusted_issuers.is_empty() {
            report.error(
                "trusted_issuers",
                "At least one trusted issuer is required when the 'auth' section is present.",
            );
        }
        for issuer in &self.trusted_issuers {
            match IssuerPattern::parse(issuer) {
                Ok(pattern) => {
                    if pattern.is_wildcard() && pattern.as_str().starts_with("http://") {
                        report.warning(
                            "trusted_issuers",
                            format!(
                                "Issuer pattern '{}' uses insecure http://; acceptable for dev \
                                 environments only.",
                                pattern.as_str()
                            ),
                        );
                    }
                }
                Err(error) => report.error("trusted_issuers", error),
            }
        }
        if self
            .audience
            .as_deref()
            .is_some_and(|audience| audience.trim().is_empty())
        {
            report.error(
                "audience",
                "The audience must not be empty; use ~ to disable it.",
            );
        }
        if self.valid_algorithms.is_empty() {
            report.error(
                "valid_algorithms",
                "At least one signature algorithm is required.",
            );
        }
        for algorithm in &self.valid_algorithms {
            match Algorithm::from_str(algorithm) {
                Ok(algorithm) if algorithm.family() == AlgorithmFamily::Rsa => {}
                Ok(_) => report.error(
                    "valid_algorithms",
                    format!("The algorithm '{algorithm}' is not supported: only RSA signatures."),
                ),
                Err(_) => report.error(
                    "valid_algorithms",
                    format!("The algorithm '{algorithm}' is unknown."),
                ),
            }
        }
        if self.header_names.is_empty() {
            report.error("header_names", "At least one header name is required.");
        }
        for name in &self.header_names {
            if HeaderName::from_bytes(name.as_bytes()).is_err() {
                report.error(
                    "header_names",
                    format!("'{name}' is not a valid HTTP header name."),
                );
            }
        }
        if self.keys_refresh_cooldown < Duration::from_secs(1) {
            report.error(
                "keys_refresh_cooldown",
                "The keys refresh cooldown must be at least 1 second.",
            );
        }
        if self.step_up_claim.trim().is_empty() {
            report.error("step_up_claim", "The step-up claim name must not be empty.");
        }
        validate_methods(report, "anonymous_methods", &self.anonymous_methods);
        validate_methods(report, "optional_methods", &self.optional_methods);
        validate_methods(report, "step_up_methods", &self.step_up_methods);
    }
}

/// Записи списков методов: полное имя либо `служба/*`.
fn validate_methods(report: &mut Report, field: &str, entries: &[String]) {
    for entry in entries {
        let name = entry.trim().trim_start_matches('/');
        if name.is_empty() {
            report.error(field, "A method entry must not be empty.");
            continue;
        }
        if name.contains(char::is_whitespace) {
            report.error(
                field,
                format!("The method entry '{entry}' contains whitespace."),
            );
            continue;
        }
        if name.contains('*') && !name.ends_with("/*") {
            report.error(
                field,
                format!(
                    "The method entry '{entry}' is invalid: '*' is allowed only as 'service/*'."
                ),
            );
        }
        if name == "/*" {
            report.error(
                field,
                format!("The method entry '{entry}' must name a service before '/*'."),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AuthConfig, SurfacesConfig};
    use crate::surface::{AuthSurface, SurfaceMode};

    #[test]
    fn defaults_are_fail_closed() {
        let config = AuthConfig::default();
        for surface in [
            AuthSurface::Grpc,
            AuthSurface::Transcoding,
            AuthSurface::Mcp,
            AuthSurface::Rest,
        ] {
            assert_eq!(config.surfaces().mode(surface), SurfaceMode::Enforce);
        }
        assert_eq!(config.valid_algorithms(), ["RS256"]);
        assert_eq!(config.header_names(), ["authorization"]);
        assert_eq!(config.step_up_claim(), "step_up");
        assert_eq!(config.keys_refresh_cooldown().as_secs(), 30);
    }

    #[test]
    fn surface_modes_are_read_from_the_section() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "auth:\n\
             \x20 trustedIssuers: [https://idp.example/realms/main]\n\
             \x20 surfaces:\n\
             \x20   grpc: \"off\"\n\
             \x20   transcoding: optional\n",
        )
        .expect("the configuration file");
        let source = redup_config::Source::directory(directory.path());
        let loaded = redup_config::load::<AuthConfig>(&source).expect("a configuration");
        let config = loaded.value;
        assert_eq!(config.surfaces().mode(AuthSurface::Grpc), SurfaceMode::Off);
        assert_eq!(
            config.surfaces().mode(AuthSurface::Transcoding),
            SurfaceMode::Optional
        );
        assert_eq!(
            config.surfaces().mode(AuthSurface::Mcp),
            SurfaceMode::Enforce
        );
        assert_eq!(
            SurfacesConfig::default().mode(AuthSurface::Rest),
            SurfaceMode::Enforce
        );
    }

    #[test]
    fn invalid_algorithms_are_reported() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "auth:\n\
             \x20 trustedIssuers: [https://idp.example/realms/main]\n\
             \x20 validAlgorithms: [HS256]\n",
        )
        .expect("the configuration file");
        let source = redup_config::Source::directory(directory.path());
        let error = redup_config::load::<AuthConfig>(&source).expect_err("an error");
        let text = error.to_string();
        assert!(text.contains("validAlgorithms"), "{text}");
    }

    #[test]
    fn wildcard_outside_the_last_segment_is_reported() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "auth:\n  trustedIssuers: [\"https://idp.example/*/main\"]\n",
        )
        .expect("the configuration file");
        let source = redup_config::Source::directory(directory.path());
        let error = redup_config::load::<AuthConfig>(&source).expect_err("an error");
        assert!(error.to_string().contains("trustedIssuers"));
    }
}
