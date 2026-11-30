//! Режим шифрования соединения.

use redup_config::Config;
use sqlx::postgres::PgSslMode;

/// Режим TLS соединения с PostgreSQL (поле `sql.sslMode`).
///
/// Значения повторяют режимы драйвера: `disable`, `allow`, `prefer`, `require`, `verifyCa`,
/// `verifyFull`. `prefer` — умолчание: шифрование используется, если сервер его поддерживает.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub enum SqlSslMode {
    /// Шифрование не используется.
    Disable,
    /// Открытый текст, шифрование — только если сервер его требует.
    Allow,
    /// Шифрование, если сервер его поддерживает; иначе открытый текст.
    #[default]
    Prefer,
    /// Шифрование обязательно, сертификат не проверяется.
    Require,
    /// Шифрование обязательно, проверяется цепочка сертификатов.
    VerifyCa,
    /// Шифрование обязательно, проверяются цепочка и имя узла.
    VerifyFull,
}

impl SqlSslMode {
    pub(crate) fn as_pg(self) -> PgSslMode {
        match self {
            Self::Disable => PgSslMode::Disable,
            Self::Allow => PgSslMode::Allow,
            Self::Prefer => PgSslMode::Prefer,
            Self::Require => PgSslMode::Require,
            Self::VerifyCa => PgSslMode::VerifyCa,
            Self::VerifyFull => PgSslMode::VerifyFull,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SqlSslMode;

    #[test]
    fn every_mode_maps_to_the_driver() {
        for mode in [
            SqlSslMode::Disable,
            SqlSslMode::Allow,
            SqlSslMode::Prefer,
            SqlSslMode::Require,
            SqlSslMode::VerifyCa,
            SqlSslMode::VerifyFull,
        ] {
            let _ = mode.as_pg();
        }
        assert_eq!(SqlSslMode::default(), SqlSslMode::Prefer);
    }
}
