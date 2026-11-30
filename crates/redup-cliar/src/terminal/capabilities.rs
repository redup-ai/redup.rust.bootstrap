//! Возможности терминала: пригоден ли он для футера и цвета.

use std::io::IsTerminal;

/// Переменные окружения, по которым распознаётся непрерывная интеграция.
const CI_VARIABLES: [&str; 7] = [
    "CI",
    "GITHUB_ACTIONS",
    "GITLAB_CI",
    "TF_BUILD",
    "JENKINS_URL",
    "TEAMCITY_VERSION",
    "BUILDKITE",
];

/// Определение возможностей терминала.
pub struct Capabilities;

impl Capabilities {
    /// Пригоден ли текущий стандартный вывод для статус-футера.
    pub fn footer_capable() -> bool {
        Self::footer_capable_with(std::io::stdout().is_terminal(), |name| {
            std::env::var(name).ok()
        })
    }

    /// Пригоден ли текущий стандартный вывод для цвета.
    pub fn color_capable() -> bool {
        Self::color_capable_with(std::io::stdout().is_terminal(), |name| {
            std::env::var(name).ok()
        })
    }

    /// Пригоден ли поток ошибок для цвета — журнал режима протокола идёт туда.
    pub fn stderr_color_capable() -> bool {
        Self::color_capable_with(std::io::stderr().is_terminal(), |name| {
            std::env::var(name).ok()
        })
    }

    /// Пригоден ли ввод для горячих клавиш: стандартный ввод — терминал, не `dumb` и не CI.
    pub fn input_capable() -> bool {
        Self::input_capable_with(std::io::stdin().is_terminal(), |name| {
            std::env::var(name).ok()
        })
    }

    /// Проверка пригодности ввода по заданным признакам.
    pub fn input_capable_with(
        input_is_terminal: bool,
        get_env: impl Fn(&str) -> Option<String>,
    ) -> bool {
        input_is_terminal && get_env("TERM").as_deref() != Some("dumb") && !is_ci(&get_env)
    }

    /// Проверка пригодности для футера по заданным признакам.
    ///
    /// Футер не ставится при перенаправленном выводе, терминале `dumb` и в окружении CI.
    pub fn footer_capable_with(
        output_redirected: bool,
        get_env: impl Fn(&str) -> Option<String>,
    ) -> bool {
        if output_redirected {
            return false;
        }
        if get_env("TERM").as_deref() == Some("dumb") {
            return false;
        }
        !is_ci(&get_env)
    }

    /// Проверка пригодности для цвета по заданным признакам.
    ///
    /// Цвет не включается при перенаправленном выводе, терминале `dumb`, в CI и при заданном
    /// `NO_COLOR` (непустом).
    pub fn color_capable_with(
        output_redirected: bool,
        get_env: impl Fn(&str) -> Option<String>,
    ) -> bool {
        if get_env("NO_COLOR").is_some_and(|value| !value.is_empty()) {
            return false;
        }
        Self::footer_capable_with(output_redirected, get_env)
    }
}

/// Окружение похоже на непрерывную интеграцию.
fn is_ci(get_env: &impl Fn(&str) -> Option<String>) -> bool {
    CI_VARIABLES.iter().any(|name| {
        get_env(name).is_some_and(|value| {
            !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::Capabilities;

    #[test]
    fn redirected_and_dumb_terminals_are_not_capable() {
        assert!(!Capabilities::footer_capable_with(true, |_| None));
        assert!(!Capabilities::footer_capable_with(false, |name| {
            (name == "TERM").then(|| "dumb".to_owned())
        }));
    }

    #[test]
    fn ci_environment_is_not_capable() {
        assert!(!Capabilities::footer_capable_with(false, |name| {
            (name == "CI").then(|| "true".to_owned())
        }));
        assert!(Capabilities::footer_capable_with(false, |name| {
            (name == "CI").then(|| "false".to_owned())
        }));
    }

    #[test]
    fn no_color_disables_color_only() {
        assert!(!Capabilities::color_capable_with(false, |name| {
            (name == "NO_COLOR").then(|| "1".to_owned())
        }));
        assert!(Capabilities::footer_capable_with(false, |name| {
            (name == "NO_COLOR").then(|| "1".to_owned())
        }));
    }
}
