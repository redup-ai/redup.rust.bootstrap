//! Мантисса для записи чисел «для человека».

/// Записывает число с ровно `decimals` знаками после точки.
///
/// Округление идёт по кратчайшей десятичной записи числа, половина округляется вверх: `1.125`
/// даёт `1.13`, `1.005` — `1.01`. Число должно быть неотрицательным и конечным.
pub(crate) fn fixed(value: f64, decimals: usize) -> String {
    // Экспоненциальная запись даёт цифры кратчайшей десятичной записи и её порядок.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or(("", "0"));
    let digits: Vec<u8> = mantissa.bytes().filter(|byte| *byte != b'.').collect();
    // Сколько цифр стоит до точки; отрицательное число — нули перед первой значащей цифрой.
    let mut point: i64 = exponent.parse().unwrap_or(0) + 1;
    // Число сохраняемых цифр: все до точки и `decimals` после неё.
    let cut = point + i64::try_from(decimals).unwrap_or(i64::MAX);

    // Сохраняются цифры до позиции округления; первая отброшенная цифра решает перенос.
    let count = usize::try_from(cut.max(0))
        .unwrap_or_default()
        .min(digits.len());
    let mut kept = digits[..count].to_vec();
    let dropped = usize::try_from(cut)
        .ok()
        .and_then(|cut| digits.get(cut))
        .copied()
        .unwrap_or(b'0');
    if dropped >= b'5' {
        let mut carry = true;
        for digit in kept.iter_mut().rev() {
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
                break;
            }
        }
        if carry {
            kept.insert(0, b'1');
            point += 1;
        }
    }

    let leading = usize::try_from(point.max(0)).unwrap_or_default();
    let mut text = String::new();
    text.extend(kept.iter().copied().take(leading).map(char::from));
    text.extend(std::iter::repeat_n('0', leading.saturating_sub(kept.len())));
    if text.is_empty() {
        text.push('0');
    }

    if decimals > 0 {
        let zeros = usize::try_from((-point).max(0))
            .unwrap_or_default()
            .min(decimals);
        text.push('.');
        text.extend(std::iter::repeat_n('0', zeros));
        text.extend(kept.iter().copied().skip(leading).map(char::from));
        let fraction = zeros + kept.len().saturating_sub(leading);
        text.extend(std::iter::repeat_n('0', decimals.saturating_sub(fraction)));
    }
    text
}

/// Записывает мантиссу четырьмя значащими символами: `0.12`, `1.23`, `12.3`, `1234`.
pub(crate) fn magnitude(value: f64) -> String {
    if value < 10.0 {
        fixed(value, 2)
    } else if value < 100.0 {
        fixed(value, 1)
    } else {
        fixed(value, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{fixed, magnitude};

    #[test]
    fn writes_given_number_of_decimals() {
        let cases = [
            (0.0, 2, "0.00"),
            (1.0, 2, "1.00"),
            (1000.0, 2, "1000.00"),
            (0.05, 2, "0.05"),
            (0.999, 2, "1.00"),
            (999.99, 2, "999.99"),
            (123.456, 2, "123.46"),
            (1e18, 2, "1000000000000000000.00"),
            (0.05, 1, "0.1"),
            (1.5, 1, "1.5"),
            (0.5, 0, "1"),
            (1.5, 0, "2"),
            (1234.5, 0, "1235"),
            (99.95, 0, "100"),
        ];
        for (value, decimals, expected) in cases {
            assert_eq!(
                fixed(value, decimals),
                expected,
                "write {value} with {decimals} decimals"
            );
        }
    }

    #[test]
    fn rounds_half_up_over_shortest_decimal_notation() {
        let cases = [
            (1.125, 2, "1.13"),
            (1.375, 2, "1.38"),
            (1.625, 2, "1.63"),
            (0.125, 2, "0.13"),
            (1.005, 2, "1.01"),
            (0.045, 2, "0.05"),
            (0.005, 2, "0.01"),
            (0.0005, 2, "0.00"),
            (0.0015, 2, "0.00"),
            (9.995, 2, "10.00"),
            (999.995, 2, "1000.00"),
            (1.0049999, 2, "1.00"),
            (1.0050001, 2, "1.01"),
            (2.5, 0, "3"),
            (4.5, 0, "5"),
            (0.5, 0, "1"),
            (2.5, 1, "2.5"),
            (1.25, 1, "1.3"),
            (0.25, 1, "0.3"),
            (1.125, 1, "1.1"),
            (1.375, 1, "1.4"),
        ];
        for (value, decimals, expected) in cases {
            assert_eq!(
                fixed(value, decimals),
                expected,
                "write {value} with {decimals} decimals"
            );
        }
    }

    #[test]
    fn writes_magnitude_with_four_significant_characters() {
        let cases = [
            (0.0, "0.00"),
            (0.12, "0.12"),
            (9.99, "9.99"),
            (9.995, "10.00"),
            (10.0, "10.0"),
            (99.9, "99.9"),
            (99.95, "100.0"),
            (123.0, "123"),
            (999.5, "1000"),
        ];
        for (value, expected) in cases {
            assert_eq!(magnitude(value), expected, "magnitude of {value}");
        }
    }
}
