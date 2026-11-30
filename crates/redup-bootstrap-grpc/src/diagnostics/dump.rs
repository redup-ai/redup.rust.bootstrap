//! Дампы запросов: подписки, фильтры, разбор тел и имена типов сообщений.

use std::collections::HashMap;
use std::io::Read as _;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll};
use std::time::SystemTime;

use bytes::Bytes;
use futures_core::Stream;
use prost::Message as _;
use prost_types::{FileDescriptorSet, Timestamp};
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tonic::Status;

use crate::contracts::redup::bootstrap::v1::dump_filter::StatusFlags;
use crate::contracts::redup::bootstrap::v1::dumped_request::{ExceptionMessage, PackedMessage};
use crate::contracts::redup::bootstrap::v1::{DumpFilter, DumpedRequest};

/// Ёмкость очереди записей одной подписки: старая запись вытесняется новой.
const QUEUE_CAPACITY: usize = 100;

/// Что нужно записать для дампов: тела запроса и ответа.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DumpNeeds {
    /// Хотя бы одной подписке нужно тело запроса.
    pub request: bool,
    /// Хотя бы одной подписке нужно тело ответа.
    pub response: bool,
}

/// Готовое тело сообщения: полное имя типа и сериализация protobuf.
#[derive(Debug, Clone)]
pub struct PackedBody {
    /// Полное имя типа, включая пакет.
    pub r#type: String,
    /// Тело в сериализации protobuf.
    pub body: Bytes,
}

/// Описание ошибки, случившейся при обработке запроса.
#[derive(Debug, Clone)]
pub struct ExceptionInfo {
    /// Имя ошибки — прикладная причина либо код gRPC.
    pub r#type: String,
    /// Текст ошибки до перепаковки в безопасный режим.
    pub message: String,
    /// Стек и пояснение отладки, если есть.
    pub stack_trace: Option<String>,
    /// Ошибка возникла в этой службе.
    pub internal: bool,
}

/// Запись о запросе до применения фильтра подписки.
#[derive(Debug, Clone)]
pub struct DumpRecord {
    /// Полный путь метода.
    pub method: String,
    /// Адрес вызывающей стороны; пусто у вызова в процессе.
    pub remote_address: String,
    /// Тело запроса, если записывалось.
    pub request: Option<PackedBody>,
    /// Начало обработки.
    pub start_date: SystemTime,
    /// Тело ответа, если записывалось и запрос успешен.
    pub response: Option<PackedBody>,
    /// Конец обработки.
    pub end_date: SystemTime,
    /// Ошибка обработки, если была.
    pub exception: Option<ExceptionInfo>,
}

/// Реестр подписок на дампы: граница запроса пишет сюда записи.
#[derive(Debug, Default)]
pub struct DumpRegistry {
    dumpers: Mutex<Vec<Arc<Dumper>>>,
    active: AtomicUsize,
}

impl DumpRegistry {
    /// Пустой реестр.
    pub fn new() -> Self {
        Self::default()
    }

    /// Есть ли хотя бы одна живая подписка.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed) > 0
    }

    /// Нужны ли тела для метода `method`.
    pub fn needs(&self, method: &str) -> DumpNeeds {
        if !self.is_active() {
            return DumpNeeds::default();
        }
        let mut needs = DumpNeeds::default();
        for dumper in lock(&self.dumpers).iter() {
            if dumper.is_closed() || !dumper.method_matches(method) {
                continue;
            }
            needs.request |= dumper.filter.keep_request;
            needs.response |= dumper.filter.keep_response;
        }
        needs
    }

    /// Присоединить подписку с фильтром `filter`.
    ///
    /// # Ошибки
    ///
    /// [`Status`] с кодом `INVALID_ARGUMENT` — фильтр некорректен: не задан исход, имя ошибки без
    /// отбора по ошибкам или отрицательный предел.
    pub fn attach(self: &Arc<Self>, filter: DumpFilter) -> Result<DumpStream, Status> {
        validate(&filter)?;
        if filter.limit == 0 {
            let (_sender, receiver) = broadcast::channel(1);
            return Ok(DumpStream {
                receiver: BroadcastStream::new(receiver),
                dumper: None,
                registry: Arc::downgrade(self),
            });
        }
        let limit = usize::try_from(filter.limit)
            .map_err(|_| Status::invalid_argument("The dump limit is too large."))?;
        let (sender, receiver) = broadcast::channel(QUEUE_CAPACITY);
        let dumper = Arc::new(Dumper {
            filter: filter.clone(),
            limit: AtomicUsize::new(limit),
            sender: Mutex::new(Some(sender)),
            closed: AtomicBool::new(false),
        });
        lock(&self.dumpers).push(Arc::clone(&dumper));
        self.active.fetch_add(1, Ordering::Release);
        tracing::info!(
            method = filter.method.as_deref().unwrap_or(""),
            status = filter.status_filter,
            exception = filter.exception_name.as_deref().unwrap_or(""),
            keep_request = filter.keep_request,
            keep_response = filter.keep_response,
            limit = filter.limit,
            "the dump subscription is attached"
        );
        Ok(DumpStream {
            receiver: BroadcastStream::new(receiver),
            dumper: Some(dumper),
            registry: Arc::downgrade(self),
        })
    }

    /// Записать сведение о запросе во все живые подписки.
    pub fn record(&self, record: &DumpRecord) {
        if !self.is_active() {
            return;
        }
        let dumpers = lock(&self.dumpers).clone();
        for dumper in dumpers {
            dumper.offer(record);
        }
    }

    /// Отсоединить подписку.
    fn detach(&self, dumper: &Arc<Dumper>) {
        let removed = {
            let mut dumpers = lock(&self.dumpers);
            let before = dumpers.len();
            dumpers.retain(|known| !Arc::ptr_eq(known, dumper));
            before != dumpers.len()
        };
        if removed {
            self.active.fetch_sub(1, Ordering::Release);
            tracing::info!("the dump subscription is detached");
        }
    }
}

/// Поток записей одной подписки; при закрытии отсоединяется от реестра.
pub struct DumpStream {
    receiver: BroadcastStream<DumpedRequest>,
    dumper: Option<Arc<Dumper>>,
    registry: Weak<DumpRegistry>,
}

impl Stream for DumpStream {
    type Item = Result<DumpedRequest, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            match Pin::new(&mut this.receiver).poll_next(cx) {
                Poll::Ready(Some(Ok(item))) => return Poll::Ready(Some(Ok(item))),
                Poll::Ready(Some(Err(lagged))) => {
                    tracing::debug!(%lagged, "the dump subscription missed records");
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl Drop for DumpStream {
    fn drop(&mut self) {
        if let Some(dumper) = self.dumper.take() {
            dumper.close();
            if let Some(registry) = self.registry.upgrade() {
                registry.detach(&dumper);
            }
        }
    }
}

/// Одна подписка: фильтр, предел и очередь записей.
#[derive(Debug)]
struct Dumper {
    filter: DumpFilter,
    limit: AtomicUsize,
    sender: Mutex<Option<broadcast::Sender<DumpedRequest>>>,
    closed: AtomicBool,
}

impl Dumper {
    /// Очередь закрыта: предел исчерпан или подписка снята.
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Подходит ли метод под фильтр.
    fn method_matches(&self, method: &str) -> bool {
        match &self.filter.method {
            Some(filter) => filter.is_empty() || method.ends_with(filter.as_str()),
            None => true,
        }
    }

    /// Подходит ли исход под фильтр.
    fn outcome_matches(&self, record: &DumpRecord) -> bool {
        match &record.exception {
            None => self.filter.status_filter & (StatusFlags::Success as i32) != 0,
            Some(exception) => {
                let flag = if exception.internal {
                    StatusFlags::InternalException
                } else {
                    StatusFlags::ExternalException
                };
                if self.filter.status_filter & (flag as i32) == 0 {
                    return false;
                }
                match &self.filter.exception_name {
                    Some(name) => name == &exception.r#type,
                    None => true,
                }
            }
        }
    }

    /// Принять запись, если она подходит под фильтр, и закрыть очередь на пределе.
    fn offer(&self, record: &DumpRecord) {
        if self.is_closed() || !self.method_matches(&record.method) || !self.outcome_matches(record)
        {
            return;
        }
        let mut sender = lock(&self.sender);
        let Some(channel) = sender.as_ref() else {
            return;
        };
        let Some(previous) = self.take_slot() else {
            return;
        };
        let _ = channel.send(self.render(record));
        if previous == 1 {
            self.closed.store(true, Ordering::Release);
            sender.take();
        }
    }

    /// Занять место под запись; `None` — предел исчерпан.
    fn take_slot(&self) -> Option<usize> {
        let mut current = self.limit.load(Ordering::Relaxed);
        loop {
            if current == 0 {
                return None;
            }
            match self.limit.compare_exchange_weak(
                current,
                current - 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(previous) => return Some(previous),
                Err(actual) => current = actual,
            }
        }
    }

    /// Запись в терминах контракта с учётом флагов тел.
    fn render(&self, record: &DumpRecord) -> DumpedRequest {
        DumpedRequest {
            method: record.method.clone(),
            remote_address: record.remote_address.clone(),
            request: self
                .filter
                .keep_request
                .then(|| record.request.as_ref().map(packed))
                .flatten(),
            start_date: Some(timestamp(record.start_date)),
            response: self
                .filter
                .keep_response
                .then(|| record.response.as_ref().map(packed))
                .flatten(),
            end_date: Some(timestamp(record.end_date)),
            exception: record.exception.as_ref().map(|exception| ExceptionMessage {
                r#type: exception.r#type.clone(),
                message: exception.message.clone(),
                stack_trace: exception.stack_trace.clone(),
                is_internal: exception.internal,
            }),
        }
    }

    /// Закрыть очередь: новых записей не будет.
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        lock(&self.sender).take();
    }
}

/// Сообщение контракта по готовому телу.
fn packed(body: &PackedBody) -> PackedMessage {
    PackedMessage {
        r#type: body.r#type.clone(),
        body: body.body.to_vec(),
    }
}

/// Момент времени protobuf по системному времени.
fn timestamp(value: SystemTime) -> Timestamp {
    match value.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => Timestamp {
            seconds: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
            nanos: i32::try_from(duration.subsec_nanos()).unwrap_or(0),
        },
        Err(_) => Timestamp {
            seconds: 0,
            nanos: 0,
        },
    }
}

/// Проверка фильтра до подписки.
fn validate(filter: &DumpFilter) -> Result<(), Status> {
    if filter.status_filter == StatusFlags::Undefined as i32 {
        return Err(Status::invalid_argument("The status filter is undefined."));
    }
    if filter.limit < 0 {
        return Err(Status::invalid_argument("The dump limit is negative."));
    }
    let exceptions = StatusFlags::AllExceptions as i32;
    if filter.exception_name.is_some() && filter.status_filter & exceptions == 0 {
        return Err(Status::invalid_argument(
            "The exception name is set, but the status filter does not select exceptions.",
        ));
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Полные имена входного и выходного сообщений методов по набору дескрипторов.
#[derive(Debug, Clone, Default)]
pub struct MessageTypes {
    types: HashMap<String, (String, String)>,
}

impl MessageTypes {
    /// Разобрать наборы дескрипторов; битые наборы пропускаются.
    pub fn from_descriptors(sets: &[Vec<u8>]) -> Self {
        let mut types = HashMap::new();
        for bytes in sets {
            let Ok(set) = FileDescriptorSet::decode(bytes.as_slice()) else {
                continue;
            };
            for file in set.file {
                let package = file.package.unwrap_or_default();
                for service in file.service {
                    let service_name = service.name.unwrap_or_default();
                    let service_name = if package.is_empty() {
                        service_name
                    } else {
                        format!("{package}.{service_name}")
                    };
                    for method in service.method {
                        let path = format!("/{service_name}/{}", method.name.unwrap_or_default());
                        types.insert(
                            path,
                            (
                                trim_dot(method.input_type.unwrap_or_default()),
                                trim_dot(method.output_type.unwrap_or_default()),
                            ),
                        );
                    }
                }
            }
        }
        Self { types }
    }

    /// Полное имя входного сообщения метода.
    pub fn input(&self, path: &str) -> Option<&str> {
        self.types.get(path).map(|types| types.0.as_str())
    }

    /// Полное имя выходного сообщения метода.
    pub fn output(&self, path: &str) -> Option<&str> {
        self.types.get(path).map(|types| types.1.as_str())
    }
}

/// Убрать ведущую точку полного имени типа.
fn trim_dot(name: String) -> String {
    name.strip_prefix('.').map(str::to_owned).unwrap_or(name)
}

/// Разобрать одно сообщение из тела gRPC и снять сжатие.
///
/// Тело одного сообщения — пятибайтовый заголовок и полезная нагрузка. `encoding` —
/// значение `grpc-encoding` запроса или ответа. `None` — тело не разобралось: неполный кадр
/// или неизвестное сжатие.
pub fn unpack_body(frames: &[u8], encoding: Option<&str>) -> Option<Bytes> {
    const HEADER: usize = 5;
    if frames.len() < HEADER {
        return None;
    }
    let compressed = frames[0];
    let length = u32::from_be_bytes(frames[1..HEADER].try_into().ok()?) as usize;
    let payload = frames.get(HEADER..HEADER + length)?;
    match compressed {
        0 => Some(Bytes::copy_from_slice(payload)),
        1 => decompress(payload, encoding?),
        _ => None,
    }
}

/// Снять сжатие gRPC: `gzip` или `deflate` (zlib).
fn decompress(payload: &[u8], encoding: &str) -> Option<Bytes> {
    let mut body = Vec::new();
    let result = match encoding {
        "gzip" => flate2::read::GzDecoder::new(payload).read_to_end(&mut body),
        "deflate" => flate2::read::ZlibDecoder::new(payload).read_to_end(&mut body),
        _ => return None,
    };
    result.ok().map(|_| Bytes::from(body))
}

/// Предел записи одного тела в дампе.
pub const BODY_LIMIT: usize = 4 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::{DumpRecord, DumpRegistry, MessageTypes, PackedBody, unpack_body};
    use crate::contracts::redup::bootstrap::v1::DumpFilter;
    use crate::contracts::redup::bootstrap::v1::dump_filter::StatusFlags;
    use bytes::Bytes;
    use prost::Message as _;
    use std::time::SystemTime;
    use tokio_stream::StreamExt as _;

    fn filter(status: StatusFlags, limit: i32) -> DumpFilter {
        DumpFilter {
            method: None,
            status_filter: status as i32,
            exception_name: None,
            keep_request: true,
            keep_response: true,
            limit,
        }
    }

    fn record(method: &str) -> DumpRecord {
        DumpRecord {
            method: method.to_owned(),
            remote_address: "ipv4:127.0.0.1:1234".to_owned(),
            request: Some(PackedBody {
                r#type: "test.Input".to_owned(),
                body: Bytes::from_static(b"request"),
            }),
            start_date: SystemTime::UNIX_EPOCH,
            response: Some(PackedBody {
                r#type: "test.Output".to_owned(),
                body: Bytes::from_static(b"response"),
            }),
            end_date: SystemTime::UNIX_EPOCH,
            exception: None,
        }
    }

    #[tokio::test]
    async fn a_subscription_gets_matching_records_up_to_the_limit() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        assert!(!registry.is_active());
        let mut stream = registry
            .attach(filter(StatusFlags::All, 2))
            .expect("a subscription");
        assert!(registry.is_active());
        assert!(registry.needs("/test.Service/Method").request);
        registry.record(&record("/test.Service/Method"));
        registry.record(&record("/test.Service/Other"));
        registry.record(&record("/test.Service/Third"));
        let first = stream.next().await.expect("a record").expect("no error");
        assert_eq!(first.method, "/test.Service/Method");
        assert_eq!(first.request.expect("a request").body, b"request");
        let second = stream.next().await.expect("a record").expect("no error");
        assert_eq!(second.method, "/test.Service/Other");
        assert!(stream.next().await.is_none(), "the limit closes the stream");
        drop(stream);
        assert!(!registry.is_active());
    }

    #[tokio::test]
    async fn method_and_status_filters_apply() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        let mut filter = filter(StatusFlags::InternalException, 1);
        filter.method = Some("UniCalling".to_owned());
        let mut stream = registry.attach(filter).expect("a subscription");
        let mut record = record("/trial.v1.Trial/UniCalling");
        record.request = None;
        record.response = None;
        record.exception = Some(super::ExceptionInfo {
            r#type: "INTERNAL".to_owned(),
            message: "broken".to_owned(),
            stack_trace: None,
            internal: true,
        });
        registry.record(&record);
        let item = stream.next().await.expect("a record").expect("no error");
        assert!(item.request.is_none());
        assert_eq!(item.exception.expect("an exception").r#type, "INTERNAL");
    }

    #[tokio::test]
    async fn keep_flags_are_independent() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        let mut filter = filter(StatusFlags::Success, 1);
        filter.keep_request = false;
        let mut stream = registry.attach(filter).expect("a subscription");
        registry.record(&record("/test.Service/Method"));
        let item = stream.next().await.expect("a record").expect("no error");
        assert!(item.request.is_none());
        assert!(item.response.is_some());
    }

    #[test]
    fn a_zero_limit_is_an_empty_stream() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        let stream = registry
            .attach(filter(StatusFlags::All, 0))
            .expect("a subscription");
        assert!(!registry.is_active());
        drop(stream);
    }

    #[test]
    fn a_broken_filter_is_rejected() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        assert!(registry.attach(filter(StatusFlags::Undefined, 1)).is_err());
        let mut negative = filter(StatusFlags::All, -1);
        negative.exception_name = None;
        assert!(registry.attach(negative).is_err());
        let mut named = filter(StatusFlags::Success, 1);
        named.exception_name = Some("X".to_owned());
        assert!(registry.attach(named).is_err());
    }

    #[test]
    fn message_types_come_from_the_descriptors() {
        let descriptor = crate::contracts::redup::bootstrap::v1::DESCRIPTORS;
        let types = MessageTypes::from_descriptors(&[descriptor.to_vec()]);
        assert_eq!(
            types.input("/redup.bootstrap.v1.Control/MemoryDiagnostics"),
            Some("redup.bootstrap.v1.MemoryDiagnosticsRequest")
        );
        assert_eq!(
            types.output("/redup.bootstrap.v1.Control/MemoryDiagnostics"),
            Some("redup.bootstrap.v1.MemoryInfo")
        );
        assert_eq!(types.input("/unknown.Service/Method"), None);
    }

    #[test]
    fn a_grpc_frame_is_unpacked() {
        let mut frames = vec![0];
        frames.extend_from_slice(&3_u32.to_be_bytes());
        frames.extend_from_slice(b"abc");
        assert_eq!(unpack_body(&frames, None), Some(Bytes::from_static(b"abc")));
        assert_eq!(unpack_body(&frames[..4], None), None);
        let unknown = {
            let mut frames = vec![1];
            frames.extend_from_slice(&1_u32.to_be_bytes());
            frames.push(0);
            frames
        };
        assert_eq!(unpack_body(&unknown, Some("zstd")), None);
    }

    #[test]
    fn a_compressed_frame_is_unpacked() {
        use std::io::Write as _;

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"payload").expect("the encoder");
        let compressed = encoder.finish().expect("the archive");
        let mut frames = vec![1];
        frames.extend_from_slice(
            &u32::try_from(compressed.len())
                .expect("a short payload")
                .to_be_bytes(),
        );
        frames.extend_from_slice(&compressed);
        assert_eq!(
            unpack_body(&frames, Some("gzip")),
            Some(Bytes::from_static(b"payload"))
        );
        assert_eq!(unpack_body(&frames, None), None);
    }

    #[test]
    fn the_dump_record_renders_timestamps() {
        let registry = std::sync::Arc::new(DumpRegistry::new());
        let _ = registry;
        let time = super::timestamp(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(5));
        assert_eq!(time.seconds, 5);
        assert_eq!(time.nanos, 0);
    }

    #[test]
    fn the_filter_is_encodable() {
        let filter = filter(StatusFlags::AllExceptions, 1);
        assert!(filter.encoded_len() > 0);
    }
}
