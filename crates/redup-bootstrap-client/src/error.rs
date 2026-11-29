//! Ошибка исходящего вызова: код, текст и детали от соседа.

use std::fmt;

use redup_bootstrap_grpc::{Details, details};
use tonic::Status;

/// Ошибка исходящего вызова.
///
/// Хранит исходный [`Status`] целиком: если обработчик возвращает её выше, граница запроса
/// сохранит детали соседа и допишет путь по цепочке.
#[derive(Debug, Clone)]
pub struct ClientError(Box<Inner>);

#[derive(Debug, Clone)]
struct Inner {
    status: Status,
    details: Details,
}

impl ClientError {
    /// Код gRPC.
    pub fn code(&self) -> tonic::Code {
        self.0.status.code()
    }

    /// Текст ошибки.
    pub fn message(&self) -> &str {
        self.0.status.message()
    }

    /// Прикладная причина от источника.
    pub fn reason(&self) -> Option<&str> {
        self.0.details.reason.as_deref()
    }

    /// Служба-источник.
    pub fn domain(&self) -> Option<&str> {
        self.0.details.domain.as_deref()
    }

    /// Путь по цепочке служб от текущей к источнику.
    pub fn path(&self) -> Option<&str> {
        self.0.details.path.as_deref()
    }

    /// Публичный текст для пользователя.
    pub fn public_message(&self) -> Option<&str> {
        self.0.details.public_message.as_deref()
    }

    /// Стек и пояснение отладки.
    pub fn debug(&self) -> Option<&str> {
        self.0.details.debug.as_deref()
    }

    /// Исходный статус.
    pub fn status(&self) -> &Status {
        &self.0.status
    }

    /// Забирает исходный статус.
    pub fn into_status(self) -> Status {
        self.0.status
    }

    /// Ошибка транзитного вызова: детали сохраняются, граница допишет путь.
    pub fn into_error(self) -> redup_bootstrap_grpc::Error {
        redup_bootstrap_grpc::Error::from_status(self.0.status)
    }

    /// Создаёт ошибку вызова, не связанную с ответом: отмена или крайний срок.
    pub(crate) fn from_status(status: Status) -> Self {
        Self(Box::new(Inner {
            details: details(&status),
            status,
        }))
    }
}

impl From<Status> for ClientError {
    fn from(status: Status) -> Self {
        Self::from_status(status)
    }
}

impl From<ClientError> for Status {
    fn from(error: ClientError) -> Self {
        error.0.status
    }
}

impl From<ClientError> for redup_bootstrap_grpc::Error {
    fn from(error: ClientError) -> Self {
        error.into_error()
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code_name(), self.0.status.message())
    }
}

impl std::error::Error for ClientError {}

impl ClientError {
    /// Имя кода так, как оно пишется в журнале и метрике.
    fn code_name(&self) -> &'static str {
        code_name(self.0.status.code())
    }
}

/// Имя кода gRPC в записи контракта: `OK`, `Internal` и т. д.
pub fn code_name(code: tonic::Code) -> &'static str {
    match code {
        tonic::Code::Ok => "OK",
        tonic::Code::Cancelled => "Cancelled",
        tonic::Code::Unknown => "Unknown",
        tonic::Code::InvalidArgument => "InvalidArgument",
        tonic::Code::DeadlineExceeded => "DeadlineExceeded",
        tonic::Code::NotFound => "NotFound",
        tonic::Code::AlreadyExists => "AlreadyExists",
        tonic::Code::PermissionDenied => "PermissionDenied",
        tonic::Code::ResourceExhausted => "ResourceExhausted",
        tonic::Code::FailedPrecondition => "FailedPrecondition",
        tonic::Code::Aborted => "Aborted",
        tonic::Code::OutOfRange => "OutOfRange",
        tonic::Code::Unimplemented => "Unimplemented",
        tonic::Code::Internal => "Internal",
        tonic::Code::Unavailable => "Unavailable",
        tonic::Code::DataLoss => "DataLoss",
        tonic::Code::Unauthenticated => "Unauthenticated",
    }
}
