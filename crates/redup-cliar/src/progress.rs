//! Строка прогресс-бара вида `[██████░░░░] 6/11`.
//!
//! Дробный режим заполняет краевую клетку восьмушками: разрешение растёт в восемь раз.
//! ASCII-режим заменяет блоки на `#` и `-`.

/// Частичные заполнения краевой клетки: 1/8 … 7/8.
const PARTIAL_BLOCKS: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];

/// Прогресс-бар по доле `[0..1]`.
///
/// Значения вне диапазона обрезаются, ширина меньше единицы поднимается до единицы.
/// `fractional` включает восьмушки; в ASCII-режиме они не применяются.
pub fn bar_by_fraction(fraction: f64, width: usize, ascii: bool, fractional: bool) -> String {
    let width = width.max(1);
    let fraction = fraction.clamp(0.0, 1.0);
    if ascii || !fractional {
        let filled = (fraction * width as f64).round_ties_even() as usize;
        let (fill, empty) = if ascii { ('#', '-') } else { ('█', '░') };
        let mut bar = String::with_capacity(width + 2);
        bar.push('[');
        bar.extend(std::iter::repeat_n(fill, filled.min(width)));
        bar.extend(std::iter::repeat_n(empty, width.saturating_sub(filled)));
        bar.push(']');
        return bar;
    }

    // Дробный режим: целые клетки — █, краевая — восьмушка, остаток — ░.
    let cells = fraction * width as f64;
    let mut full = cells as usize;
    let mut eighths = ((cells - full as f64) * 8.0).round_ties_even() as usize;
    if eighths == 8 {
        full += 1;
        eighths = 0;
    }
    let mut bar = String::with_capacity(width + 2);
    bar.push('[');
    bar.extend(std::iter::repeat_n('█', full.min(width)));
    let mut visible = 1 + full.min(width);
    if eighths > 0 && full < width {
        bar.push(PARTIAL_BLOCKS[eighths - 1]);
        visible += 1;
    }
    let empty = (width + 1).saturating_sub(visible);
    bar.extend(std::iter::repeat_n('░', empty));
    bar.push(']');
    bar
}

/// Прогресс-бар по счётчику: `[██████░░░░] 6/11`.
///
/// При `total <= 0` бар считается заполненным. `add_counts` добавляет счётчик после бара.
pub fn bar(
    done: u64,
    total: u64,
    width: usize,
    ascii: bool,
    add_counts: bool,
    fractional: bool,
) -> String {
    let fraction = if total == 0 {
        1.0
    } else {
        done as f64 / total as f64
    };
    let bar = bar_by_fraction(fraction, width, ascii, fractional);
    if add_counts {
        format!("{bar} {done}/{total}")
    } else {
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::{bar, bar_by_fraction};

    #[test]
    fn whole_cells_are_filled_with_rounding_to_even() {
        assert_eq!(bar(6, 11, 10, false, true, false), "[█████░░░░░] 6/11");
        assert_eq!(bar(0, 0, 10, false, false, false), "[██████████]");
        assert_eq!(bar_by_fraction(0.5, 4, false, false), "[██░░]");
    }

    #[test]
    fn ascii_mode_uses_plain_characters() {
        assert_eq!(bar_by_fraction(0.5, 10, true, true), "[#####-----]");
    }

    #[test]
    fn fractional_mode_has_eighth_resolution() {
        assert_eq!(bar_by_fraction(0.0625, 8, false, true), "[▌░░░░░░░]");
        assert_eq!(bar_by_fraction(0.015625, 8, false, true), "[▏░░░░░░░]");
        assert_eq!(bar_by_fraction(1.0, 3, false, true), "[███]");
    }
}
