//! Контракты gRPC платформы: сообщения, клиенты и серверы из proto-файлов.
//!
//! Код создаётся сборкой из `proto/` и сюда только включается. Набор дескрипторов служит
//! отражению gRPC: по нему клиент выгружает proto-файлы службы.

/// Контракты пакета `redup.bootstrap.v1`.
pub mod redup {
    /// Продукт `redup`.
    pub mod bootstrap {
        /// Версия контрактов `v1`.
        pub mod v1 {
            #![allow(missing_docs, clippy::all)]
            include!(concat!(env!("OUT_DIR"), "/redup.bootstrap.v1.rs"));
        }
    }
}

/// Стандартный контракт проверки состояния `grpc.health.v1`.
pub mod grpc {
    /// Пакет `health`.
    pub mod health {
        /// Версия контрактов проверки состояния `v1`.
        pub mod v1 {
            #![allow(missing_docs, clippy::all)]
            include!(concat!(env!("OUT_DIR"), "/grpc.health.v1.rs"));
        }
    }
}

/// Набор дескрипторов контрактов платформы — для отражения gRPC.
pub const DESCRIPTORS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/contracts.bin"));
