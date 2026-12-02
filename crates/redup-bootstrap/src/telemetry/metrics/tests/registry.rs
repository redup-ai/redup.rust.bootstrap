//! Тесты реестра метрик и его инструментов.

use std::sync::{Arc, Mutex};

use super::common::{histogram_buckets, histogram_config, samples, scalar, scrape, value};
use crate::telemetry::HistogramConfig;
use crate::telemetry::metrics::unit::Unit;
use crate::telemetry::metrics::{Labels, Meter, Registry};

#[test]
fn counter_without_and_with_labels() {
    let registry = Registry::new();
    let counter = registry
        .counter("events", "Number of events")
        .expect("the counter");
    counter.increment(3);
    counter
        .with(Labels::new().with("kind", "put"))
        .expect("the binding")
        .increment(4);
    counter
        .with(Labels::new().with("kind", "get"))
        .expect("the binding")
        .increment(1);

    let text = registry.render();
    assert!(text.contains("# TYPE events_total counter"), "{text}");
    let exposition = scrape(&text);
    let rows = samples(&exposition, "events_total");
    assert_eq!(rows.len(), 3);
    let unlabeled = rows
        .iter()
        .find(|row| row.labels.get("kind").is_none())
        .expect("the unlabeled row");
    assert_eq!(value(unlabeled), Some(3.0));
    let put = rows
        .iter()
        .find(|row| row.labels.get("kind") == Some("put"))
        .expect("the put row");
    assert_eq!(value(put), Some(4.0));
    let get = rows
        .iter()
        .find(|row| row.labels.get("kind") == Some("get"))
        .expect("the get row");
    assert_eq!(value(get), Some(1.0));
}

#[test]
fn fractional_counter_keeps_subsecond_increments() {
    let registry = Registry::new();
    let counter = registry
        .counter_f64("cpu_seconds", "CPU time")
        .expect("the counter");
    counter.increment(0.25);
    counter.increment(0.5);

    let text = registry.render();
    assert!(text.contains("# TYPE cpu_seconds_total counter"), "{text}");
    assert_eq!(scalar(&scrape(&text), "cpu_seconds_total"), Some(0.75));
}

#[test]
fn gauge_value_is_exposed_with_and_without_labels() {
    let registry = Registry::new();
    let gauge = registry
        .gauge("queue_length", "Current queue length")
        .expect("the gauge");
    gauge.set(7.5);
    gauge
        .with(Labels::new().with("queue", "alpha"))
        .expect("the binding")
        .set(-2.0);

    let text = registry.render();
    let exposition = scrape(&text);
    let rows = samples(&exposition, "queue_length");
    assert_eq!(rows.len(), 2);
    let unlabeled = rows
        .iter()
        .find(|row| row.labels.get("queue").is_none())
        .expect("the unlabeled row");
    assert_eq!(value(unlabeled), Some(7.5));
    let row = rows
        .iter()
        .find(|row| row.labels.get("queue") == Some("alpha"))
        .expect("the labeled row");
    assert_eq!(value(row), Some(-2.0));
}

#[test]
fn histogram_buckets_come_from_the_seconds_grid() {
    let registry = Arc::new(Registry::new());
    let meter = Meter::new(registry.clone(), "bench", HistogramConfig::default());
    let histogram = meter
        .histogram("stage_duration", Unit::Seconds, "Stage duration")
        .expect("the histogram");
    histogram.observe(0.5);
    histogram.observe(20.0);

    let exposition = scrape(&registry.render());
    let mut expected: Vec<f64> = HistogramConfig::default().seconds().to_vec();
    expected.push(f64::INFINITY);
    let buckets = histogram_buckets(&exposition, "bench_stage_duration_seconds");
    let bounds: Vec<f64> = buckets.iter().map(|(bound, _)| *bound).collect();
    assert_eq!(bounds, expected);
    assert_eq!(buckets.last().copied(), Some((f64::INFINITY, 2.0)));
    assert_eq!(
        scalar(&exposition, "bench_stage_duration_seconds_sum"),
        Some(20.5)
    );
    assert_eq!(
        scalar(&exposition, "bench_stage_duration_seconds_count"),
        Some(2.0)
    );
}

#[test]
fn histogram_without_unit_grid_takes_the_default_grid() {
    let registry = Arc::new(Registry::new());
    let meter = Meter::new(registry.clone(), "bench", HistogramConfig::default());
    meter
        .histogram("batch_items", Unit::Count, "Items in a batch")
        .expect("the histogram")
        .observe(7.0);

    let buckets = histogram_buckets(&scrape(&registry.render()), "bench_batch_items");
    let boundaries: Vec<f64> = buckets
        .iter()
        .map(|(boundary, _)| *boundary)
        .filter(|boundary| boundary.is_finite())
        .collect();
    assert_eq!(boundaries, HistogramConfig::DEFAULT.to_vec());
    assert_eq!(buckets[1].1, 0.0, "7 does not fit into `le=5`");
    assert_eq!(buckets[2].1, 1.0, "7 fits into `le=10`");
}

#[test]
fn histogram_grid_takes_the_longest_substring() {
    let config = histogram_config(
        "longest",
        "histogram:\n\
         \x20 bucketsBySubstring:\n\
         \x20   duration: [0.5, 1]\n\
         \x20   stage_duration: [2, 4]\n\
         \x20   call: [10]\n",
    );
    let registry = Arc::new(Registry::new());
    let meter = Meter::new(registry.clone(), "bench", config);
    meter
        .histogram("stage_duration", Unit::Seconds, "")
        .expect("the histogram")
        .observe(3.0);
    meter
        .histogram("call_duration", Unit::Seconds, "")
        .expect("the histogram")
        .observe(0.7);
    meter
        .histogram("rpc_call", Unit::Seconds, "")
        .expect("the histogram")
        .observe(12.0);

    let exposition = scrape(&registry.render());
    let bounds = |metric: &str| -> Vec<f64> {
        histogram_buckets(&exposition, metric)
            .iter()
            .map(|(bound, _)| *bound)
            .collect()
    };
    assert_eq!(
        bounds("bench_stage_duration_seconds"),
        vec![2.0, 4.0, f64::INFINITY]
    );
    assert_eq!(
        bounds("bench_call_duration_seconds"),
        vec![0.5, 1.0, f64::INFINITY]
    );
    assert_eq!(bounds("bench_rpc_call_seconds"), vec![10.0, f64::INFINITY]);
}

#[test]
fn observable_reads_values_on_every_render() {
    let registry = Registry::new();
    let state = Arc::new(Mutex::new(vec![
        (1.0, Labels::new().with("endpoint", "/alpha")),
        (2.0, Labels::new()),
    ]));
    let snapshot = state.clone();
    registry
        .observable(
            "queue_depth",
            "Queue depth",
            Arc::new(move || snapshot.lock().expect("the state").clone()),
        )
        .expect("the observable");

    let exposition = scrape(&registry.render());
    let rows = samples(&exposition, "queue_depth");
    assert_eq!(rows.len(), 2);
    let labeled = rows
        .iter()
        .find(|row| row.labels.get("endpoint").is_some())
        .expect("the labeled row");
    assert_eq!(labeled.labels.get("endpoint"), Some("/alpha"));
    assert_eq!(value(labeled), Some(1.0));
    let unlabeled = rows
        .iter()
        .find(|row| row.labels.get("endpoint").is_none())
        .expect("the unlabeled row");
    assert_eq!(value(unlabeled), Some(2.0));

    // Состав меток изменился: устаревшего ряда в тексте не осталось.
    *state.lock().expect("the state") = vec![(3.0, Labels::new().with("endpoint", "/alpha"))];
    let exposition = scrape(&registry.render());
    let rows = samples(&exposition, "queue_depth");
    assert_eq!(rows.len(), 1);
    assert_eq!(value(rows[0]), Some(3.0));
    assert_eq!(rows[0].labels.get("endpoint"), Some("/alpha"));
}

#[test]
fn observable_skips_values_with_invalid_label_names() {
    let registry = Registry::new();
    let state = Arc::new(Mutex::new(vec![
        (4.0, Labels::new().with("endpoint", "/beta")),
        (
            5.0,
            Labels::new()
                .with("endpoint", "/gamma")
                .with("Uppercase", "x"),
        ),
        (6.0, Labels::new().with("pod", "one")),
    ]));
    let snapshot = state.clone();
    registry
        .observable(
            "in_flight",
            "In flight",
            Arc::new(move || snapshot.lock().expect("the state").clone()),
        )
        .expect("the observable");

    let exposition = scrape(&registry.render());
    let rows = samples(&exposition, "in_flight");
    assert_eq!(rows.len(), 1);
    assert_eq!(value(rows[0]), Some(4.0));
    assert_eq!(rows[0].labels.get("endpoint"), Some("/beta"));
}

#[test]
fn label_order_is_canonical() {
    let registry = Registry::new();
    let counter = registry
        .counter("canonical", "Canonical counter")
        .expect("the counter");
    counter
        .with(Labels::new().with("b", "2").with("a", "1"))
        .expect("the binding")
        .increment(1);
    counter
        .with(Labels::new().with("a", "1").with("b", "2"))
        .expect("the binding")
        .increment(1);

    let exposition = scrape(&registry.render());
    let rows = samples(&exposition, "canonical_total");
    assert_eq!(rows.len(), 1);
    let row = rows[0];
    assert_eq!(row.labels.get("a"), Some("1"));
    assert_eq!(row.labels.get("b"), Some("2"));
    assert_eq!(value(row), Some(2.0));
}

#[test]
fn families_follow_registration_order() {
    let registry = Registry::new();
    registry.gauge("first", "First").expect("the gauge");
    registry.counter("second", "Second").expect("the counter");
    registry
        .histogram("third", "Third", Some(vec![1.0]))
        .expect("the histogram");

    let text = registry.render();
    let gauge_line = text.find("# TYPE first gauge").expect("the gauge family");
    let counter_line = text
        .find("# TYPE second_total counter")
        .expect("the counter family");
    let histogram_line = text
        .find("# TYPE third histogram")
        .expect("the histogram family");
    assert!(gauge_line < counter_line);
    assert!(counter_line < histogram_line);
}

#[test]
fn empty_help_is_omitted_and_newline_is_escaped() {
    let registry = Registry::new();
    registry.gauge("quiet", "").expect("the gauge");
    registry
        .counter("multiline", "line one\nline two")
        .expect("the counter");

    let text = registry.render();
    assert!(!text.contains("# HELP quiet"), "{text}");
    assert!(text.contains("# TYPE quiet gauge"), "{text}");
    assert!(
        text.contains("# HELP multiline_total line one\\nline two"),
        "{text}"
    );
    scrape(&text);
}

#[test]
fn concurrent_writes_and_renders_keep_the_sum() {
    let registry = Arc::new(Registry::new());
    let counter = registry
        .counter("parallel", "Parallel counter")
        .expect("the counter");
    let labeled = counter
        .with(Labels::new().with("worker", "a"))
        .expect("the binding");
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..500 {
                    counter.increment(1);
                    labeled.increment(1);
                    registry.render();
                }
            });
        }
    });

    let exposition = scrape(&registry.render());
    // Восемь потоков по 500 записей в каждый из двух рядов одного семейства.
    let rows = samples(&exposition, "parallel_total");
    assert_eq!(rows.len(), 2);
    let total: f64 = rows.iter().filter_map(|row| value(row)).sum();
    assert_eq!(total, 8000.0);
    assert_eq!(scalar(&exposition, "parallel_total"), Some(4000.0));
    let row = rows
        .iter()
        .find(|row| row.labels.get("worker") == Some("a"))
        .expect("the labeled row");
    assert_eq!(value(row), Some(4000.0));
}

#[test]
fn duplicate_name_is_rejected_by_the_registry() {
    let registry = Registry::new();
    registry.counter("dupe", "First").expect("the counter");
    let error = registry
        .counter("dupe", "Second")
        .expect_err("the duplicate counter is rejected");
    assert!(error.to_string().contains("already registered"), "{error}");
    assert!(registry.gauge("dupe", "Gauge").is_err());
    assert!(registry.histogram("dupe", "Histogram", None).is_err());
    assert!(
        registry
            .observable("dupe", "Observable", Arc::new(Vec::<(f64, Labels)>::new))
            .is_err()
    );
}

#[test]
fn label_names_are_checked_on_binding() {
    let registry = Registry::new();
    let counter = registry.counter("labeled", "Labeled").expect("the counter");
    let reserved = counter
        .with(Labels::new().with("pod", "one"))
        .expect_err("the reserved label name is rejected");
    assert!(reserved.to_string().contains("reserved"), "{reserved}");
    let invalid = counter
        .with(Labels::new().with("Uppercase", "x"))
        .expect_err("the invalid label name is rejected");
    assert!(
        invalid
            .to_string()
            .contains("must start with a lowercase latin letter"),
        "{invalid}"
    );
}

#[test]
fn binding_label_set_must_stay_the_same() {
    let registry = Registry::new();
    let counter = registry.counter("shaped", "Shaped").expect("the counter");
    counter
        .with(Labels::new().with("a", "1"))
        .expect("the binding");
    let error = counter
        .with(Labels::new().with("b", "2"))
        .expect_err("the other label set is rejected");
    assert!(error.to_string().contains("do not match"), "{error}");
    // Пустой набор допустим всегда.
    counter
        .with(Labels::new())
        .expect("the empty binding")
        .increment(1);
}

#[test]
fn full_exposition_is_parsed() {
    let registry = Registry::new();
    registry
        .counter("requests", "Requests")
        .expect("the counter")
        .increment(1);
    registry
        .gauge("temperature", "Temperature")
        .expect("the gauge")
        .set(36.6);
    registry.gauge("quiet", "").expect("the gauge");
    registry
        .histogram("latency", "Latency", Some(vec![0.1, 1.0]))
        .expect("the histogram")
        .observe(0.2);
    registry
        .observable(
            "live",
            "Live",
            Arc::new(|| Vec::from([(1.0, Labels::new().with("side", "up"))])),
        )
        .expect("the observable");

    let exposition = scrape(&registry.render());
    assert!(!exposition.samples.is_empty());
}
