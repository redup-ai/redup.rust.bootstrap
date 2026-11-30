//! Диагностика инстанса: дампы запросов, проверка трафика и прохождения запроса.
//!
//! Здесь живут части, не зависящие от ядра: реестр подписок на дампы и разбор тел сообщений,
//! кэш нагрузок проверки трафика и отображение имени ошибки в [`tonic::Status`]. Саму границу
//! запроса — запись и выдачу дампов — ставит ядро.

mod dump;
mod network;
mod traffic;

pub use dump::{
    BODY_LIMIT, DumpNeeds, DumpRecord, DumpRegistry, DumpStream, ExceptionInfo, MessageTypes,
    PackedBody, unpack_body,
};
pub use network::{NetworkOutcome, code_name, exception_status, request_headers};
pub use traffic::TrafficPayloads;
