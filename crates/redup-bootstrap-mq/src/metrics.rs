//! Метрики RabbitMQ: доставки, публикации, соединение и потребители.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use redup_bootstrap::{Counter, Histogram, Labels, Meter, MetricError, Unit};

/// Ряды доставок в обработке по очередям.
type Inflight = Arc<Mutex<BTreeMap<String, Arc<AtomicU64>>>>;

/// Инструменты метрик пакета; префикс службы добавляет счётчик метрик.
pub(crate) struct MqMetrics {
    /// Исходы доставок по очередям.
    pub(crate) consumed: Counter,
    /// Длительность обработчика доставки.
    pub(crate) handle_duration: Histogram,
    /// Исходы публикаций по exchange'ам.
    pub(crate) published: Counter,
    /// Длительность публикации до подтверждения.
    pub(crate) publish_duration: Histogram,
    /// Успешные восстановления соединения.
    pub(crate) connection_recoveries: Counter,
    /// Переоткрытия канала потребителя.
    pub(crate) consumer_restarts: Counter,
    /// Неуспешные зонды брокера.
    pub(crate) probe_failures: Counter,
    /// Брокер держит соединение в blocked.
    blocked: Arc<AtomicBool>,
    /// Доставки в обработке: одна наблюдаемая величина на очередь.
    inflight: Inflight,
}

impl MqMetrics {
    /// Заводит инструменты на счётчике метрик службы.
    pub(crate) fn new(meter: &Meter) -> Result<Self, MetricError> {
        let inflight: Inflight = Arc::new(Mutex::new(BTreeMap::new()));
        let read = Arc::clone(&inflight);
        meter.gauge(
            "mq_inflight",
            Unit::Count,
            "Deliveries in flight by queue.",
            Arc::new(move || {
                lock(&read)
                    .iter()
                    .map(|(queue, value)| {
                        (
                            value.load(Ordering::Relaxed) as f64,
                            Labels::new().with("queue", queue.as_str()),
                        )
                    })
                    .collect()
            }),
        )?;
        let blocked = Arc::new(AtomicBool::new(false));
        let read_blocked = Arc::clone(&blocked);
        meter.gauge(
            "mq_blocked",
            Unit::Count,
            "1 while the broker keeps the connection blocked.",
            Arc::new(move || {
                vec![(
                    if read_blocked.load(Ordering::Relaxed) {
                        1.0
                    } else {
                        0.0
                    },
                    Labels::new(),
                )]
            }),
        )?;
        Ok(Self {
            consumed: meter.counter("mq_consumed", Unit::Count, "Delivery outcomes by queue.")?,
            handle_duration: meter.histogram(
                "mq_handle_duration",
                Unit::Seconds,
                "Delivery handler duration.",
            )?,
            published: meter.counter(
                "mq_published",
                Unit::Count,
                "Publication outcomes by exchange.",
            )?,
            publish_duration: meter.histogram(
                "mq_publish_duration",
                Unit::Seconds,
                "Publication duration until confirmation.",
            )?,
            connection_recoveries: meter.counter(
                "mq_connection_recoveries",
                Unit::Count,
                "Successful connection recoveries.",
            )?,
            consumer_restarts: meter.counter(
                "mq_consumer_restarts",
                Unit::Count,
                "Consumer channel restarts.",
            )?,
            probe_failures: meter.counter(
                "mq_probe_failures",
                Unit::Count,
                "Failed broker probes.",
            )?,
            blocked,
            inflight,
        })
    }

    /// Заводит ряд доставок в обработке для очереди и возвращает счётчик.
    pub(crate) fn inflight_series(&self, queue: &str) -> Arc<AtomicU64> {
        let mut series = lock(&self.inflight);
        Arc::clone(
            series
                .entry(queue.to_owned())
                .or_insert_with(|| Arc::new(AtomicU64::new(0))),
        )
    }

    /// Выставить состояние blocked.
    pub(crate) fn set_blocked(&self, blocked: bool) {
        self.blocked.store(blocked, Ordering::Relaxed);
    }

    /// Привязанный счётчик доставок по очереди и исходу.
    pub(crate) fn consumed_for_outcome(&self, queue: &str, outcome: crate::MqOutcome) -> Counter {
        bind_counter(
            &self.consumed,
            Labels::new()
                .with("queue", queue)
                .with("outcome", outcome.as_str()),
        )
    }

    /// Привязанная гистограмма обработки по очереди.
    pub(crate) fn handle_duration_for(&self, queue: &str) -> Histogram {
        bind_histogram(&self.handle_duration, Labels::new().with("queue", queue))
    }

    /// Привязанный счётчик переоткрытий по очереди.
    pub(crate) fn restarts_for(&self, queue: &str) -> Counter {
        bind_counter(&self.consumer_restarts, Labels::new().with("queue", queue))
    }

    /// Привязанный счётчик публикаций по exchange'у и исходу.
    pub(crate) fn published_for_result(&self, exchange: &str, result: &str) -> Counter {
        bind_counter(
            &self.published,
            Labels::new()
                .with("exchange", exchange)
                .with("result", result),
        )
    }

    /// Привязанная гистограмма публикации по exchange'у.
    pub(crate) fn publish_duration_for(&self, exchange: &str) -> Histogram {
        bind_histogram(
            &self.publish_duration,
            Labels::new().with("exchange", exchange),
        )
    }
}

/// Привязка счётчика к меткам; нарушение контракта меток — предупреждение и базовый ряд.
fn bind_counter(counter: &Counter, labels: Labels) -> Counter {
    match counter.with(labels) {
        Ok(bound) => bound,
        Err(error) => {
            tracing::warn!(error = %error, "the RabbitMQ metric labels are not bound");
            counter.clone()
        }
    }
}

/// Привязка гистограммы к меткам; нарушение контракта меток — предупреждение и базовый ряд.
fn bind_histogram(histogram: &Histogram, labels: Labels) -> Histogram {
    match histogram.with(labels) {
        Ok(bound) => bound,
        Err(error) => {
            tracing::warn!(error = %error, "the RabbitMQ metric labels are not bound");
            histogram.clone()
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
