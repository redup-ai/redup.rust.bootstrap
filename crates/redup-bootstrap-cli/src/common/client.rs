//! Клиенты и контекст вызова для команд.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use redup_bootstrap_client::{ClientFactory, NoLoad, Settings};
use redup_bootstrap_grpc::{CallContext, CompressionMode};
use tonic::metadata::{MetadataKey, MetadataMap, MetadataValue};

use redup_cliar::{Context, Error};

/// Фабрика клиентов с заданными таймаутами.
pub(crate) fn factory(unary: Duration, stream: Duration) -> ClientFactory {
    factory_with_compression(unary, stream, CompressionMode::default())
}

/// Фабрика клиентов с заданными таймаутами и режимом сжатия запросов.
pub(crate) fn factory_with_compression(
    unary: Duration,
    stream: Duration,
    compression: CompressionMode,
) -> ClientFactory {
    ClientFactory::new(
        Settings {
            unary_timeout: unary,
            stream_timeout: stream,
            compression,
            ..Settings::default()
        },
        Arc::new(NoLoad),
    )
}

/// Контекст вызова, связанный с отменой команды.
pub(crate) fn call_context(context: &Context) -> CallContext {
    CallContext::new(
        uuid::Uuid::new_v4().to_string(),
        0,
        None,
        redup_bootstrap_grpc::TraceIds::new(),
        MetadataMap::new(),
        context.cancellation(),
    )
}

/// Контекст вызова с дополнительными заголовками.
///
/// # Ошибки
///
/// Недопустимое имя или значение заголовка.
pub(crate) fn call_context_with_headers(
    context: &Context,
    headers: &BTreeMap<String, String>,
) -> Result<CallContext, Error> {
    let mut transit = MetadataMap::new();
    for (name, value) in headers {
        let key = MetadataKey::from_bytes(name.as_bytes())
            .map_err(|_| Error::user(format!("invalid header name '{name}'")))?;
        let value = MetadataValue::try_from(value.as_str())
            .map_err(|_| Error::user(format!("invalid value of header '{name}'")))?;
        transit.insert(key, value);
    }
    Ok(CallContext::new(
        uuid::Uuid::new_v4().to_string(),
        0,
        None,
        redup_bootstrap_grpc::TraceIds::new(),
        transit,
        context.cancellation(),
    ))
}
