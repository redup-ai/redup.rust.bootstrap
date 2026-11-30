//! Настройки шлюза MCP.

use std::time::Duration;

use redup_config::{Config, Report};

/// Порт gRPC по умолчанию: шлюз не может занять его.
const GRPC_PORT: u16 = 4200;

/// Шлюз MCP: слушатель, публикация инструментов и предел вызова.
///
/// Секция `mcp`. Нет секции — шлюз выключен.
#[derive(Debug, Clone, PartialEq, Eq, Config)]
#[config(validate)]
pub struct McpConfig {
    /// Адрес, на котором слушатель принимает соединения.
    host: String,
    /// Порт слушателя. Ноль — свободный порт, выбранный операционной системой.
    port: u16,
    /// Публиковать изменяющие инструменты. Без принудительной аутентификации изменяющие
    /// инструменты скрыты; это правило ослабляется только здесь, с предупреждением.
    allow_mutations: bool,
    /// Имя сервера MCP. `~` — имя службы.
    server_name: Option<String>,
    /// Группы инструментов. `~` — все привязанные группы.
    groups: Option<Vec<String>>,
    /// Имена инструментов. `~` — все инструменты выбранных групп.
    tools: Option<Vec<String>>,
    /// Предел вызова инструмента. `~` — без предела: действуют штатные таймауты исходящих вызовов.
    call_timeout: Option<Duration>,
    /// Разрешённые значения заголовка `Host`. `~` — без проверки: за шлюзом стоит ingress.
    allowed_hosts: Option<Vec<String>>,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_owned(),
            port: 8082,
            allow_mutations: false,
            server_name: None,
            groups: None,
            tools: None,
            call_timeout: None,
            allowed_hosts: None,
        }
    }
}

impl McpConfig {
    /// Адрес слушателя.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт слушателя.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Публикуются ли изменяющие инструменты.
    pub fn allow_mutations(&self) -> bool {
        self.allow_mutations
    }

    /// Имя сервера MCP.
    pub fn server_name(&self) -> Option<&str> {
        self.server_name.as_deref()
    }

    /// Группы инструментов.
    pub fn groups(&self) -> Option<&[String]> {
        self.groups.as_deref()
    }

    /// Имена инструментов.
    pub fn tools(&self) -> Option<&[String]> {
        self.tools.as_deref()
    }

    /// Предел вызова инструмента.
    pub fn call_timeout(&self) -> Option<Duration> {
        self.call_timeout
    }

    /// Разрешённые значения заголовка `Host`.
    pub fn allowed_hosts(&self) -> Option<&[String]> {
        self.allowed_hosts.as_deref()
    }

    fn validate(&self, report: &mut Report) {
        if self.host.trim().is_empty() {
            report.error("host", "The MCP listener host must not be empty.");
        }
        if self.port == GRPC_PORT {
            report.error(
                "port",
                "The MCP port cannot be the default gRPC port 4200; choose another port.",
            );
        }
        if self.server_name.as_deref().is_some_and(str::is_empty) {
            report.error("server_name", "The MCP server name must not be empty.");
        }
        if let Some(groups) = &self.groups {
            empty_names(report, "groups", "group", groups);
        }
        if let Some(tools) = &self.tools {
            empty_names(report, "tools", "tool", tools);
        }
        if let Some(hosts) = &self.allowed_hosts {
            empty_names(report, "allowed_hosts", "host", hosts);
        }
        if self.call_timeout.is_some_and(|timeout| timeout.is_zero()) {
            report.error("call_timeout", "The tool call timeout must be positive.");
        }
    }
}

/// Имена в списке непустые.
fn empty_names(report: &mut Report, field: &str, what: &str, names: &[String]) {
    if names.iter().any(String::is_empty) {
        report.error(field, format!("The {what} names must not be empty."));
    }
}

#[cfg(test)]
mod tests {
    use redup_config::{Source, load};

    use super::McpConfig;

    #[test]
    fn defaults_apply_without_a_section() {
        let config = McpConfig::default();
        assert_eq!(config.host(), "0.0.0.0");
        assert_eq!(config.port(), 8082);
        assert!(!config.allow_mutations());
        assert!(config.groups().is_none());
        assert!(config.call_timeout().is_none());
    }

    #[test]
    fn section_is_read() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            directory.path().join("config.yaml"),
            "mcp:\n\
             \x20 host: 127.0.0.1\n\
             \x20 port: 18082\n\
             \x20 allowMutations: true\n\
             \x20 serverName: gate\n\
             \x20 groups: [trial]\n\
             \x20 tools: [echo]\n\
             \x20 callTimeout: 5s\n",
        )
        .expect("the configuration file");
        let source = Source::directory(directory.path());
        let loaded = load::<McpConfig>(&source).expect("the configuration is accepted");
        let config = loaded.value;
        assert_eq!(config.host(), "127.0.0.1");
        assert_eq!(config.port(), 18082);
        assert!(config.allow_mutations());
        assert_eq!(config.server_name(), Some("gate"));
        assert_eq!(config.groups(), Some(&["trial".to_owned()][..]));
        assert_eq!(config.call_timeout().map(|time| time.as_secs()), Some(5));
    }

    #[test]
    fn grpc_port_is_rejected() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(directory.path().join("config.yaml"), "mcp:\n  port: 4200\n")
            .expect("the configuration file");
        let source = Source::directory(directory.path());
        let error = load::<McpConfig>(&source).expect_err("the port is rejected");
        assert!(error.to_string().contains("4200"));
    }
}
