//! Правила методов: анонимные, опциональные и step-up.

use std::collections::{HashMap, HashSet};

use redup_stubgen_runtime::{AuthKind, AuthMarker};

use crate::config::AuthConfig;

/// Решение по методу.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Decision {
    /// Вызов без аутентификации.
    pub(crate) anonymous: bool,
    /// Без токена — анонимный, с токеном — проверка.
    pub(crate) optional: bool,
    /// Требуется свежая повторная аутентификация; сильнее прочих правил.
    pub(crate) step_up: bool,
}

/// Правила методов из конфигурации и proto-маркеров.
#[derive(Debug, Default, Clone)]
pub(crate) struct Rules {
    anonymous_methods: HashSet<String>,
    anonymous_services: HashSet<String>,
    optional_methods: HashSet<String>,
    optional_services: HashSet<String>,
    step_up_methods: HashSet<String>,
    step_up_services: HashSet<String>,
    manifest_anonymous: HashSet<String>,
    manifest_optional: HashSet<String>,
    manifest_step_up: HashSet<String>,
}

impl Rules {
    /// Собрать правила. `grpc.health.v1.Health` анонимен всегда: нативные gRPC-пробы кубера
    /// ходят без токенов.
    ///
    /// # Ошибки
    ///
    /// У метода два разных proto-маркера аутентификации.
    pub(crate) fn build(config: &AuthConfig, markers: &[AuthMarker]) -> Result<Self, String> {
        let mut rules = Self::default();
        rules
            .anonymous_services
            .insert("grpc.health.v1.Health".to_owned());
        collect(
            config.anonymous_methods(),
            &mut rules.anonymous_methods,
            &mut rules.anonymous_services,
        );
        collect(
            config.optional_methods(),
            &mut rules.optional_methods,
            &mut rules.optional_services,
        );
        collect(
            config.step_up_methods(),
            &mut rules.step_up_methods,
            &mut rules.step_up_services,
        );

        let mut seen: HashMap<String, AuthKind> = HashMap::new();
        for marker in markers {
            let method = normalize(marker.method);
            if let Some(previous) = seen.insert(method.clone(), marker.kind)
                && previous != marker.kind
            {
                return Err(format!(
                    "the method '{}' has two authentication markers",
                    marker.method
                ));
            }
            match marker.kind {
                AuthKind::Anonymous => {
                    rules.manifest_anonymous.insert(method);
                }
                AuthKind::Optional => {
                    rules.manifest_optional.insert(method);
                }
                AuthKind::StepUp => {
                    rules.manifest_step_up.insert(method);
                }
            }
        }
        Ok(rules)
    }

    /// Решение по методу полного gRPC-пути.
    pub(crate) fn classify(&self, method: &str) -> Decision {
        let method = normalize(method);
        let step_up = matches(&method, &self.step_up_methods, &self.step_up_services)
            || self.manifest_step_up.contains(&method);
        let anonymous = !step_up
            && (matches(&method, &self.anonymous_methods, &self.anonymous_services)
                || self.manifest_anonymous.contains(&method));
        let optional = !step_up
            && !anonymous
            && (matches(&method, &self.optional_methods, &self.optional_services)
                || self.manifest_optional.contains(&method));
        Decision {
            anonymous,
            optional,
            step_up,
        }
    }

    /// Число методов в правилах: анонимные, опциональные, step-up — для сведений.
    pub(crate) fn counts(&self) -> (usize, usize, usize) {
        (
            self.anonymous_methods.len()
                + self.anonymous_services.len()
                + self.manifest_anonymous.len(),
            self.optional_methods.len()
                + self.optional_services.len()
                + self.manifest_optional.len(),
            self.step_up_methods.len() + self.step_up_services.len() + self.manifest_step_up.len(),
        )
    }
}

/// Разложить записи конфигурации на точные методы и службы целиком.
fn collect(entries: &[String], methods: &mut HashSet<String>, services: &mut HashSet<String>) {
    for entry in entries {
        let entry = normalize(entry);
        if let Some(service) = entry.strip_suffix("/*") {
            if !service.is_empty() {
                services.insert(service.to_owned());
            }
        } else if !entry.is_empty() {
            methods.insert(entry);
        }
    }
}

/// Метод в списке: точное имя или вся служба.
fn matches(method: &str, methods: &HashSet<String>, services: &HashSet<String>) -> bool {
    if methods.contains(method) {
        return true;
    }
    method
        .rsplit_once('/')
        .is_some_and(|(service, _)| services.contains(service))
}

/// Имя без ведущего `/`.
fn normalize(method: &str) -> String {
    method.trim().trim_start_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use redup_stubgen_runtime::{AuthKind, AuthMarker};

    use super::Rules;
    use crate::config::AuthConfig;

    fn config() -> AuthConfig {
        let directory = tempfile::tempdir().expect("a directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "auth:\n\
             \x20 trustedIssuers: [https://idp.example/realms/main]\n\
             \x20 anonymousMethods: [trial.v1.Trial/ProbeId, \"other.Service/*\"]\n\
             \x20 optionalMethods: [trial.v1.Trial/ProbeHash]\n\
             \x20 stepUpMethods: [trial.v1.Trial/StepUpProbe]\n",
        )
        .expect("a file");
        let source = redup_config::Source::directory(directory.path());
        redup_config::load::<AuthConfig>(&source)
            .expect("a configuration")
            .value
    }

    #[test]
    fn config_entries_and_wildcards_are_matched() {
        let rules = Rules::build(&config(), &[]).expect("rules");
        assert!(rules.classify("/trial.v1.Trial/ProbeId").anonymous);
        assert!(rules.classify("/other.Service/Any").anonymous);
        assert!(rules.classify("/trial.v1.Trial/ProbeHash").optional);
        assert!(rules.classify("/trial.v1.Trial/StepUpProbe").step_up);
        let ordinary = rules.classify("/trial.v1.Trial/UniCalling");
        assert!(!ordinary.anonymous && !ordinary.optional && !ordinary.step_up);
    }

    #[test]
    fn health_is_anonymous_always() {
        let rules = Rules::build(&config(), &[]).expect("rules");
        assert!(rules.classify("/grpc.health.v1.Health/Check").anonymous);
    }

    #[test]
    fn step_up_is_stronger_than_anonymous_and_optional() {
        let rules = Rules::build(&config(), &[]).expect("rules");
        let decision = rules.classify("/other.Service/Any");
        assert!(decision.anonymous);
        let markers = [AuthMarker {
            method: "/other.Service/Any",
            kind: AuthKind::StepUp,
        }];
        let rules = Rules::build(&config(), &markers).expect("rules");
        let decision = rules.classify("/other.Service/Any");
        assert!(decision.step_up && !decision.anonymous && !decision.optional);
    }

    #[test]
    fn two_markers_on_one_method_are_an_error() {
        let markers = [
            AuthMarker {
                method: "/trial.v1.Trial/UniCalling",
                kind: AuthKind::Anonymous,
            },
            AuthMarker {
                method: "/trial.v1.Trial/UniCalling",
                kind: AuthKind::Optional,
            },
        ];
        let error = Rules::build(&config(), &markers).expect_err("a conflict");
        assert!(error.contains("two authentication markers"));
    }
}
