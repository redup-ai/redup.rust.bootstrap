//! Реестр метрик инстанса.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

use prometheus_client::encoding::prometheus_text::encode;
use prometheus_client::metrics::counter::Counter as ClientCounter;
use prometheus_client::metrics::family::Family;
use prometheus_client::registry::Registry as ClientRegistry;

use crate::telemetry::metrics::counter::Counter;
use crate::telemetry::metrics::counter_f64::{ClientCounterF64, CounterF64};
use crate::telemetry::metrics::error::MetricError;
use crate::telemetry::metrics::family_collector::{FamilyCollector, FamilyKind};
use crate::telemetry::metrics::gauge::{ClientGaugeF64, Gauge};
use crate::telemetry::metrics::histogram::{ClientHistogramFamily, Histogram};
use crate::telemetry::metrics::histogram_constructor::HistogramConstructor;
use crate::telemetry::metrics::labels::Labels;
use crate::telemetry::metrics::read::Read;

/// Реестр метрик инстанса: имена уникальны, выгрузка — текст Prometheus.
///
/// Глобального состояния нет: каждый [`Registry`] — отдельный реестр. Выгрузка ([`render`]) идёт
/// из многих потоков одновременно и не мешает записи метрик.
///
/// [`render`]: Registry::render
#[derive(Debug, Default)]
pub(crate) struct Registry {
    /// Содержимое реестра под блокировкой: регистрация и выгрузка идут из разных потоков.
    inner: RwLock<Inner>,
}

/// Содержимое реестра.
#[derive(Debug, Default)]
struct Inner {
    /// Реестр клиента Prometheus: кодирование текста и порядок семейств — его.
    registry: ClientRegistry,
    /// Занятые имена метрик.
    names: HashSet<String>,
    /// Имена семейств с пустым описанием: их строки `# HELP` при выгрузке убираются.
    helpless: HashSet<String>,
}

impl Registry {
    /// Пустой реестр.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Счётчик с именем `name` (без `_total`: суффикс добавит выгрузка).
    pub(crate) fn counter(&self, name: &str, help: &str) -> Result<Counter, MetricError> {
        let family = Family::<Labels, ClientCounter>::default();
        self.register(name, help, FamilyKind::Counter(family.clone()))?;
        Ok(Counter::new(name, family))
    }

    /// Счётчик с дробным приращением, в тех же единицах, что и значение.
    pub(crate) fn counter_f64(&self, name: &str, help: &str) -> Result<CounterF64, MetricError> {
        let family = Family::<Labels, ClientCounterF64>::default();
        self.register(name, help, FamilyKind::CounterF64(family.clone()))?;
        Ok(CounterF64::new(family))
    }

    /// Выставляемая величина.
    pub(crate) fn gauge(&self, name: &str, help: &str) -> Result<Gauge, MetricError> {
        let family = Family::<Labels, ClientGaugeF64>::default();
        self.register(name, help, FamilyKind::Gauge(family.clone()))?;
        Ok(Gauge::new(name, family))
    }

    /// Наблюдаемая величина: значения читаются при каждой выгрузке. Перед чтением семейство
    /// очищается: исчезнувшие наборы меток не остаются в тексте устаревшими рядами. Значение с
    /// некорректным или зарезервированным именем метки пропускается, о чём пишется одна ошибка
    /// на величину.
    pub(crate) fn observable(&self, name: &str, help: &str, read: Read) -> Result<(), MetricError> {
        let family = Family::<Labels, ClientGaugeF64>::default();
        self.register(
            name,
            help,
            FamilyKind::Observable {
                family,
                read,
                reported: AtomicBool::new(false),
                guard: Mutex::new(()),
            },
        )
    }

    /// Гистограмма; `buckets` — границы корзин, `None` — корзины по умолчанию клиента.
    pub(crate) fn histogram(
        &self,
        name: &str,
        help: &str,
        buckets: Option<Vec<f64>>,
    ) -> Result<Histogram, MetricError> {
        let family: ClientHistogramFamily =
            Family::new_with_constructor(HistogramConstructor::new(buckets));
        self.register(name, help, FamilyKind::Histogram(family.clone()))?;
        Ok(Histogram::new(name, family))
    }

    /// Текст Prometheus со всеми метриками в порядке регистрации.
    pub(crate) fn render(&self) -> String {
        let inner = read_lock(&self.inner);
        let mut text = String::new();
        // Запись в String ошибок форматирования не даёт.
        let _ = encode(&mut text, &inner.registry);
        strip_helpless(&text, &inner.helpless)
    }

    /// Регистрирует семейство сборщиком реестра клиента; имя `name` должно быть свободным.
    fn register(&self, name: &str, help: &str, kind: FamilyKind) -> Result<(), MetricError> {
        let mut inner = write_lock(&self.inner);
        if inner.names.contains(name) {
            return Err(MetricError::new(format!(
                "metric name '{name}' is already registered"
            )));
        }
        let collector = FamilyCollector::new(name, help, kind);
        inner.names.insert(name.to_owned());
        if collector.help().is_empty() {
            inner.helpless.insert(collector.exposition_name());
        }
        inner.registry.register_collector(Box::new(collector));
        Ok(())
    }
}

/// Убирает строки `# HELP` семейств из `helpless`: у них описание пустое, и строка выгрузки
/// клиента состояла бы из одного имени.
fn strip_helpless(text: &str, helpless: &HashSet<String>) -> String {
    if helpless.is_empty() {
        return text.to_owned();
    }
    let mut stripped = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let droppable = line
            .strip_prefix("# HELP ")
            .and_then(|rest| rest.split_once(' '))
            .is_some_and(|(metric, help)| help == "\n" && helpless.contains(metric));
        if !droppable {
            stripped.push_str(line);
        }
    }
    stripped
}

/// Блокирует реестр на чтение, переживая отравление паникой внутри него.
fn read_lock(inner: &RwLock<Inner>) -> RwLockReadGuard<'_, Inner> {
    match inner.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Блокирует реестр на запись, переживая отравление паникой внутри него.
fn write_lock(inner: &RwLock<Inner>) -> RwLockWriteGuard<'_, Inner> {
    match inner.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
