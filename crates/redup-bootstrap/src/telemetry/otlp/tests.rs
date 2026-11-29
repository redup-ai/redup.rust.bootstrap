//! Проверки экспорта без сети: контекст родителя и согласие идентификаторов журнала с отрезком.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use opentelemetry::trace::TraceContextExt as _;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use tracing_subscriber::layer::SubscriberExt as _;

use super::exporter::Exporter;
use super::parent::context;
use crate::telemetry::journal::{Journal, Output};
use crate::telemetry::logs_config::LogsConfig;
use crate::telemetry::request::open_with;
use crate::telemetry::service::Service;
use crate::telemetry::template::Template;
use crate::telemetry::traceparent::{SpanId, TraceId, TraceParent, hex};
use crate::telemetry::{Level, traceparent::HEADER};

const TRACE: [u8; 16] = [
    0x4b, 0xf9, 0x2f, 0x35, 0x77, 0xb3, 0x4d, 0xa6, 0xa3, 0xce, 0x92, 0x9d, 0x0e, 0x0e, 0x47, 0x36,
];
const SPAN: [u8; 8] = [0x00, 0xf0, 0x67, 0xaa, 0x0b, 0xa9, 0x02, 0xb7];
const FRESH_TRACE: TraceId = [0x11; 16];
const FRESH_SPAN: SpanId = [0x22; 8];

fn parent(sampled: bool) -> TraceParent {
    TraceParent {
        trace_id: TRACE,
        span_id: SPAN,
        sampled,
    }
}

#[test]
fn context_carries_the_identifiers_of_the_parent() {
    let context = context(parent(true), "vendor=1");
    let span_context = context.span().span_context().clone();
    assert_eq!(
        span_context.trace_id().to_bytes(),
        [
            0x4b, 0xf9, 0x2f, 0x35, 0x77, 0xb3, 0x4d, 0xa6, 0xa3, 0xce, 0x92, 0x9d, 0x0e, 0x0e,
            0x47, 0x36
        ]
    );
    assert!(span_context.is_remote());
    assert!(span_context.is_valid());
    assert!(span_context.trace_flags().is_sampled());
    assert_eq!(span_context.trace_state().header(), "vendor=1");
}

#[test]
fn broken_trace_state_is_replaced_by_empty() {
    let context = context(parent(false), "broken key value");
    let span_context = context.span().span_context().clone();
    assert!(!span_context.trace_flags().is_sampled());
    assert_eq!(span_context.trace_state().header(), "");
}

/// Адрес коллектора на порту, где никто не слушает.
async fn unreachable_collector() -> redup_primitives::Address {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = redup_primitives::Address::parse(&format!(
        "127.0.0.1:{}",
        listener.local_addr().expect("the address").port()
    ))
    .expect("a collector address");
    drop(listener);
    address
}

/// Пишет сообщение внутри отрезка, открытого с заголовками `headers`, и возвращает
/// идентификаторы отрезка из подписки (под ними он уходит в коллектор) и из строки журнала.
async fn journal_line(headers: HeaderMap) -> ((TraceId, SpanId), (String, String)) {
    let exporter = Exporter::new(
        &unreachable_collector().await,
        &Service::new("trial", "0.1.0"),
    )
    .expect("the exporter is created inside the runtime");
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let journal = Journal::new(
        LogsConfig::with(Level::Trace, Template::Json),
        Service::new("trial", "0.1.0"),
        Output::Buffer(Arc::clone(&buffer)),
        crate::telemetry::journal::system_clock(),
    );
    let subscriber = tracing_subscriber::registry()
        .with(exporter.layer())
        .with(journal);
    let started = Instant::now();
    let exported;
    {
        let _default = tracing::subscriber::set_default(subscriber);
        let opened = open_with(&headers, "/readyz", "GET", FRESH_TRACE, FRESH_SPAN);
        let span = opened.span;
        let context = span.context();
        let span_context = context.span().span_context().clone();
        assert!(span_context.is_valid(), "the layer is in the subscription");
        exported = (
            span_context.trace_id().to_bytes(),
            span_context.span_id().to_bytes(),
        );
        {
            let _entered = span.enter();
            tracing::info!("handled");
        }
    }
    // Остановка ограничена тайм-аутами даже при недоступном коллекторе; ошибка допустима.
    let _ = exporter.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "shutdown took {:?}",
        started.elapsed()
    );
    let text = {
        let mut buffer = buffer.lock().expect("the buffer");
        String::from_utf8(std::mem::take(&mut *buffer)).expect("UTF-8")
    };
    let line: serde_json::Value = serde_json::from_str(text.trim_end()).expect("a JSON line");
    let trace_id = line["EventProperties"]["traceId"]
        .as_str()
        .expect("traceId")
        .to_owned();
    let span_id = line["EventProperties"]["spanId"]
        .as_str()
        .expect("spanId")
        .to_owned();
    (exported, (trace_id, span_id))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn journal_identifiers_are_those_of_the_exported_span() {
    // Запрос с родителем: трассировка родителя и новый отрезок — те же, что уходят в коллектор.
    let mut headers = HeaderMap::new();
    headers.insert(
        HEADER,
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
            .parse()
            .expect("a header value"),
    );
    let ((trace_id, span_id), journal) = journal_line(headers).await;
    assert_eq!(trace_id, TRACE);
    assert_ne!(span_id, SPAN);
    assert_eq!(journal, (hex(&trace_id), hex(&span_id)));

    // Запрос без родителя: трассировка начинается здесь — идентификатор не из запасной пары.
    let ((trace_id, span_id), journal) = journal_line(HeaderMap::new()).await;
    assert_ne!(trace_id, FRESH_TRACE);
    assert_ne!(span_id, FRESH_SPAN);
    assert_eq!(journal, (hex(&trace_id), hex(&span_id)));
}
