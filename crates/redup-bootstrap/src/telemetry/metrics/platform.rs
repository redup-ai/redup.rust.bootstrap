//! Метрики самой платформы: имена без префикса службы.

use std::sync::Mutex;
use std::time::Duration;

use redup_abstractions::DependencyInfo;

use crate::telemetry::histogram_config::HistogramConfig;
use crate::telemetry::load::{Load, LoadKind};
use crate::telemetry::load_weights::LoadWeights;
use crate::telemetry::metrics::process::Process;
use crate::telemetry::metrics::{
    Counter, CounterF64, Gauge, Histogram, Labels, MetricError, Registry,
};
use crate::telemetry::metrics_config::MetricsConfig;
use crate::telemetry::service::Service;

/// Подводимые счётчики: три вида работы, обобщённая нагрузка и её повтор для автоскейлинга.
const MIRRORED: usize = 5;

/// Место обобщённой нагрузки среди подводимых счётчиков.
const COMPOSITE: usize = 3;

/// Место повтора обобщённой нагрузки под именем для автоскейлинга.
const SERVICE: usize = 4;

/// Счётчики процессорного времени: всего, пользователя и системы.
const CPU: usize = 3;

/// Окна скользящих средних: число в названии метрики и слово в описании.
const WINDOWS: [(&str, &str); 3] = [("1", "минуту"), ("5", "минут"), ("15", "минут")];

/// Метрики платформы. Значения подводятся к текущим при каждой выгрузке.
#[derive(Debug)]
pub(crate) struct Platform {
    work: [Counter; 3],
    total: [Counter; 2],
    averages: [[Gauge; 3]; 3],
    weights: LoadWeights,
    memory: [Gauge; 2],
    cpu: [CounterF64; CPU],
    started: Gauge,
    threads: Gauge,
    open_fds: Gauge,
    max_fds: Gauge,
    http: Histogram,
    rest_call: Histogram,
    grpc_started: Counter,
    grpc_handled: Counter,
    dependency: [Gauge; 2],
    reported: Mutex<[u64; MIRRORED]>,
    reported_cpu: Mutex<[f64; CPU]>,
}

/// Зависимость одной метрики: модуль, имя и состояние.
#[derive(Debug, Clone)]
pub(crate) struct DependencyMetric<'a> {
    /// Модуль, который зарегистрировал зависимость.
    pub(crate) module: &'static str,
    /// Имя зависимости.
    pub(crate) name: &'a str,
    /// Состояние на момент выгрузки.
    pub(crate) info: DependencyInfo,
}

impl Platform {
    /// Регистрирует метрики платформы в реестре `registry`.
    pub(crate) fn register(
        registry: &Registry,
        service: &Service,
        config: &MetricsConfig,
    ) -> Result<Self, MetricError> {
        let bootstrap_version = env!("CARGO_PKG_VERSION");
        let build = Labels::new()
            .with("version", service.version())
            .with("bootstrap_version", bootstrap_version);
        registry
            .gauge("build_info", "Версии службы и платформы.")?
            .with(build)?
            .set(1.0);
        let target = Labels::new()
            .with("service_name", service.name())
            .with("service_version", service.version())
            .with("bootstrap_version", bootstrap_version);
        registry
            .gauge("target_info", "Служба, от которой получены метрики.")?
            .with(target)?
            .set(1.0);
        let dependency = [
            registry.gauge(
                "dependency_state",
                "Состояние зависимости: 0 — не проверялась, 1 — инициализация, 2 — доступна, \
                 3 — недоступна.",
            )?,
            registry.gauge(
                "dependency_up",
                "Доступна ли зависимость: 1 — доступна, 0 — иначе.",
            )?,
        ];
        let work = [
            registry.counter(
                "incoming_load",
                "Суммарное время входящих вызовов, в миллисекундах.",
            )?,
            registry.counter(
                "outgoing_load",
                "Суммарное время исходящих вызовов, в миллисекундах.",
            )?,
            registry.counter(
                "worker_load",
                "Суммарное время фоновой работы, в миллисекундах.",
            )?,
        ];
        let total = [
            registry.counter(
                "load",
                "Обобщённая нагрузка: взвешенная сумма времени трёх видов работы, в \
                 миллисекундах.",
            )?,
            registry.counter(
                "service_load",
                "Нагрузка службы — то же, что `load_total`; читает автоскейлинг.",
            )?,
        ];
        if let Some(optimal) = config.optimal_average_load() {
            registry
                .gauge("load_average_optimal", "Целевая нагрузка автоскейлинга.")?
                .set(optimal);
        }
        let averages = [
            average_gauges(registry, "incoming", "входящая")?,
            average_gauges(registry, "outgoing", "исходящая")?,
            average_gauges(registry, "worker", "фоновая")?,
        ];
        let memory = [
            registry.gauge(
                "mem_working_set_bytes",
                "Резидентная память процесса, в байтах.",
            )?,
            registry.gauge(
                "process_resident_memory_bytes",
                "Резидентная память процесса, в байтах.",
            )?,
        ];
        let cpu = [
            registry.counter_f64(
                "process_cpu_seconds",
                "Время процессора с момента старта процесса, в секундах.",
            )?,
            registry.counter_f64(
                "process_cpu_user_seconds",
                "Время процессора в пользовательском режиме с момента старта процесса, \
                 в секундах.",
            )?,
            registry.counter_f64(
                "process_cpu_system_seconds",
                "Время процессора в режиме ядра с момента старта процесса, в секундах.",
            )?,
        ];
        let started = registry.gauge(
            "process_start_time_seconds",
            "Момент старта процесса, в секундах с начала эпохи.",
        )?;
        let threads = registry.gauge("process_threads", "Число потоков процесса.")?;
        let open_fds = registry.gauge(
            "process_open_fds",
            "Число открытых файловых дескрипторов процесса.",
        )?;
        let max_fds = registry.gauge(
            "process_max_fds",
            "Мягкий предел открытых файловых дескрипторов процесса.",
        )?;
        let seconds = config.histogram().seconds().to_vec();
        let buckets = (!seconds.is_empty()).then_some(seconds);
        let http = registry.histogram(
            "http_server_request_duration_seconds",
            "Длительность HTTP-запросов, в секундах.",
            buckets,
        )?;
        let rest_call = registry.histogram(
            "rest_call",
            "Длительность запросов к путям инфраструктуры, в миллисекундах.",
            Some(HistogramConfig::DEFAULT.to_vec()),
        )?;
        let grpc_started = registry.counter(
            "grpc_server_started",
            "Число начатых входящих gRPC-вызовов по видам.",
        )?;
        let grpc_handled = registry.counter(
            "grpc_server_handled",
            "Число завершённых входящих gRPC-вызовов по методам и кодам завершения.",
        )?;
        // Счётчики выходят с нулём до первой записи: ряд с нулём читается так же, как с значением.
        for counter in work.iter().chain(&total) {
            counter.increment(0);
        }
        for counter in &cpu {
            counter.increment(0.0);
        }
        Ok(Self {
            work,
            total,
            averages,
            weights: config.load(),
            memory,
            cpu,
            started,
            threads,
            open_fds,
            max_fds,
            http,
            rest_call,
            grpc_started,
            grpc_handled,
            dependency,
            reported: Mutex::new([0; MIRRORED]),
            reported_cpu: Mutex::new([0.0; CPU]),
        })
    }

    /// Записывает начало входящего gRPC-вызова вида `kind` (фоновые вызовы — `unary`, если вид
    /// неизвестен).
    pub(crate) fn grpc_started(&self, kind: redup_bootstrap_grpc::CallKind) {
        let labels = Labels::new().with("grpc_type", kind.name());
        if let Ok(counter) = self.grpc_started.with(labels) {
            counter.increment(1);
        }
    }

    /// Записывает завершение входящего gRPC-вызова: полный путь метода и код.
    pub(crate) fn grpc_handled(&self, method: &str, code: tonic::Code) {
        let labels = Labels::new()
            .with("grpc_method", method)
            .with("grpc_code", redup_bootstrap_client::code_name(code));
        if let Ok(counter) = self.grpc_handled.with(labels) {
            counter.increment(1);
        }
    }

    /// Записывает длительность запроса к пути инфраструктуры.
    pub(crate) fn rest_call(&self, elapsed: Duration) {
        self.rest_call.observe(millis(elapsed) as f64);
    }

    /// Записывает HTTP-запрос: метод, код ответа, маршрут, версия протокола и длительность.
    pub(crate) fn http_request(
        &self,
        method: &str,
        status: u16,
        route: &str,
        version: &str,
        elapsed: Duration,
    ) {
        let labels = Labels::new()
            .with("http_request_method", method)
            .with("http_response_status_code", status.to_string())
            .with("http_route", route)
            .with("network_protocol_version", version)
            .with("url_scheme", "http");
        if let Ok(histogram) = self.http.with(labels) {
            histogram.observe(elapsed.as_secs_f64());
        }
    }

    /// Подводит значения метрик к состоянию нагрузки `load`, процесса и зависимостей.
    pub(crate) fn refresh(&self, load: &Load, dependencies: &[DependencyMetric<'_>]) {
        let mut reported = lock(&self.reported);
        let mut composite = 0.0;
        for (index, kind) in LoadKind::ALL.into_iter().enumerate() {
            let millis = millis(load.total(kind));
            advance(&self.work[index], &mut reported[index], millis);
            let average = load.average(kind);
            let values = [
                average.one_minute(),
                average.five_minutes(),
                average.fifteen_minutes(),
            ];
            for (gauge, value) in self.averages[index].iter().zip(values) {
                gauge.set(value);
            }
            let weight = match kind {
                LoadKind::Incoming => self.weights.incoming_weight(),
                LoadKind::Outgoing => self.weights.outgoing_weight(),
                LoadKind::Worker => self.weights.working_weight(),
            };
            composite += millis as f64 * weight;
        }
        let composite = composite / self.weights.denominator();
        let composite = if composite.is_finite() {
            composite.clamp(0.0, u64::MAX as f64) as u64
        } else {
            0
        };
        advance(&self.total[0], &mut reported[COMPOSITE], composite);
        advance(&self.total[1], &mut reported[SERVICE], composite);
        if let Some(resident) = crate::memory::resident_bytes() {
            for gauge in &self.memory {
                gauge.set(resident as f64);
            }
        }
        if let Some(process) = Process::read() {
            let values = [
                process.cpu.as_secs_f64(),
                process.cpu_user.as_secs_f64(),
                process.cpu_system.as_secs_f64(),
            ];
            let mut reported_cpu = lock(&self.reported_cpu);
            for ((counter, reported), value) in
                self.cpu.iter().zip(reported_cpu.iter_mut()).zip(values)
            {
                advance_f64(counter, reported, value);
            }
            self.started.set(process.started_at as f64);
            if let Some(threads) = process.threads {
                self.threads.set(threads as f64);
            }
            if let Some(open_fds) = process.open_fds {
                self.open_fds.set(open_fds as f64);
            }
            if let Some(max_fds) = process.max_fds {
                self.max_fds.set(max_fds as f64);
            }
        }
        for metric in dependencies {
            let labels = Labels::new()
                .with("module", metric.module)
                .with("dependency", metric.name);
            if let Ok(gauge) = self.dependency[0].with(labels.clone()) {
                gauge.set(metric.info.state() as u8 as f64);
            }
            let up = f64::from(u8::from(
                metric.info.state() == redup_abstractions::DependencyState::Up,
            ));
            if let Ok(gauge) = self.dependency[1].with(labels) {
                gauge.set(up);
            }
        }
    }
}

/// Регистрирует три средних нагрузки вида `kind` (в имени метрики) за 1, 5 и 15 минут; `what` —
/// вид нагрузки в именительном падеже.
fn average_gauges(registry: &Registry, kind: &str, what: &str) -> Result<[Gauge; 3], MetricError> {
    let mut gauges = Vec::with_capacity(WINDOWS.len());
    for (window, unit) in WINDOWS {
        gauges.push(registry.gauge(
            &format!("{kind}_load_average_{window}"),
            &format!("Средняя {what} нагрузка за {window} {unit}."),
        )?);
    }
    Ok([gauges.remove(0), gauges.remove(0), gauges.remove(0)])
}

/// Переводит счётчик к значению `current`, если оно выросло.
fn advance(counter: &Counter, reported: &mut u64, current: u64) {
    if current > *reported {
        counter.increment(current - *reported);
        *reported = current;
    }
}

/// Переводит дробный счётчик к значению `current`, если оно выросло.
fn advance_f64(counter: &CounterF64, reported: &mut f64, current: f64) {
    if current > *reported {
        counter.increment(current - *reported);
        *reported = current;
    }
}

/// Целое число миллисекунд в длительности.
fn millis(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{Platform, Process};
    use crate::telemetry::load::Load;
    use crate::telemetry::metrics::Registry;
    use crate::telemetry::metrics_config::MetricsConfig;
    use crate::telemetry::service::Service;

    #[test]
    fn process_cpu_is_exposed_in_seconds() {
        let registry = Registry::new();
        let platform = Platform::register(
            &registry,
            &Service::new("trial", "0.0.0"),
            &MetricsConfig::default(),
        )
        .expect("the platform metrics");
        let before = Process::read().expect("the process statistics");
        let mut sum = 0u64;
        for value in 0..5_000_000u64 {
            sum = sum.wrapping_add(value);
        }
        assert!(sum > 0);
        platform.refresh(&Load::new(), &[]);
        let after = Process::read().expect("the process statistics");
        let text = registry.render();
        for (metric, before, after) in [
            (
                "process_cpu_seconds_total",
                before.cpu.as_secs_f64(),
                after.cpu.as_secs_f64(),
            ),
            (
                "process_cpu_user_seconds_total",
                before.cpu_user.as_secs_f64(),
                after.cpu_user.as_secs_f64(),
            ),
            (
                "process_cpu_system_seconds_total",
                before.cpu_system.as_secs_f64(),
                after.cpu_system.as_secs_f64(),
            ),
        ] {
            let missing = format!("missing {metric} in the exposition:\n{text}");
            let value = text
                .lines()
                .find_map(|line| line.strip_prefix(&format!("{metric} ")))
                .and_then(|value| value.parse::<f64>().ok())
                .expect(&missing);
            assert!(
                value >= before && value <= after + 1e-6,
                "{metric} is not in seconds: {value}, expected {before}..={after}\n{text}"
            );
        }
    }
}
