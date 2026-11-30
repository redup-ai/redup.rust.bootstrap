//! Ответ диагностики прохождения запроса с раздельными заголовками и трейлерами.

use redup_bootstrap_grpc::contracts::redup::bootstrap::v1::NetworkRequestResponse;
use tonic::metadata::MetadataMap;

/// Ответ проверки прохождения запроса.
///
/// Транспорт склеивает заголовки и трейлеры в один набор; диагностике они нужны по отдельности.
#[derive(Debug, Clone)]
pub struct NetworkDiagnostics {
    /// Сообщение ответа конечного узла.
    pub response: NetworkRequestResponse,
    /// Заголовки ответа.
    pub headers: MetadataMap,
    /// Трейлеры ответа.
    pub trailers: MetadataMap,
}
