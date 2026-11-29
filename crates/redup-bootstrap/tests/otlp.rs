//! Сквозные проверки экспорта отрезков: инстанс с коллектором на локальном сокете. Файл
//! собирается только с возможностью `otlp`.
#![cfg(feature = "otlp")]
// Помощники теста вызываются из функций `#[test]`: неудачный разбор образца здесь — ошибка теста.
#![allow(clippy::expect_used)]

mod common;

use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Events, LISTENER, get_with, locked};
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
    trace_service_server::{TraceService, TraceServiceServer},
};
use opentelemetry_proto::tonic::common::v1::{KeyValue, any_value::Value};
use opentelemetry_proto::tonic::trace::v1::Span;
use redup_bootstrap::{Builder, Instance, Level, Service};
use redup_primitives::Address;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::transport::Server;
use tonic::{Request, Response, Status};

type TestResult<T> = std::result::Result<T, Box<dyn Error>>;

/// Идентификатор трассировки из заголовка `traceparent`.
const TRACE: [u8; 16] = [
    0x4b, 0xf9, 0x2f, 0x35, 0x77, 0xb3, 0x4d, 0xa6, 0xa3, 0xce, 0x92, 0x9d, 0x0e, 0x0e, 0x47, 0x36,
];

/// Идентификатор родительского отрезка из заголовка `traceparent`.
const PARENT: [u8; 8] = [0x00, 0xf0, 0x67, 0xaa, 0x0b, 0xa9, 0x02, 0xb7];

/// Шестнадцатеричные цифры нижнего регистра.
const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Приёмник отрезков: складывает пришедшие пакеты.
#[derive(Default)]
struct Receiver {
    received: Arc<Mutex<Vec<ExportTraceServiceRequest>>>,
}

#[tonic::async_trait]
impl TraceService for Receiver {
    async fn export(
        &self,
        request: Request<ExportTraceServiceRequest>,
    ) -> Result<Response<ExportTraceServiceResponse>, Status> {
        locked(&self.received).push(request.into_inner());
        Ok(Response::new(ExportTraceServiceResponse::default()))
    }
}

/// Приёмник OTLP на свободном порту локального хоста: адрес коллектора и очередь пакетов.
async fn collector() -> TestResult<(Address, Arc<Mutex<Vec<ExportTraceServiceRequest>>>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = Address::parse(&format!("127.0.0.1:{}", listener.local_addr()?.port()))?;
    let received = Arc::new(Mutex::new(Vec::new()));
    let service = TraceServiceServer::new(Receiver {
        received: Arc::clone(&received),
    });
    tokio::spawn(async move {
        Server::builder()
            .add_service(service)
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
    });
    Ok((address, received))
}

/// Адрес, на котором никто не слушает.
async fn unreachable() -> TestResult<Address> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = Address::parse(&format!("127.0.0.1:{}", listener.local_addr()?.port()))?;
    drop(listener);
    Ok(address)
}

/// Инстанс без модулей со слушателем на свободном порту и экспортом в `collector`.
async fn instance(collector: &str) -> TestResult<Instance> {
    let (_directory, source) = Events::source(&format!(
        "{LISTENER}  tracing:\n    collector: {collector}\n"
    ))?;
    let mut instance = Builder::new(&source, Service::new("trial", "0.1.0"))?.build();
    instance.start().await?;
    Ok(instance)
}

/// Все отрезки пакетов `requests` и атрибуты ресурса.
fn spans(requests: &[ExportTraceServiceRequest]) -> (Vec<Span>, Vec<KeyValue>) {
    let mut spans = Vec::new();
    let mut resource = None;
    for request in requests {
        for batch in &request.resource_spans {
            if resource.is_none() {
                resource = batch.resource.as_ref().map(|item| item.attributes.clone());
            }
            for scoped in &batch.scope_spans {
                spans.extend(scoped.spans.iter().cloned());
            }
        }
    }
    (spans, resource.unwrap_or_default())
}

/// Строковый атрибут `key`.
fn attribute<'a>(attributes: &'a [KeyValue], key: &str) -> Option<&'a str> {
    let value = attributes
        .iter()
        .find(|item| item.key == key)?
        .value
        .as_ref()?;
    match value.value.as_ref()? {
        Value::StringValue(text) => Some(text.as_str()),
        _ => None,
    }
}

/// Числовой атрибут `key`.
fn number(attributes: &[KeyValue], key: &str) -> Option<i64> {
    let value = attributes
        .iter()
        .find(|item| item.key == key)?
        .value
        .as_ref()?;
    match value.value.as_ref()? {
        Value::IntValue(number) => Some(*number),
        _ => None,
    }
}

/// Шестнадцатеричная запись байтов нижним регистром.
fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    text
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requests_are_exported_under_the_parent_trace() -> TestResult<()> {
    let (address, received) = collector().await?;
    let mut instance = instance(&address.to_string()).await?;
    let listener = instance.address().ok_or("the listener is not started")?;
    let logging = instance.logging();
    logging.set_level(Level::Debug);
    let mut capture = logging.capture(Level::Debug);
    let correlation = "6f107bf6-289b-4421-acee-40e1b9f5b4c9";
    let headers = [
        ("X-Correlation-ID", correlation),
        (
            "traceparent",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
        ),
    ];
    assert_eq!(get_with(listener, "/metrics", &headers).await?.status, 200);
    assert_eq!(get_with(listener, "/metrics", &[]).await?.status, 200);

    // Сообщения обоих запросов дошли до журнала.
    let mut correlations = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while correlations.len() < 2 {
            let Some(message) = capture.next().await else {
                break;
            };
            if message.message() == "request handled" {
                correlations.push(message.correlation_id().map(str::to_owned));
            }
        }
    })
    .await
    .map_err(|_| "the requests are not handled in time")?;
    instance.stop().await;

    let requests = locked(received.as_ref());
    let (spans, resource) = spans(&requests);
    assert_eq!(
        attribute(&resource, "service.name"),
        Some("trial"),
        "{resource:?}"
    );
    assert_eq!(attribute(&resource, "service.version"), Some("0.1.0"));
    assert_eq!(
        attribute(&resource, "bootstrap.version"),
        Some(env!("CARGO_PKG_VERSION"))
    );
    let requests: Vec<&Span> = spans
        .iter()
        .filter(|span| span.name == "/metrics")
        .collect();
    assert_eq!(requests.len(), 2, "a span per request");

    // Запрос с заголовком: трассировка и родитель из заголовка, флаг записи установлен.
    let first = requests
        .iter()
        .find(|span| span.trace_id == TRACE)
        .ok_or("the request with the parent header is not exported")?;
    assert_eq!(first.parent_span_id, PARENT);
    assert_eq!(first.flags & 1, 1);
    assert_eq!(attribute(&first.attributes, "http.route"), Some("/metrics"));
    assert_eq!(attribute(&first.attributes, "http.method"), Some("GET"));
    assert_eq!(number(&first.attributes, "http.status_code"), Some(200));
    assert_eq!(
        attribute(&first.attributes, "correlation_id"),
        Some(correlation)
    );
    // Идентификаторы в атрибутах — те же, под которыми отрезок ушёл.
    assert_eq!(
        attribute(&first.attributes, "trace_id"),
        Some(hex(&TRACE).as_str())
    );
    assert_eq!(
        attribute(&first.attributes, "span_id"),
        Some(hex(&first.span_id).as_str())
    );
    assert!(
        first
            .events
            .iter()
            .any(|event| event.name == "request handled"),
        "the journal message is attached to the span: {:?}",
        first.events
    );

    // Запрос без заголовка: своя трассировка, без родителя.
    let second = requests
        .iter()
        .find(|span| span.trace_id != TRACE)
        .ok_or("the request without a parent is not exported")?;
    assert_ne!(second.trace_id, vec![0; 16]);
    assert_eq!(second.parent_span_id, Vec::<u8>::new());

    // Корреляция в журнале: из заголовка у первого запроса, новая у второго.
    assert_eq!(correlations.len(), 2);
    assert_eq!(correlations[0].as_deref(), Some(correlation));
    assert!(correlations[1].is_some());
    assert_ne!(correlations[1].as_deref(), Some(correlation));
    Ok(())
}

#[tokio::test]
async fn encrypted_collector_is_rejected_at_start() -> TestResult<()> {
    // `Instance` не выводится отладочной печатью: исход разбирается вручную.
    let error = match instance("https://collector.example:4317").await {
        Ok(_) => return Err("an encrypted collector must be rejected at startup".into()),
        Err(error) => error,
    };
    let text = error.to_string();
    assert!(text.contains("TLS"), "{text}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_is_bounded_when_the_collector_is_unreachable() -> TestResult<()> {
    let mut instance = instance(&unreachable().await?.to_string()).await?;
    let listener = instance.address().ok_or("the listener is not started")?;
    assert_eq!(get_with(listener, "/metrics", &[]).await?.status, 200);
    // Отрезки запроса накоплены, а отправить их некуда: остановка ждёт не дольше тайм-аутов.
    let started = Instant::now();
    instance.stop().await;
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "stop took {:?}",
        started.elapsed()
    );
    Ok(())
}

#[test]
fn collector_outside_the_runtime_is_an_error_not_a_panic() -> TestResult<()> {
    let (_directory, source) = Events::source(&format!(
        "{LISTENER}  tracing:\n    collector: 127.0.0.1:4317\n"
    ))?;
    let error = Builder::new(&source, Service::new("trial", "0.1.0"))
        .err()
        .ok_or("the collector is accepted outside the tokio runtime")?;
    let text = error.to_string();
    assert!(text.contains("tokio runtime"), "{text}");
    Ok(())
}
