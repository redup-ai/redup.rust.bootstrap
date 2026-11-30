//! Причины отказов аутентификации: машиночитаемый код и текст для пользователя.

use redup_bootstrap_grpc::Error;
use tonic::Code;

/// Причина отказа аутентификации.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Заголовок с токеном не предъявлен.
    AuthHeaderMissing,
    /// Токен не разбирается или подпись не сошлась.
    JwtInvalid,
    /// Токен просрочен.
    JwtExpired,
    /// Издатель токена не входит в список доверенных.
    IssuerUntrusted,
    /// Аудитория токена не совпала.
    AudienceMismatch,
    /// Нужна свежая повторная аутентификация.
    StepUpRequired,
    /// Политика step-up в токене не разбирается.
    StepUpPolicyInvalid,
    /// Ключи издателя недоступны.
    AuthKeysUnavailable,
    /// Принципал нужен методу, но вызов анонимный.
    AuthRequired,
}

impl Reason {
    /// Код причины.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthHeaderMissing => "AUTH_HEADER_MISSING",
            Self::JwtInvalid => "JWT_INVALID",
            Self::JwtExpired => "JWT_EXPIRED",
            Self::IssuerUntrusted => "ISSUER_UNTRUSTED",
            Self::AudienceMismatch => "AUDIENCE_MISMATCH",
            Self::StepUpRequired => "STEP_UP_REQUIRED",
            Self::StepUpPolicyInvalid => "STEP_UP_POLICY_INVALID",
            Self::AuthKeysUnavailable => "AUTH_KEYS_UNAVAILABLE",
            Self::AuthRequired => "AUTH_REQUIRED",
        }
    }

    /// Публичный текст отказа.
    pub fn message(self) -> &'static str {
        match self {
            Self::StepUpRequired => "Re-authentication is required.",
            Self::StepUpPolicyInvalid => "The step-up policy in the token is malformed.",
            Self::AuthKeysUnavailable => "The authentication service is temporarily unavailable.",
            _ => "Authentication is required.",
        }
    }

    /// Код gRPC отказа.
    pub fn code(self) -> Code {
        match self {
            Self::AuthKeysUnavailable => Code::Unavailable,
            _ => Code::Unauthenticated,
        }
    }

    /// Статус gRPC с причиной и публичным текстом.
    pub fn status(self) -> tonic::Status {
        Error::public(self.code(), self.as_str(), self.message()).into_status()
    }
}

#[cfg(test)]
mod tests {
    use super::Reason;

    #[test]
    fn codes_follow_the_contract() {
        assert_eq!(Reason::AuthHeaderMissing.as_str(), "AUTH_HEADER_MISSING");
        assert_eq!(Reason::JwtInvalid.as_str(), "JWT_INVALID");
        assert_eq!(Reason::JwtExpired.as_str(), "JWT_EXPIRED");
        assert_eq!(Reason::IssuerUntrusted.as_str(), "ISSUER_UNTRUSTED");
        assert_eq!(Reason::AudienceMismatch.as_str(), "AUDIENCE_MISMATCH");
        assert_eq!(Reason::StepUpRequired.as_str(), "STEP_UP_REQUIRED");
        assert_eq!(
            Reason::StepUpPolicyInvalid.as_str(),
            "STEP_UP_POLICY_INVALID"
        );
        assert_eq!(
            Reason::AuthKeysUnavailable.as_str(),
            "AUTH_KEYS_UNAVAILABLE"
        );
        assert_eq!(Reason::AuthRequired.as_str(), "AUTH_REQUIRED");
    }

    #[test]
    fn keys_unavailable_is_an_infrastructure_failure() {
        assert_eq!(Reason::AuthKeysUnavailable.code(), tonic::Code::Unavailable);
        assert_eq!(Reason::JwtExpired.code(), tonic::Code::Unauthenticated);
    }
}
