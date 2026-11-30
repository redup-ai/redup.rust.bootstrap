//! Общее состояние аутентификации: настройки, проверка токенов, правила и метрики.

use std::sync::RwLock;

use crate::config::AuthConfig;
use crate::metrics::Metrics;
use crate::principal::Principal;
use crate::reason::Reason;
use crate::rules::{Decision, Rules};
use crate::step_up::StepUp;
use crate::surface::{AuthSurface, SurfaceMode};
use crate::token::TokenAuthenticator;

/// Состояние слоя аутентификации.
pub(crate) struct AuthState {
    config: AuthConfig,
    authenticator: TokenAuthenticator,
    step_up: StepUp,
    rules: RwLock<Rules>,
    metrics: Metrics,
}

impl AuthState {
    /// Состояние по настройкам; правила до запуска модуля пусты.
    ///
    /// # Ошибки
    ///
    /// Настройки не разбираются или HTTP-клиент не создаётся.
    pub(crate) fn new(config: AuthConfig, metrics: Metrics) -> Result<Self, String> {
        let authenticator = TokenAuthenticator::new(&config)?;
        let step_up = StepUp::new(config.step_up_claim(), config.clock_skew());
        Ok(Self {
            config,
            authenticator,
            step_up,
            rules: RwLock::new(Rules::default()),
            metrics,
        })
    }

    /// Настройки.
    pub(crate) fn config(&self) -> &AuthConfig {
        &self.config
    }

    /// Проверка токенов.
    pub(crate) fn authenticator(&self) -> &TokenAuthenticator {
        &self.authenticator
    }

    /// Метрики.
    pub(crate) fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// Режим поверхности.
    pub(crate) fn mode(&self, surface: AuthSurface) -> SurfaceMode {
        self.config.surfaces().mode(surface)
    }

    /// Поставить правила методов.
    pub(crate) fn set_rules(&self, rules: Rules) {
        *self
            .rules
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = rules;
    }

    /// Решение по методу.
    pub(crate) fn classify(&self, method: &str) -> Decision {
        self.rules
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .classify(method)
    }

    /// Проверить step-up.
    pub(crate) fn check_step_up(&self, principal: &Principal, method: &str) -> Result<(), Reason> {
        self.step_up.check(principal, method)
    }

    /// Число методов по категориям для сведений модуля.
    pub(crate) fn counts(&self) -> (usize, usize, usize) {
        self.rules
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .counts()
    }
}
