//! Метрики PostgreSQL: пул, накат схемы и неудачные пробы.

use std::sync::Arc;

use redup_bootstrap::{Counter, Histogram, Labels, Meter, MetricError, Unit};
use sqlx::PgPool;

/// Инструменты метрик пакета.
pub(crate) struct SqlMetrics {
    /// Длительность успешного наката.
    pub(crate) schema_init: Histogram,
    /// Число неуспешных проб базы.
    pub(crate) probe_failures: Counter,
    /// Число применённых миграций.
    pub(crate) migrations_applied: Counter,
}

impl SqlMetrics {
    /// Заводит инструменты на счётчике метрик службы.
    pub(crate) fn new(meter: &Meter) -> Result<Self, MetricError> {
        Ok(Self {
            schema_init: meter.histogram(
                "sql_schema_init",
                Unit::Seconds,
                "Schema initialization duration.",
            )?,
            probe_failures: meter.counter(
                "sql_probe_failures",
                Unit::Count,
                "Failed database probes.",
            )?,
            migrations_applied: meter.counter(
                "sql_migrations_applied",
                Unit::Count,
                "Applied schema migrations.",
            )?,
        })
    }

    /// Заводит наблюдаемую величину состояния пула.
    ///
    /// Ряды: `total` — все соединения, `idle` — свободные, `in_use` — занятые. Значения читаются
    /// у пула в момент выгрузки.
    pub(crate) fn register_pool(meter: &Meter, pool: &PgPool) -> Result<(), MetricError> {
        let pool = pool.clone();
        meter.gauge(
            "sql_pool_connections",
            Unit::Count,
            "Database pool connections by state.",
            Arc::new(move || {
                let total = f64::from(pool.size());
                let idle = pool.num_idle() as f64;
                vec![
                    (total, Labels::new().with("state", "total")),
                    (idle, Labels::new().with("state", "idle")),
                    (
                        (total - idle).max(0.0),
                        Labels::new().with("state", "in_use"),
                    ),
                ]
            }),
        )
    }
}
