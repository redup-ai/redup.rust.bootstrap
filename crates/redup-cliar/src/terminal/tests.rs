//! Проверки статус-футера на буферном терминале.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::Terminal;
use super::testing::BufferTerminal;

const SLOW: Duration = Duration::from_secs(3600);

fn host(width: u16, height: u16, enabled: bool) -> (Terminal, BufferTerminal) {
    Terminal::buffer(width, height, enabled)
}

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn first_frame_sets_region_and_draws_rows() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    let output = buffer.drain();
    assert!(footer.is_enabled());
    assert!(output.contains("\n\n\n"));
    assert!(output.contains("\u{1b}[?25l"));
    assert!(output.contains("\u{1b}[1;21r"));
    assert!(output.contains("\u{1b}[21;1H"));
    assert!(output.contains("\u{1b}[22;1HAAA"));
    assert!(output.contains("\u{1b}[23;1HBBB"));
    assert!(output.contains("\u{1b}[24;1HCCC"));
}

#[test]
fn unchanged_frame_is_not_redrawn() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    footer.redraw();
    footer.redraw();
    assert!(buffer.drain().is_empty());
}

#[test]
fn changed_frame_is_redrawn_with_saved_cursor() {
    let content = Arc::new(Mutex::new("one".to_owned()));
    let provider = Arc::clone(&content);
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(1, move || vec![provider.lock().unwrap().clone()], SLOW)
        .expect("footer is acquired");
    buffer.drain();
    *content.lock().unwrap() = "two".to_owned();
    footer.redraw();
    let output = buffer.drain();
    assert!(output.contains("\u{1b}7"));
    assert!(output.contains("\u{1b}[24;1Htwo"));
    assert!(output.contains("\u{1b}8"));
}

#[test]
fn invalidate_forces_redraw_of_same_content() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(1, || lines(&["same"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    footer.invalidate();
    footer.redraw();
    assert!(buffer.drain().contains("same"));
}

#[test]
fn long_lines_are_truncated_to_width() {
    let (terminal, buffer) = host(10, 24, true);
    let _footer = terminal
        .acquire_footer_with_period(1, || lines(&["0123456789ABC"]), SLOW)
        .expect("footer is acquired");
    let output = buffer.drain();
    assert!(output.contains("0123456789"));
    assert!(!output.contains("ABC"));
}

#[test]
fn monochrome_strips_ansi_from_content() {
    let (terminal, buffer) = host(80, 24, true);
    terminal.set_monochrome(true);
    let _footer = terminal
        .acquire_footer_with_period(1, || lines(&["\u{1b}[31mred\u{1b}[39m"]), SLOW)
        .expect("footer is acquired");
    let output = buffer.drain();
    assert!(output.contains("red"));
    assert!(!output.contains("[31m"));
}

#[test]
fn suspend_and_resume_restore_region() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    footer.suspend();
    let output = buffer.drain();
    assert!(output.contains("\u{1b}[r"));
    assert!(output.contains("\u{1b}[?25h"));
    assert!(output.contains("\u{1b}[22;1H\u{1b}[K"));
    footer.redraw();
    assert!(buffer.drain().is_empty(), "suspended footer must not draw");
    footer.resume();
    assert!(buffer.drain().contains("\u{1b}[1;21r"));
}

#[test]
fn drop_restores_terminal_and_allows_reacquire() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    drop(footer);
    let output = buffer.drain();
    assert!(output.contains("\u{1b}[r"));
    assert!(output.contains("\u{1b}[?25h"));
    let _footer = terminal
        .acquire_footer_with_period(1, || lines(&["next"]), SLOW)
        .expect("footer is acquired again");
    assert!(buffer.drain().contains("next"));
}

#[test]
fn double_acquire_is_an_error() {
    let (terminal, _buffer) = host(80, 24, true);
    let _footer = terminal
        .acquire_footer_with_period(1, || lines(&["x"]), SLOW)
        .expect("footer is acquired");
    assert!(
        terminal
            .acquire_footer_with_period(1, || lines(&["y"]), SLOW)
            .is_err()
    );
}

#[test]
fn disabled_host_is_noop() {
    let (terminal, buffer) = host(80, 24, false);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA"]), SLOW)
        .expect("footer is acquired");
    assert!(!footer.is_enabled());
    footer.invalidate();
    footer.suspend();
    footer.resume();
    footer.set_line_count(5).expect("line count is valid");
    assert!(buffer.drain().is_empty());
}

#[test]
fn resize_reestablishes_region() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    buffer.set_size(80, 30);
    footer.redraw();
    let output = buffer.drain();
    assert!(output.contains("\u{1b}[r"));
    assert!(output.contains("\u{1b}[1;27r"));
    assert!(output.contains("\u{1b}[28;1HAAA"));
}

#[test]
fn tiny_terminal_shrinks_then_returns() {
    let (terminal, buffer) = host(80, 4, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA", "BBB", "CCC"]), SLOW)
        .expect("footer is acquired");
    assert!(buffer.drain().contains("\u{1b}[1;3r"));

    buffer.set_size(80, 3);
    footer.redraw();
    buffer.drain();
    footer.redraw();
    assert!(buffer.drain().is_empty());

    buffer.set_size(80, 24);
    footer.redraw();
    assert!(buffer.drain().contains("\u{1b}[1;21r"));
}

#[test]
fn line_count_change_reestablishes_region() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(3, || lines(&["AAA"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    footer.set_line_count(1).expect("line count is valid");
    assert!(buffer.drain().contains("\u{1b}[1;23r"));
}

#[test]
#[allow(clippy::panic)]
fn provider_failure_is_caught_and_recovered() {
    let fail = Arc::new(AtomicBool::new(true));
    let provider_flag = Arc::clone(&fail);
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(
            1,
            move || {
                if provider_flag.load(Ordering::Relaxed) {
                    panic!("boom");
                }
                lines(&["ok"])
            },
            SLOW,
        )
        .expect("footer is acquired");
    buffer.drain();
    footer.redraw();
    fail.store(false, Ordering::Relaxed);
    footer.redraw();
    assert!(buffer.drain().contains("ok"));
}

#[test]
fn restore_disposes_active_footer() {
    let (terminal, buffer) = host(80, 24, true);
    let footer = terminal
        .acquire_footer_with_period(1, || lines(&["x"]), SLOW)
        .expect("footer is acquired");
    buffer.drain();
    terminal.restore();
    assert!(buffer.drain().contains("\u{1b}[r"));
    terminal.restore();
    assert!(buffer.drain().is_empty());
    drop(footer);
}
