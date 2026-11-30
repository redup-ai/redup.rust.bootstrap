//! Поверхности инстанса и режимы аутентификации.

use redup_config::Config;

/// Поверхность инстанса, у которой своя настройка аутентификации.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthSurface {
    /// Слушатель gRPC.
    Grpc,
    /// Транскодер gRPC в REST.
    Transcoding,
    /// Шлюз MCP.
    Mcp,
    /// Нативный REST-порт: поверхности модулей, инфраструктурная диагностика анонимна всегда.
    Rest,
}

impl AuthSurface {
    /// Имя поверхности в конфигурации и сведениях.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grpc => "grpc",
            Self::Transcoding => "transcoding",
            Self::Mcp => "mcp",
            Self::Rest => "rest",
        }
    }
}

/// Режим аутентификации поверхности.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Config)]
pub enum SurfaceMode {
    /// Отказ блокирует запрос.
    #[default]
    Enforce,
    /// Проверка выполняется полностью, отказ только пишется в журнал и метрику.
    Shadow,
    /// Поверхность без аутентификации.
    Off,
    /// Без токена запрос анонимен; с токеном проверяется полностью, невалидный игнорируется.
    Optional,
}

impl SurfaceMode {
    /// Имя режима в конфигурации и сведениях.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enforce => "enforce",
            Self::Shadow => "shadow",
            Self::Off => "off",
            Self::Optional => "optional",
        }
    }
}
