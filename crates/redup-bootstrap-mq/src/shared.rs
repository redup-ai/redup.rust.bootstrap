//! Общее состояние модуля, потребителей и публикаторов.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use redup_bootstrap::{Dependency, Health, Load};
use tokio_util::sync::CancellationToken;

use crate::config::MqConfig;
use crate::connection::ConnectionManager;
use crate::delivery::MqDelivery;
use crate::error::MqError;
use crate::headers::{MqHeaderNames, MqHeaders};
use crate::metrics::MqMetrics;
use crate::publisher::MqPublisher;
use crate::queue::MqQueue;
use crate::setup::MqSetup;

/// Всё, что делят модуль, потребители и публикаторы.
pub(crate) struct MqShared {
    pub(crate) config: Arc<MqConfig>,
    pub(crate) setup: Arc<MqSetup>,
    pub(crate) connection: Arc<ConnectionManager>,
    pub(crate) metrics: Arc<MqMetrics>,
    pub(crate) health: Health,
    pub(crate) load: Load,
    pub(crate) token: CancellationToken,
    pub(crate) drain: CancellationToken,
    retry: OnceLock<Arc<MqPublisher>>,
    dependency: OnceLock<Dependency>,
    closed: AtomicBool,
}

impl MqShared {
    /// Общее состояние модуля.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        config: Arc<MqConfig>,
        setup: Arc<MqSetup>,
        connection: Arc<ConnectionManager>,
        metrics: Arc<MqMetrics>,
        health: Health,
        load: Load,
        token: CancellationToken,
        drain: CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            setup,
            connection,
            metrics,
            health,
            load,
            token,
            drain,
            retry: OnceLock::new(),
            dependency: OnceLock::new(),
            closed: AtomicBool::new(false),
        })
    }

    /// Запомнить зависимость `rabbitmq:{vhost}`: потребители ждут её готовности.
    pub(crate) fn set_dependency(&self, dependency: Dependency) {
        let _ = self.dependency.set(dependency);
    }

    /// Зависимость, если модуль уже её зарегистрировал.
    pub(crate) fn dependency(&self) -> Option<&Dependency> {
        self.dependency.get()
    }

    /// Модуль перестаёт брать новую работу.
    pub(crate) fn is_stopping(&self) -> bool {
        self.drain.is_cancelled() || self.token.is_cancelled()
    }

    /// Модуль остановлен.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Отметить модуль остановленным.
    pub(crate) fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    /// Публикатор повторов в default exchange, открываемый при первом повторе.
    pub(crate) fn retry_publisher(self: &Arc<Self>) -> Arc<MqPublisher> {
        Arc::clone(self.retry.get_or_init(|| {
            Arc::new(MqPublisher::new(
                Arc::clone(self),
                String::new(),
                crate::publisher::MqPublishOptions::default(),
            ))
        }))
    }

    /// Опубликовать копию сообщения в `{queue}.retry`.
    ///
    /// Копия несёт все исходные заголовки, включая `x-death`; `x-attempt` увеличивается,
    /// исходные exchange и routing key записываются в `x-origin-*`.
    pub(crate) async fn publish_retry(
        self: &Arc<Self>,
        queue: &MqQueue,
        delivery: &MqDelivery,
    ) -> Result<(), MqError> {
        let Some(retry_queue) = queue.retry_queue() else {
            return Err(MqError::NotReady(format!(
                "queue '{}' has no retry queue",
                queue.name()
            )));
        };
        let mut headers = delivery.headers().to_arguments();
        headers.insert(
            MqHeaderNames::ATTEMPT,
            i64::from(delivery.attempt().saturating_add(1)),
        );
        headers.insert(MqHeaderNames::ORIGIN_EXCHANGE, delivery.exchange());
        headers.insert(MqHeaderNames::ORIGIN_ROUTING_KEY, delivery.routing_key());
        let table = headers.to_field_table();
        let headers = MqHeaders::from_field_table(Some(&table));
        let properties = delivery.properties().to_basic(&headers);
        self.retry_publisher()
            .publish_raw(
                retry_queue,
                properties,
                delivery.body(),
                &CancellationToken::new(),
            )
            .await
    }

    /// Записать проблему канала потребителя в здоровье модуля.
    pub(crate) fn set_consumer_problem(&self, queue: &str, reason: &str) {
        self.health.problem(
            format!("consumer:{queue}"),
            format!("consumer channel of queue '{queue}' is closed: {reason}"),
        );
    }

    /// Снять проблему канала потребителя.
    pub(crate) fn clear_consumer_problem(&self, queue: &str) {
        self.health.clear_problem(&format!("consumer:{queue}"));
    }
}
