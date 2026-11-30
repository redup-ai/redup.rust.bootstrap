//! RabbitMQ как зависимость службы: топология, публикация и потребление.
//!
//! Наличие секции `mq` включает модуль [`MqModule`]; служба, которой брокер нужен обязательно,
//! добавляет его через [`redup_bootstrap::Builder::add`], и тогда отсутствие секции роняет старт.
//! Топология описывается кодом в [`MqSetup`] и объявляется инициализацией зависимости по политике
//! `mq.init`; та же функция [`MqTopology::apply`] служит командой ручного объявления топологии
//! утилиты службы.
//!
//! Модуль владеет одним соединением и зависимостью `rabbitmq:{vhost}`. Восстановление соединения,
//! объявленной топологии, каналов и подписок выполняет клиент; поверх него пакет задаёт исходы
//! доставки, повторы через `{queue}.retry`, dead-letter-очередь `{queue}.dlq`, подтверждения
//! публикации и дренаж при остановке.
//!
//! ```
//! use redup_bootstrap_mq::{MqModule, MqSetup};
//!
//! # fn topology() -> Result<MqSetup, redup_bootstrap_mq::MqError> {
//! let setup = MqSetup::new()
//!     .queue("notes", |queue| queue.dead_letter().retry(std::time::Duration::from_secs(5)))?
//!     .exchange("notes", redup_bootstrap_mq::MqExchangeType::Topic)?
//!     .bind("notes", "notes", "notes.created")?;
//! # Ok(setup)
//! # }
//! ```
//!
//! Потребитель возвращает [`MqOutcome`], а не подтверждает доставку сам: подтверждение, повтор,
//! возврат в очередь и отказ выполняет пакет. Обработчик обязан быть идемпотентным — доставка
//! гарантируется не менее одного раза.

mod binding;
mod config;
mod connection;
mod consumer;
mod delivery;
mod error;
mod exchange;
mod headers;
mod init;
mod message;
mod metrics;
mod module;
mod probe;
mod properties;
mod publisher;
mod queue;
mod serialize;
mod setup;
mod shared;
mod topology;
mod value;

#[cfg(feature = "testing")]
pub mod testing;

pub use crate::binding::MqBinding;
pub use crate::config::{DEFAULT_PORT, DEFAULT_TLS_PORT, MqConfig};
pub use crate::consumer::{MqConsumeOptions, MqConsumer, MqConsumerState, UNLIMITED_ATTEMPTS};
pub use crate::delivery::{MqDelivery, MqOutcome};
pub use crate::error::{MqError, MqPublishError, MqPublishFailure};
pub use crate::exchange::{MqExchange, MqExchangeType};
pub use crate::headers::{MqHeaderError, MqHeaderNames, MqHeaders};
pub use crate::init::MqInit;
pub use crate::message::MqMessage;
pub use crate::module::MqModule;
pub use crate::properties::MqProperties;
pub use crate::publisher::{MqPublishOptions, MqPublisher};
pub use crate::queue::{MqQueue, MqQueueBuilder, MqQueueKind};
pub use crate::serialize::{JsonSerializer, MqSerializer, ProtobufSerializer, RawSerializer};
pub use crate::setup::MqSetup;
pub use crate::topology::MqTopology;
pub use crate::value::{MqArguments, MqValue};
