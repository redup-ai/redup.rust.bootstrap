//! Отражение gRPC: клиент выгружает proto-файлы служб инстанса.
//!
//! Службы отражения версий `v1` и `v1alpha` собираются из наборов дескрипторов: контрактов
//! платформы и контрактов, зарегистрированных модулями.

use prost::Message as _;
use prost_types::FileDescriptorSet;

use super::PlatformError;
use crate::binder::Binder;
use crate::method::{CallKind, Method};

/// Методы отражения версии `v1`.
const METHODS: &[Method] = &[Method::new(
    "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo",
    CallKind::BidiStreaming,
)];

/// Методы отражения версии `v1alpha`.
const METHODS_ALPHA: &[Method] = &[Method::new(
    "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo",
    CallKind::BidiStreaming,
)];

/// Привязать службы отражения обеих версий.
pub(crate) fn bind(binder: &Binder) -> Result<(), PlatformError> {
    let descriptors = descriptor_sets(binder)?;
    let v1 = builder(&descriptors)
        .build_v1()
        .map_err(|error| PlatformError::Reflection(error.to_string()))?;
    let v1alpha = builder(&descriptors)
        .build_v1alpha()
        .map_err(|error| PlatformError::Reflection(error.to_string()))?;
    binder.bind_for("Bootstrap", v1)?;
    binder.bind_for("Bootstrap", v1alpha)?;
    Ok(())
}

/// Наборы дескрипторов платформы и модулей.
fn descriptor_sets(binder: &Binder) -> Result<Vec<FileDescriptorSet>, PlatformError> {
    let mut sets = Vec::with_capacity(binder.descriptors().len() + 1);
    sets.push(decode(crate::contracts::DESCRIPTORS)?);
    for descriptors in binder.descriptors() {
        sets.push(decode(&descriptors)?);
    }
    Ok(sets)
}

/// Построитель отражения со всеми наборами `sets`.
fn builder(sets: &[FileDescriptorSet]) -> tonic_reflection::server::Builder<'static> {
    let mut builder = tonic_reflection::server::Builder::configure();
    for set in sets {
        builder = builder.register_file_descriptor_set(set.clone());
    }
    builder
}

/// Читает набор дескрипторов из байтов.
fn decode(bytes: &[u8]) -> Result<FileDescriptorSet, PlatformError> {
    FileDescriptorSet::decode(bytes)
        .map_err(|error| PlatformError::Reflection(format!("the descriptors are broken: {error}")))
}

impl<T> crate::GrpcService for tonic_reflection::server::v1::ServerReflectionServer<T>
where
    T: Send + Sync + 'static,
{
    const METHODS: &'static [Method] = METHODS;

    fn configure(self, compression: &crate::CompressionSettings) -> Self {
        let server = if compression.accept_gzip {
            self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)
                .accept_compressed(tonic::codec::CompressionEncoding::Deflate)
        } else {
            self
        };
        if compression.send_gzip {
            server.send_compressed(tonic::codec::CompressionEncoding::Gzip)
        } else {
            server
        }
    }
}

impl<T> crate::GrpcService for tonic_reflection::server::v1alpha::ServerReflectionServer<T>
where
    T: Send + Sync + 'static,
{
    const METHODS: &'static [Method] = METHODS_ALPHA;

    fn configure(self, compression: &crate::CompressionSettings) -> Self {
        let server = if compression.accept_gzip {
            self.accept_compressed(tonic::codec::CompressionEncoding::Gzip)
                .accept_compressed(tonic::codec::CompressionEncoding::Deflate)
        } else {
            self
        };
        if compression.send_gzip {
            server.send_compressed(tonic::codec::CompressionEncoding::Gzip)
        } else {
            server
        }
    }
}
