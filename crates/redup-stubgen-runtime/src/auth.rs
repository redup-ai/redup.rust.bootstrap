//! Маркеры аутентификации метода: поведение появится вместе со слоем Auth.

/// Как метод относится к аутентификации.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthKind {
    /// Метод вызывается без аутентификации.
    Anonymous,
    /// Без токена запрос анонимный, с токеном — проверяется.
    Optional,
    /// Требуется недавняя повторная аутентификация.
    StepUp,
}

/// Маркер аутентификации метода: полный путь метода и вид.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuthMarker {
    /// Полный путь метода gRPC.
    pub method: &'static str,
    /// Как метод относится к аутентификации.
    pub kind: AuthKind,
}
