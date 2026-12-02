//! Семейство метрик в реестре: сборщик, выгружающий семейство текстом Prometheus.

use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use prometheus_client::collector::Collector;
use prometheus_client::encoding::{DescriptorEncoder, EncodeMetric};
use prometheus_client::metrics::MetricType;
use prometheus_client::metrics::counter::Counter as ClientCounter;
use prometheus_client::metrics::family::Family;

use crate::telemetry::metrics::counter_f64::ClientCounterF64;
use crate::telemetry::metrics::gauge::ClientGaugeF64;
use crate::telemetry::metrics::histogram::ClientHistogramFamily;
use crate::telemetry::metrics::instrument::lock_mutex;
use crate::telemetry::metrics::labels::Labels;
use crate::telemetry::metrics::names::check_label_name;
use crate::telemetry::metrics::read::Read;

/// Семейство метрик в реестре по виду инструмента.
pub(crate) enum FamilyKind {
    /// Счётчик.
    Counter(Family<Labels, ClientCounter>),
    /// Счётчик с дробным приращением.
    CounterF64(Family<Labels, ClientCounterF64>),
    /// Выставляемая величина.
    Gauge(Family<Labels, ClientGaugeF64>),
    /// Гистограмма.
    Histogram(ClientHistogramFamily),
    /// Наблюдаемая величина: перед выгрузкой семейство очищается и заполняется из `read`;
    /// `reported` не даёт писать об одной величине больше одной ошибки за выгрузку, `guard`
    /// делает очистку, чтение и заполнение атомарными для одновременных выгрузок.
    Observable {
        /// Семейство величины.
        family: Family<Labels, ClientGaugeF64>,
        /// Чтение значений на момент выгрузки.
        read: Read,
        /// Флаг «ошибка уже написана за эту выгрузку».
        reported: AtomicBool,
        /// Блокировка на время очистки, чтения и заполнения.
        guard: Mutex<()>,
    },
}

impl fmt::Debug for FamilyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Counter(family) => f.debug_tuple("Counter").field(family).finish(),
            Self::CounterF64(family) => f.debug_tuple("CounterF64").field(family).finish(),
            Self::Gauge(family) => f.debug_tuple("Gauge").field(family).finish(),
            Self::Histogram(family) => f.debug_tuple("Histogram").field(family).finish(),
            Self::Observable { family, .. } => f
                .debug_struct("Observable")
                .field("family", family)
                .finish_non_exhaustive(),
        }
    }
}

impl FamilyKind {
    /// Вид метрики для описания семейства.
    fn metric_type(&self) -> MetricType {
        match self {
            Self::Counter(_) | Self::CounterF64(_) => MetricType::Counter,
            Self::Gauge(_) | Self::Observable { .. } => MetricType::Gauge,
            Self::Histogram(_) => MetricType::Histogram,
        }
    }
}

/// Сборщик семейства метрик: описание и ряды семейства при каждой выгрузке.
#[derive(Debug)]
pub(crate) struct FamilyCollector {
    /// Имя метрики, окончательное.
    name: String,
    /// Описание метрики; пустое описание строки `# HELP` не даёт.
    help: String,
    /// Семейство по виду инструмента.
    kind: FamilyKind,
}

impl FamilyCollector {
    /// Сборщик с именем `name`, описанием `help` и семейством `kind`.
    pub(crate) fn new(name: &str, help: &str, kind: FamilyKind) -> Self {
        Self {
            name: name.to_owned(),
            help: help.to_owned(),
            kind,
        }
    }

    /// Имя семейства в выгрузке: у счётчика описание и тип идут под именем с `_total`.
    pub(crate) fn exposition_name(&self) -> String {
        match self.kind {
            FamilyKind::Counter(_) | FamilyKind::CounterF64(_) => format!("{}_total", self.name),
            _ => self.name.clone(),
        }
    }

    /// Описание семейства.
    pub(crate) fn help(&self) -> &str {
        &self.help
    }
}

impl Collector for FamilyCollector {
    fn encode(&self, mut encoder: DescriptorEncoder<'_>) -> Result<(), fmt::Error> {
        // Привязка блокировки наблюдаемой величины живёт до конца функции, чтобы одновременная
        // выгрузка не очистила семейство посреди записи его рядов.
        let _observable = match &self.kind {
            FamilyKind::Observable {
                family,
                read,
                reported,
                guard,
            } => {
                let guard = lock_mutex(guard);
                reported.store(false, Ordering::Release);
                family.clear();
                for (value, labels) in read() {
                    let problem = labels
                        .names()
                        .into_iter()
                        .find_map(|name| check_label_name(name).err());
                    match problem {
                        Some(error) => {
                            if !reported.swap(true, Ordering::AcqRel) {
                                tracing::error!(
                                    metric = self.name.as_str(),
                                    error = %error,
                                    "observable value skipped: the label name is invalid or \
                                     reserved by the metrics scraper"
                                );
                            }
                        }
                        None => {
                            family.get_or_create(&labels).set(value);
                        }
                    }
                }
                Some(guard)
            }
            _ => None,
        };
        let metric_encoder =
            encoder.encode_descriptor(&self.name, &self.help, None, self.kind.metric_type())?;
        match &self.kind {
            FamilyKind::Counter(family) => family.encode(metric_encoder),
            FamilyKind::CounterF64(family) => family.encode(metric_encoder),
            FamilyKind::Gauge(family) | FamilyKind::Observable { family, .. } => {
                family.encode(metric_encoder)
            }
            FamilyKind::Histogram(family) => family.encode(metric_encoder),
        }
    }
}
