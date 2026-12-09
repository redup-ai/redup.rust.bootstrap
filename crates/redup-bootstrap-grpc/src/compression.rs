//! Сжатие сообщений gRPC: режим, порог и настройки сторон.

use redup_config::Config;

/// Режим сжатия gRPC в инстансе: что именно сжимать.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub enum CompressionMode {
    /// Сжатие выключено.
    None,
    /// Сжимаются только запросы, отправленные клиентом.
    ClientRequests,
    /// Сжимаются только ответы служб.
    ServerResponses,
    /// Сжимается всё, что возможно.
    #[default]
    ClientRequestsAndServerResponses,
}

impl CompressionMode {
    /// Сжимает ли сторона запросов.
    pub const fn client_requests(self) -> bool {
        matches!(
            self,
            Self::ClientRequests | Self::ClientRequestsAndServerResponses
        )
    }

    /// Сжимает ли сторона ответов.
    pub const fn server_responses(self) -> bool {
        matches!(
            self,
            Self::ServerResponses | Self::ClientRequestsAndServerResponses
        )
    }
}

/// Настройки сжатия одной стороны: принимает ли она gzip и отправляет ли им.
///
/// Принимать gzip сторона обязана всегда, иначе сосед, сжимающий по своей настройке, получит
/// отказ. Отправка следует режиму инстанса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompressionSettings {
    /// Принимать сообщения, сжатые gzip.
    pub accept_gzip: bool,
    /// Отправлять сообщения, сжатые gzip.
    pub send_gzip: bool,
}

impl CompressionSettings {
    /// Настройки сервера по режиму инстанса.
    pub const fn server(mode: CompressionMode) -> Self {
        Self {
            accept_gzip: true,
            send_gzip: mode.server_responses(),
        }
    }

    /// Настройки клиента по режиму инстанса.
    pub const fn client(mode: CompressionMode) -> Self {
        Self {
            accept_gzip: true,
            send_gzip: mode.client_requests(),
        }
    }
}

impl Default for CompressionSettings {
    fn default() -> Self {
        Self::server(CompressionMode::default())
    }
}

/// Клиент сгенерированного контракта, принимающий настройки сжатия платформы.
///
/// Реализацию для клиента tonic пишет кодогенерация `redup-stubgen`, поэтому служба не
/// вызывает `accept_compressed` сама: фабрика клиентов применяет настройки при создании.
pub trait CompressionClient: Sized {
    /// Применить настройки сжатия: принимать gzip и, по настройке, сжимать запросы.
    fn configure(self, compression: &CompressionSettings) -> Self;
}

/// Сжимать ли сообщение длиной `size` байт при пороге `threshold`.
///
/// Порог действует на одиночный вызов; в потоке решение принимается на весь вызов, потому что
/// сжатие потока задаётся один раз. `threshold`, равный нулю, сжимает всё.
pub const fn above_threshold(size: usize, threshold: usize) -> bool {
    size >= threshold
}
