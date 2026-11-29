//! Тесты счётчика метрик для модулей: префикс, суффикс единицы и правила имён.

use std::sync::Arc;

use super::common::{histogram_buckets, scalar, scrape};
use crate::telemetry::HistogramConfig;
use crate::telemetry::metrics::unit::Unit;
use crate::telemetry::metrics::{Labels, Meter, Registry};

#[test]
fn meter_adds_prefix_and_unit_suffix() {
    let registry = Arc::new(Registry::new());
    let meter = Meter::new(registry.clone(), "service", HistogramConfig::default());
    meter
        .counter("load", Unit::Count, "Load")
        .expect("the counter")
        .increment(5);
    meter
        .counter("volume", Unit::Bytes, "Volume")
        .expect("the counter")
        .increment(2);
    meter
        .gauge(
            "ratio",
            Unit::Ratio,
            "Ratio",
            Arc::new(|| Vec::from([(0.5, Labels::new())])),
        )
        .expect("the gauge");
    meter
        .histogram("stage", Unit::Seconds, "Stage")
        .expect("the histogram")
        .observe(0.2);

    let exposition = scrape(&registry.render());
    assert_eq!(scalar(&exposition, "service_load_total"), Some(5.0));
    assert_eq!(scalar(&exposition, "service_volume_bytes_total"), Some(2.0));
    assert_eq!(scalar(&exposition, "service_ratio_ratio"), Some(0.5));
    assert_eq!(scalar(&exposition, "service_stage_seconds_sum"), Some(0.2));
    assert_eq!(
        scalar(&exposition, "service_stage_seconds_count"),
        Some(1.0)
    );
    let mut expected: Vec<f64> = HistogramConfig::default().seconds().to_vec();
    expected.push(f64::INFINITY);
    let bounds: Vec<f64> = histogram_buckets(&exposition, "service_stage_seconds")
        .iter()
        .map(|(bound, _)| *bound)
        .collect();
    assert_eq!(bounds, expected);
}

#[test]
fn module_names_follow_the_rules() {
    let meter = Meter::new(
        Arc::new(Registry::new()),
        "service",
        HistogramConfig::default(),
    );
    for name in [
        "",
        "1load",
        "Load",
        "lo-ad",
        "lo ad",
        "_load",
        "load_",
        "lo__ad",
        "нагрузка",
    ] {
        let error = meter
            .counter(name, Unit::Count, "help")
            .expect_err("the invalid name is rejected");
        assert!(error.to_string().starts_with("metric name"), "{error}");
    }
    assert!(meter.counter("load", Unit::Count, "help").is_ok());
}

#[test]
fn reserved_suffixes_are_rejected() {
    let meter = Meter::new(
        Arc::new(Registry::new()),
        "service",
        HistogramConfig::default(),
    );
    for name in [
        "load_seconds",
        "load_bytes",
        "load_ratio",
        "load_total",
        "load_ms",
    ] {
        let error = meter
            .counter(name, Unit::Count, "help")
            .expect_err("the reserved suffix is rejected");
        assert!(error.to_string().contains("must not end with"), "{error}");
    }
    for name in ["events_bucket", "events_sum", "events_count"] {
        let error = meter
            .histogram(name, Unit::Count, "help")
            .expect_err("the histogram suffix is rejected");
        assert!(error.to_string().contains("must not end with"), "{error}");
    }
}

#[test]
fn duplicate_name_is_rejected_by_the_meter() {
    let registry = Arc::new(Registry::new());
    let meter = Meter::new(registry.clone(), "service", HistogramConfig::default());
    meter
        .counter("load", Unit::Count, "Load")
        .expect("the counter");
    let error = meter
        .counter("load", Unit::Count, "Load again")
        .expect_err("the duplicate is rejected");
    assert!(error.to_string().contains("service_load"), "{error}");
    assert!(
        meter
            .gauge(
                "load",
                Unit::Count,
                "Load",
                Arc::new(|| Vec::from([(1.0, Labels::new())])),
            )
            .is_err()
    );
    assert!(meter.histogram("load", Unit::Count, "Load").is_err());
    // В другом реестре то же имя свободно.
    let other = Meter::new(
        Arc::new(Registry::new()),
        "service",
        HistogramConfig::default(),
    );
    assert!(other.counter("load", Unit::Count, "Load").is_ok());
}

#[test]
fn label_names_follow_the_rules() {
    let meter = Meter::new(
        Arc::new(Registry::new()),
        "service",
        HistogramConfig::default(),
    );
    let counter = meter
        .counter("calls", Unit::Count, "Calls")
        .expect("the counter");
    for label in [
        "pod",
        "namespace",
        "service",
        "instance",
        "job",
        "Method",
        "me-thod",
        "",
    ] {
        assert!(
            counter.with(Labels::new().with(label, "x")).is_err(),
            "the label name '{label}' is rejected"
        );
    }
    assert!(counter.with(Labels::new().with("method", "put")).is_ok());
}
