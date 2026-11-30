//! Кадры спиннера для отображения активности.

/// Кадры юникодного спиннера.
const UNICODE_FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
/// Кадры ASCII-спиннера.
const ASCII_FRAMES: [char; 4] = ['|', '/', '-', '\\'];

/// Кадр спиннера по номеру тика; отрицательные номера допустимы.
pub fn frame(tick: i64, ascii: bool) -> char {
    let frames: &[char] = if ascii {
        &ASCII_FRAMES
    } else {
        &UNICODE_FRAMES
    };
    let len = frames.len() as i64;
    frames[(tick.rem_euclid(len)) as usize]
}

#[cfg(test)]
mod tests {
    use super::frame;

    #[test]
    fn frames_cycle_in_both_directions() {
        assert_eq!(frame(0, false), '⠋');
        assert_eq!(frame(10, false), '⠋');
        assert_eq!(frame(-1, false), '⠏');
        assert_eq!(frame(1, true), '/');
    }
}
