//! Целое число с суффиксом кратности: `13Mi`, `5k`, `2G`, `0xFF`.

use crate::size_error::SizeError;

/// Десятичные ступени: обозначение и множитель, от отсутствия суффикса до `E`.
const DECIMAL: [(&str, u64); 7] = [
    ("", 1),
    ("k", 1_000),
    ("M", 1_000_000),
    ("G", 1_000_000_000),
    ("T", 1_000_000_000_000),
    ("P", 1_000_000_000_000_000),
    ("E", 1_000_000_000_000_000_000),
];

/// Двоичные ступени: обозначение и множитель, от отсутствия суффикса до `Ei`.
const BINARY: [(&str, u64); 7] = [
    ("", 1),
    ("ki", 1_024),
    ("Mi", 1_048_576),
    ("Gi", 1_073_741_824),
    ("Ti", 1_099_511_627_776),
    ("Pi", 1_125_899_906_842_624),
    ("Ei", 1_152_921_504_606_846_976),
];

/// Разбирает целое число с суффиксом кратности в тип `T`.
///
/// Грамматика одна для всех целых типов; помещается ли значение в целевой тип, проверяется при
/// чтении. Суффикс не зависит от регистра: `k`, `M`, `G`, `T`, `P`, `E` умножают число на степень
/// 1000, а с `i` на конце — на степень 1024. Число без суффикса читается как есть. Читается и
/// шестнадцатеричная запись с префиксом `0x`, без суффикса.
///
/// ```
/// # use redup_primitives::parse_size;
/// let size: u32 = parse_size("128Mi")?;
/// assert_eq!(size, 128 * 1024 * 1024);
/// assert_eq!(parse_size::<u16>("1k")?, 1000);
/// assert_eq!(parse_size::<i64>("-1E")?, -1_000_000_000_000_000_000);
/// assert_eq!(parse_size::<u8>("0xFF")?, 255);
/// assert!(parse_size::<u16>("128Mi").is_err()); // не помещается в u16
/// # Ok::<(), redup_primitives::SizeError>(())
/// ```
///
/// # Ошибки
///
/// Возвращает [`SizeError::Empty`] для пустой строки, [`SizeError::Invalid`] или
/// [`SizeError::UnknownSuffix`] для испорченной записи, [`SizeError::TooLarge`], если число не
/// помещается в 128 бит, и [`SizeError::OutOfRange`], если оно не помещается в `T`.
pub fn parse_size<T>(text: &str) -> Result<T, SizeError>
where
    T: TryFrom<i128>,
{
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if body.is_empty() {
        return Err(if negative {
            SizeError::Invalid
        } else {
            SizeError::Empty
        });
    }

    let magnitude = if let Some(digits) = body.strip_prefix("0x") {
        parse_radix(digits, 16)?
    } else {
        let digit_count = body.bytes().take_while(u8::is_ascii_digit).count();
        let (number, suffix) = body.split_at(digit_count);
        let multiplier = multiplier(suffix)?;
        parse_radix(number, 10)?
            .checked_mul(u128::from(multiplier))
            .ok_or(SizeError::TooLarge)?
    };

    let value = to_signed(magnitude, negative)?;
    T::try_from(value).map_err(|_| SizeError::OutOfRange(value))
}

/// Записывает целое число с суффиксом кратности.
///
/// Пишется десятичная запись. Суффикс берётся с наибольшим множителем из тех, на которые значение делится нацело на каждой
/// ступени. При равных множителях выигрывает десятичный: `1024` записывается `1ki`, `1000` — `1k`,
/// `64000` — `64k`. Значения меньше тысячи записываются без суффикса.
///
/// ```
/// # use redup_primitives::format_size;
/// assert_eq!(format_size(128 * 1024 * 1024_u32), "128Mi");
/// assert_eq!(format_size(64_000_u32), "64k");
/// assert_eq!(format_size(-2_000_i32), "-2k");
/// ```
pub fn format_size<T>(value: T) -> String
where
    T: Into<i128>,
{
    let value: i128 = value.into();
    let magnitude = value.unsigned_abs();
    let decimal = highest_step(magnitude, 1_000, &DECIMAL);
    let binary = highest_step(magnitude, 1_024, &BINARY);
    let (suffix, multiplier) = if binary.1 > decimal.1 {
        binary
    } else {
        decimal
    };
    let sign = if value < 0 { "-" } else { "" };
    format!("{sign}{}{suffix}", magnitude / u128::from(multiplier))
}

/// Переводит модуль числа в знаковое значение.
fn to_signed(magnitude: u128, negative: bool) -> Result<i128, SizeError> {
    if !negative {
        return i128::try_from(magnitude).map_err(|_| SizeError::TooLarge);
    }
    if magnitude == 1_u128 << 127 {
        return Ok(i128::MIN);
    }
    let magnitude = i128::try_from(magnitude).map_err(|_| SizeError::TooLarge)?;
    Ok(-magnitude)
}

/// Читает цифры в заданной системе счисления.
fn parse_radix(digits: &str, radix: u32) -> Result<u128, SizeError> {
    if digits.is_empty() {
        return Err(SizeError::Invalid);
    }
    let mut value: u128 = 0;
    for digit in digits.chars() {
        let digit = digit.to_digit(radix).ok_or(SizeError::Invalid)?;
        value = value
            .checked_mul(u128::from(radix))
            .ok_or(SizeError::TooLarge)?;
        value = value
            .checked_add(u128::from(digit))
            .ok_or(SizeError::TooLarge)?;
    }
    Ok(value)
}

/// Находит множитель суффикса; пустой суффикс даёт единицу.
fn multiplier(suffix: &str) -> Result<u64, SizeError> {
    if suffix.is_empty() {
        return Ok(1);
    }
    let (letter, steps) = match suffix.strip_suffix(['i', 'I']) {
        Some(rest) => (rest, &BINARY[1..]),
        None => (suffix, &DECIMAL[1..]),
    };
    for ((known, _), (_, multiplier)) in DECIMAL[1..].iter().zip(steps) {
        if letter.eq_ignore_ascii_case(known) {
            return Ok(*multiplier);
        }
    }
    if suffix.bytes().all(|b| b.is_ascii_alphabetic()) {
        Err(SizeError::UnknownSuffix(suffix.to_owned()))
    } else {
        Err(SizeError::Invalid)
    }
}

/// Наибольшая ступень таблицы, на которой значение ещё делится на шаг нацело на всех
/// предыдущих ступенях. Если значение не делится на первом шаге, суффикса нет.
fn highest_step(value: u128, step: u128, steps: &[(&'static str, u64)]) -> (&'static str, u64) {
    let mut rest = value;
    steps
        .iter()
        .skip(1)
        .take_while(|_| {
            let divisible = rest >= step && rest.is_multiple_of(step);
            if divisible {
                rest /= step;
            }
            divisible
        })
        .last()
        .or_else(|| steps.first())
        .map_or(("", 1), |(suffix, multiplier)| (*suffix, *multiplier))
}

#[cfg(test)]
mod tests {
    use super::{SizeError, format_size, parse_size};

    /// Проверяет таблицу «запись → значение» для одного типа.
    fn reads<T>(cases: &[(&str, T)])
    where
        T: TryFrom<i128> + Copy + std::fmt::Debug + PartialEq,
    {
        for (text, expected) in cases {
            assert_eq!(parse_size::<T>(text), Ok(*expected), "read {text:?}");
        }
    }

    /// Проверяет таблицу «значение → запись» для одного типа.
    fn writes<T>(cases: &[(T, &str)])
    where
        T: Into<i128> + Copy + std::fmt::Debug,
    {
        for (value, expected) in cases {
            let numeric: i128 = (*value).into();
            assert_eq!(format_size(*value), *expected, "write {numeric}");
        }
    }

    #[test]
    fn reads_signed_eight_bit_values() {
        reads::<i8>(&[
            ("0", 0),
            ("-0", 0),
            ("007", 7),
            ("42", 42),
            ("-42", -42),
            ("127", 127),
            ("-128", -128),
        ]);
    }

    #[test]
    fn reads_signed_sixteen_bit_values() {
        reads::<i16>(&[
            ("0", 0),
            ("1000", 1000),
            ("-1000", -1000),
            ("32767", 32_767),
            ("-32768", -32_768),
            ("1k", 1000),
            ("-2k", -2000),
            ("1ki", 1024),
        ]);
    }

    #[test]
    fn reads_signed_thirty_two_bit_values() {
        reads::<i32>(&[
            ("0", 0),
            ("42", 42),
            ("-42", -42),
            ("2147483647", 2_147_483_647),
            ("1k", 1_000),
            ("-1k", -1_000),
            ("-3k", -3_000),
            ("1M", 1_000_000),
            ("2G", 2_000_000_000),
            ("1ki", 1_024),
            ("1Mi", 1_048_576),
            ("1Gi", 1_073_741_824),
        ]);
    }

    #[test]
    fn reads_signed_sixty_four_bit_values() {
        reads::<i64>(&[
            ("0", 0),
            ("-1", -1),
            ("1k", 1_000),
            ("-1k", -1_000),
            ("1M", 1_000_000),
            ("1G", 1_000_000_000),
            ("1T", 1_000_000_000_000),
            ("1P", 1_000_000_000_000_000),
            ("1E", 1_000_000_000_000_000_000),
            ("-1E", -1_000_000_000_000_000_000),
            ("12G", 12_000_000_000),
            ("12T", 12_000_000_000_000),
            ("1ki", 1_024),
            ("1Mi", 1_048_576),
            ("1Gi", 1_073_741_824),
            ("1Ti", 1_099_511_627_776),
            ("9223372036854775807", 9_223_372_036_854_775_807),
            ("-9223372036854775808", -9_223_372_036_854_775_808),
        ]);
    }

    #[test]
    fn reads_unsigned_eight_bit_values() {
        reads::<u8>(&[("0", 0), ("255", 255), ("42", 42)]);
    }

    #[test]
    fn reads_unsigned_sixteen_bit_values() {
        reads::<u16>(&[
            ("0", 0),
            ("65535", 65_535),
            ("1k", 1000),
            ("1ki", 1024),
            ("64k", 64_000),
        ]);
    }

    #[test]
    fn reads_unsigned_thirty_two_bit_values() {
        reads::<u32>(&[
            ("0", 0),
            ("4294967295", 4_294_967_295),
            ("2k", 2_000),
            ("2M", 2_000_000),
            ("2G", 2_000_000_000),
            ("2ki", 2_048),
            ("2Mi", 2_097_152),
            ("1Gi", 1_073_741_824),
        ]);
    }

    #[test]
    fn reads_unsigned_sixty_four_bit_values() {
        reads::<u64>(&[
            ("0", 0),
            ("1k", 1_000),
            ("1M", 1_000_000),
            ("1G", 1_000_000_000),
            ("1T", 1_000_000_000_000),
            ("1P", 1_000_000_000_000_000),
            ("1E", 1_000_000_000_000_000_000),
            ("5G", 5_000_000_000),
            ("1ki", 1_024),
            ("1Mi", 1_048_576),
            ("1000Gi", 1_073_741_824_000),
            ("18446744073709551615", 18_446_744_073_709_551_615),
            ("15Ei", 17_293_822_569_102_704_640),
        ]);
    }

    #[test]
    fn reads_hexadecimal_values() {
        reads::<u8>(&[("0xFF", 255), ("0x0A", 10), ("0x1", 1)]);
        reads::<u16>(&[("0xFFFF", 65_535)]);
        reads::<u32>(&[("0xFFFFFFFF", 4_294_967_295)]);
        reads::<u64>(&[("0x100000000", 4_294_967_296)]);
        reads::<i32>(&[("0xFF", 255), ("-0x10", -16)]);
    }

    #[test]
    fn reads_suffix_ignoring_case() {
        reads::<u64>(&[("1ki", 1024), ("1Ki", 1024), ("1kI", 1024)]);
        reads::<u64>(&[("1k", 1000), ("1K", 1000)]);
        reads::<u64>(&[
            ("1m", 1_000_000),
            ("1g", 1_000_000_000),
            ("1t", 1_000_000_000_000),
        ]);
        reads::<u64>(&[
            ("1p", 1_000_000_000_000_000),
            ("1e", 1_000_000_000_000_000_000),
        ]);
    }

    #[test]
    fn reads_suffix_multiplier_verbatim() {
        reads::<u64>(&[
            ("1000k", 1_000_000),
            ("1024ki", 1_048_576),
            ("1048576ki", 1_073_741_824),
        ]);
    }

    #[test]
    fn reads_pointer_sized_integers() {
        reads::<usize>(&[("1ki", 1024)]);
        reads::<isize>(&[("-2k", -2000)]);
    }

    #[test]
    fn writes_eight_bit_values_without_suffix() {
        writes::<i8>(&[
            (0, "0"),
            (42, "42"),
            (-42, "-42"),
            (127, "127"),
            (-128, "-128"),
        ]);
        writes::<u8>(&[(0, "0"), (255, "255"), (42, "42")]);
    }

    #[test]
    fn writes_sixteen_bit_values() {
        writes::<i16>(&[
            (0, "0"),
            (1000, "1k"),
            (-2000, "-2k"),
            (1024, "1ki"),
            (-32_768, "-32ki"),
        ]);
        writes::<u16>(&[
            (0, "0"),
            (1000, "1k"),
            (1024, "1ki"),
            (32_768, "32ki"),
            (64_000, "64k"),
            (65_535, "65535"),
        ]);
    }

    #[test]
    fn writes_thirty_two_bit_values() {
        writes::<i32>(&[
            (0, "0"),
            (1_000, "1k"),
            (-3_000, "-3k"),
            (1_000_000, "1M"),
            (2_000_000_000, "2G"),
            (1_024, "1ki"),
            (1_048_576, "1Mi"),
            (1_073_741_824, "1Gi"),
            (-2_147_483_648, "-2Gi"),
        ]);
        writes::<u32>(&[
            (0, "0"),
            (2_000, "2k"),
            (2_000_000, "2M"),
            (2_000_000_000, "2G"),
            (2_048, "2ki"),
            (2_097_152, "2Mi"),
            (70_000, "70k"),
            (255_000, "255k"),
            (2_147_483_648, "2Gi"),
            (4_294_967_295, "4294967295"),
        ]);
    }

    #[test]
    fn writes_sixty_four_bit_values() {
        writes::<i64>(&[
            (0, "0"),
            (1_000, "1k"),
            (1_000_000, "1M"),
            (1_000_000_000, "1G"),
            (1_000_000_000_000, "1T"),
            (1_000_000_000_000_000, "1P"),
            (1_000_000_000_000_000_000, "1E"),
            (-1_000_000_000_000_000_000, "-1E"),
            (1_024, "1ki"),
            (1_048_576, "1Mi"),
            (1_073_741_824, "1Gi"),
        ]);
        writes::<u64>(&[
            (0, "0"),
            (1_000, "1k"),
            (1_000_000_000_000_000_000, "1E"),
            (1_024, "1ki"),
            (1_048_576, "1Mi"),
            (4_294_967_296, "4Gi"),
            (1_073_741_824_000, "1000Gi"),
            (9_223_372_036_854_775_808, "8Ei"),
        ]);
    }

    #[test]
    fn writes_with_the_larger_of_decimal_and_binary_multiplier() {
        writes::<u64>(&[
            (1_000, "1k"),
            (1_024, "1ki"),
            (64_000, "64k"),
            (1_000_000, "1M"),
        ]);
        writes::<u64>(&[(1_024_000, "1000ki"), (1_048_576, "1Mi")]);
    }

    #[test]
    fn rejects_empty_text() {
        assert_eq!(parse_size::<u32>(""), Err(SizeError::Empty));
    }

    #[test]
    fn rejects_malformed_text() {
        for text in [
            "-", "+1", " 1", "1 ", "1 k", "1.5", "1e3", "0x", "0xG", "0x10k", "1ki1", "k", "٣",
        ] {
            assert_eq!(
                parse_size::<u32>(text),
                Err(SizeError::Invalid),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_unknown_suffix() {
        for (text, suffix) in [
            ("1i", "i"),
            ("1234i", "i"),
            ("1I", "I"),
            ("1q", "q"),
            ("1MM", "MM"),
            ("1KiB", "KiB"),
            ("0XFF", "XFF"),
        ] {
            assert_eq!(
                parse_size::<u64>(text),
                Err(SizeError::UnknownSuffix(suffix.to_owned())),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_value_outside_target_type() {
        assert_eq!(parse_size::<u16>("70k"), Err(SizeError::OutOfRange(70_000)));
        assert_eq!(
            parse_size::<u16>("128Mi"),
            Err(SizeError::OutOfRange(134_217_728))
        );
        assert_eq!(parse_size::<u8>("1024"), Err(SizeError::OutOfRange(1024)));
        assert_eq!(parse_size::<u8>("0x100"), Err(SizeError::OutOfRange(256)));
        assert_eq!(parse_size::<i8>("1k"), Err(SizeError::OutOfRange(1000)));
        assert_eq!(parse_size::<i8>("-1k"), Err(SizeError::OutOfRange(-1000)));
        assert_eq!(parse_size::<i8>("128"), Err(SizeError::OutOfRange(128)));
        assert_eq!(parse_size::<i8>("-129"), Err(SizeError::OutOfRange(-129)));
        assert_eq!(
            parse_size::<u32>("1T"),
            Err(SizeError::OutOfRange(1_000_000_000_000))
        );
        assert_eq!(
            parse_size::<u32>("128Gi"),
            Err(SizeError::OutOfRange(137_438_953_472))
        );
        assert_eq!(
            parse_size::<i32>("128Gi"),
            Err(SizeError::OutOfRange(137_438_953_472))
        );
        assert_eq!(parse_size::<u64>("-1"), Err(SizeError::OutOfRange(-1)));
        assert_eq!(
            parse_size::<u64>("16Ei"),
            Err(SizeError::OutOfRange(18_446_744_073_709_551_616))
        );
        assert_eq!(
            parse_size::<i64>("9223372036854775808"),
            Err(SizeError::OutOfRange(9_223_372_036_854_775_808))
        );
        assert_eq!(
            parse_size::<i64>("-9223372036854775809"),
            Err(SizeError::OutOfRange(-9_223_372_036_854_775_809))
        );
        assert_eq!(
            parse_size::<u64>("100Ei"),
            Err(SizeError::OutOfRange(115_292_150_460_684_697_600))
        );
    }

    #[test]
    fn rejects_value_beyond_hundred_twenty_eight_bits() {
        assert_eq!(
            parse_size::<u64>("340282366920938463463374607431768211456"),
            Err(SizeError::TooLarge)
        );
        assert_eq!(
            parse_size::<u64>("0x100000000000000000000000000000000"),
            Err(SizeError::TooLarge)
        );
        assert_eq!(
            parse_size::<u64>("340282366920938463463374607431768211455E"),
            Err(SizeError::TooLarge)
        );
    }

    #[test]
    fn reads_its_own_writing() {
        let mut values: Vec<i64> = (0..2_000).collect();
        values.extend([
            1_048_576,
            -1_048_576,
            1_000_000,
            -1_000_000,
            123_456_789,
            i64::MAX,
            i64::MIN,
        ]);
        for value in values {
            let text = format_size(value);
            assert_eq!(parse_size::<i64>(&text), Ok(value), "read back {text:?}");
        }
    }
}
