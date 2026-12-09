//! Сервер gRPC платформы: контракты, путь запроса, контракт ошибки и инфраструктурные службы.
//!
//! Крейт ничего не знает об инстансе: он собирает службы модулей и инфраструктуры в общий набор
//! маршрутов, применяет настройки сжатия и предоставляет контракт ошибки. Границу запроса —
//! отрезок трассировки, нагрузку, метрики и крайние сроки — ставит ядро.

#![allow(rustdoc::bare_urls)]

mod binder;
mod call_context;
mod compression;
pub mod contracts;
pub mod diagnostics;
mod error;
mod in_process;
mod internal;
mod message_limits;
mod method;
mod openapi;
mod route;
pub mod services;
mod surface;
mod trailers;

pub use binder::{BindError, Binder, LimitReached, MethodInfo, ServerSettings, ServiceInfo};
pub use call_context::{
    CHAIN_LEVEL_HEADER, CORRELATION_HEADER, CallContext, INSTANCE_HEADER, TIMEOUT_HEADER,
    TRACEPARENT_HEADER, TRACESTATE_HEADER, TRANSIT_LIMIT, TraceIds,
};
pub use compression::{CompressionClient, CompressionMode, CompressionSettings, above_threshold};
pub use error::{Details, Error, Exposure, Locale, decorate, details};
pub use in_process::{AlreadySet, InProcess, InProcessError};
pub use internal::InternalCall;
pub use message_limits::{DEFAULT_MESSAGE_SIZE, MessageLimits};
pub use method::{CallKind, GrpcService, Method};
pub use openapi::OpenApiDocument;
pub use route::HttpRoute;
pub use services::{
    ControlProvider, DumpStream, HealthProvider, InfoProvider, LogStream, MetricsProvider,
    PlatformError, PlatformServices, bind_platform,
};
pub use surface::CallSurface;
pub use trailers::ResponseTrailers;

/// Ручка модуля для привязки служб: помнит, какому модулю принадлежат службы.
#[derive(Clone)]
pub struct Grpc {
    binder: Binder,
    module: &'static str,
}

impl Grpc {
    /// Ручка привязки для модуля `module`.
    pub fn new(binder: Binder, module: &'static str) -> Self {
        Self { binder, module }
    }

    /// Привязать службу к общему серверу.
    ///
    /// # Ошибки
    ///
    /// Служба с таким полным именем уже привязана.
    pub fn bind<S>(&self, service: S) -> Result<(), BindError>
    where
        S: GrpcService
            + tower::Service<
                http::Request<tonic::body::Body>,
                Response = http::Response<tonic::body::Body>,
                Error = std::convert::Infallible,
            >,
        S::Future: Send + 'static,
    {
        self.binder.bind_for(self.module, service)
    }

    /// Общая привязка инстанса.
    pub fn binder(&self) -> &Binder {
        &self.binder
    }
}
