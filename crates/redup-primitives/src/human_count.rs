//! Счёт и скорость в записи для человека: `10.2K`, `3.29MiB`, `1.00kitem/s`.

use std::time::Duration;

use crate::magnitude::magnitude;

/// Десятичные порядки счёта: предел, делитель и обозначение. У последнего порядка предела нет.
const DECIMAL_STEPS: [(u128, f64, &str); 6] = [
    (1_000_000, 1e3, "K"),
    (1_000_000_000, 1e6, "M"),
    (1_000_000_000_000, 1e9, "G"),
    (1_000_000_000_000_000, 1e12, "T"),
    (1_000_000_000_000_000_000, 1e15, "P"),
    (u128::MAX, 1e18, "E"),
];
/// Двоичные порядки счёта: предел, делитель и обозначение. У последнего порядка предела нет.
const BINARY_STEPS: [(u128, f64, &str); 6] = [
    (1_048_576, 1_024.0, "Ki"),
    (1_073_741_824, 1_048_576.0, "Mi"),
    (1_099_511_627_776, 1_073_741_824.0, "Gi"),
    (1_125_899_906_842_624, 1_099_511_627_776.0, "Ti"),
    (1_152_921_504_606_846_976, 1_125_899_906_842_624.0, "Pi"),
    (u128::MAX, 1_152_921_504_606_846_976.0, "Ei"),
];

/// Форматирование счёта для человека: округление до ближайшего порядка.
///
/// Мантисса занимает четыре значащих символа: `0.12`, `1.23`, `12.3`, `1234`. Числа меньше
/// тысячи (для двоичных порядков — 1024) записываются целиком. Реализован для всех целых типов.
///
/// ```
/// # use std::time::Duration;
/// # use redup_primitives::HumanCount;
/// let second = Duration::from_secs(1);
/// assert_eq!(10245.to_human(), "10.2K");
/// assert_eq!(10245.to_human_bi(), "10.0KiB");
/// assert_eq!(150_000_000_u64.to_human_with("blobs"), "150Mblobs");
/// assert_eq!(2048_u64.to_speed(second), "2.05kitem/s");
/// assert_eq!(2048_u64.to_speed_with(second, "doc"), "2.05kdoc/s");
/// assert_eq!(1024_u32.to_speed_bi(second), "1.00KiBps");
/// ```
pub trait HumanCount {
    /// Десятичные порядки без единицы: `10.2K`.
    fn to_human(self) -> String
    where
        Self: Sized,
    {
        self.to_human_with("")
    }

    /// Десятичные порядки с единицей: `10.2KB`.
    fn to_human_with(self, item: &str) -> String;

    /// Двоичные порядки с единицей `B`: `10.0KiB`.
    fn to_human_bi(self) -> String
    where
        Self: Sized,
    {
        self.to_human_bi_with("B")
    }

    /// Двоичные порядки с единицей: `3.29MiBlobs`.
    fn to_human_bi_with(self, item: &str) -> String;

    /// Скорость в десятичных порядках с единицей `item`: `1.00kitem/s`.
    fn to_speed(self, elapsed: Duration) -> String
    where
        Self: Sized,
    {
        self.to_speed_with(elapsed, "item")
    }

    /// Скорость в десятичных порядках с единицей: `2.05kdoc/s`.
    ///
    /// Если время равно нулю, а счёт нет, результат — `5 in a flash`.
    fn to_speed_with(self, elapsed: Duration, item: &str) -> String;

    /// Скорость в двоичных порядках с единицей `B`: `1.00KiBps`.
    fn to_speed_bi(self, elapsed: Duration) -> String
    where
        Self: Sized,
    {
        self.to_speed_bi_with(elapsed, "B")
    }

    /// Скорость в двоичных порядках с единицей: `2.00Kidocps`.
    ///
    /// Если время равно нулю, а счёт нет, результат — `5 in a flash`.
    fn to_speed_bi_with(self, elapsed: Duration, item: &str) -> String;
}

macro_rules! implement_human_count {
    ($($ty:ty),* $(,)?) => {
        $(
            impl HumanCount for $ty {
                fn to_human_with(self, item: &str) -> String {
                    decimal(self.into(), item)
                }

                fn to_human_bi_with(self, item: &str) -> String {
                    binary(self.into(), item)
                }

                fn to_speed_with(self, elapsed: Duration, item: &str) -> String {
                    speed(self.into(), elapsed, item)
                }

                fn to_speed_bi_with(self, elapsed: Duration, item: &str) -> String {
                    speed_binary(self.into(), elapsed, item)
                }
            }
        )*
    };
}

/// То же для типов размера, у которых нет преобразования в [`i128`] через [`From`].
macro_rules! implement_human_count_for_pointer_sizes {
    ($($ty:ty),* $(,)?) => {
        $(
            impl HumanCount for $ty {
                fn to_human_with(self, item: &str) -> String {
                    decimal(self as i128, item)
                }

                fn to_human_bi_with(self, item: &str) -> String {
                    binary(self as i128, item)
                }

                fn to_speed_with(self, elapsed: Duration, item: &str) -> String {
                    speed(self as i128, elapsed, item)
                }

                fn to_speed_bi_with(self, elapsed: Duration, item: &str) -> String {
                    speed_binary(self as i128, elapsed, item)
                }
            }
        )*
    };
}

implement_human_count!(u8, u16, u32, u64, i8, i16, i32, i64, i128);
implement_human_count_for_pointer_sizes!(usize, isize);

/// Счёт в десятичных порядках с единицей.
fn decimal(value: i128, item: &str) -> String {
    let (sign, size) = split(value);
    in_steps(size, &DECIMAL_STEPS, 1_000, item, sign)
}

/// Счёт в двоичных порядках с единицей.
fn binary(value: i128, item: &str) -> String {
    let (sign, size) = split(value);
    in_steps(size, &BINARY_STEPS, 1_024, item, sign)
}

/// Скорость в десятичных порядках: `1.00kitem/s`.
fn speed(value: i128, elapsed: Duration, item: &str) -> String {
    let (sign, count) = split(value);
    if elapsed.is_zero() && count != 0 {
        return format!("{sign}{count} in a flash");
    }
    let (mantissa, prefix) = decimal_rate(rate(count, elapsed));
    format!("{sign}{mantissa}{prefix}{item}/s")
}

/// Скорость в двоичных порядках: `1.00KiBps`.
fn speed_binary(value: i128, elapsed: Duration, item: &str) -> String {
    let (sign, count) = split(value);
    if elapsed.is_zero() && count != 0 {
        return format!("{sign}{count} in a flash");
    }
    let (mantissa, prefix) = binary_rate(rate(count, elapsed));
    format!("{sign}{mantissa}{prefix}{item}ps")
}

/// Разделяет знак и модуль числа.
fn split(value: i128) -> (&'static str, u128) {
    if value < 0 {
        ("-", value.unsigned_abs())
    } else {
        ("", value.unsigned_abs())
    }
}

/// Записывает число в порядке из `steps`; числа меньше `whole` записываются целиком.
fn in_steps(
    size: u128,
    steps: &[(u128, f64, &str)],
    whole: u128,
    item: &str,
    sign: &str,
) -> String {
    if size < whole {
        return format!("{sign}{size}{item}");
    }
    // Порядок — первый, предела которого число не достигло.
    let (divisor, prefix) = steps
        .iter()
        .find(|(limit, _, _)| size < *limit)
        .map_or((1.0, ""), |(_, divisor, prefix)| (*divisor, *prefix));
    format!("{sign}{}{prefix}{item}", magnitude(size as f64 / divisor))
}

/// Скорость — счёт за секунду; нулевое время при нулевом счёте даёт нулевую скорость.
fn rate(count: u128, elapsed: Duration) -> f64 {
    if elapsed.is_zero() {
        0.0
    } else {
        count as f64 / elapsed.as_secs_f64()
    }
}

/// Скорость в десятичных порядках: мантисса и приставка. До `0.1` счёта в секунду пишутся
/// тысячные доли с приставкой `m`.
fn decimal_rate(mut rate: f64) -> (String, &'static str) {
    if rate < 0.1 {
        (magnitude(rate * 1_000.0), "m")
    } else if rate < 1_000.0 {
        (magnitude(rate), "")
    } else {
        rate /= 1_000.0;
        if rate < 1_000.0 {
            (magnitude(rate), "k")
        } else {
            rate /= 1_000.0;
            if rate < 1_000.0 {
                (magnitude(rate), "M")
            } else {
                rate /= 1_000.0;
                if rate < 1_000.0 {
                    (magnitude(rate), "G")
                } else {
                    (magnitude(rate / 1_000.0), "T")
                }
            }
        }
    }
}

/// Скорость в двоичных порядках: мантисса и приставка.
fn binary_rate(mut rate: f64) -> (String, &'static str) {
    if rate < 1_024.0 {
        (magnitude(rate), "")
    } else {
        rate /= 1_024.0;
        if rate < 1_024.0 {
            (magnitude(rate), "Ki")
        } else {
            rate /= 1_024.0;
            if rate < 1_024.0 {
                (magnitude(rate), "Mi")
            } else {
                rate /= 1_024.0;
                if rate < 1_024.0 {
                    (magnitude(rate), "Gi")
                } else {
                    (magnitude(rate / 1_024.0), "Ti")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::HumanCount;

    #[test]
    fn writes_count_in_decimal_orders() {
        let cases: &[(i64, &str, &str)] = &[
            (0, "0", "0B"),
            (5, "5", "5B"),
            (999, "999", "999B"),
            (1000, "1.00K", "1.00KB"),
            (1001, "1.00K", "1.00KB"),
            (1005, "1.01K", "1.01KB"),
            (10245, "10.2K", "10.2KB"),
            (1500000, "1.50M", "1.50MB"),
            (999949, "1000K", "1000KB"),
            (999999, "1000K", "1000KB"),
            (1000000, "1.00M", "1.00MB"),
            (123456789, "123M", "123MB"),
            (987654321, "988M", "988MB"),
            (1234567890123, "1.23T", "1.23TB"),
            (1000000000000000, "1.00P", "1.00PB"),
            (1125899906842624, "1.13P", "1.13PB"),
            (450000000000000001, "450P", "450PB"),
            (1000000000000000000, "1.00E", "1.00EB"),
            (1500000000000000000, "1.50E", "1.50EB"),
            (9223372036854775807, "9.22E", "9.22EB"),
            (-5, "-5", "-5B"),
            (-10245, "-10.2K", "-10.2KB"),
            (-17000000000000, "-17.0T", "-17.0TB"),
            (-9223372036854775807, "-9.22E", "-9.22EB"),
        ];
        for (count, bare, bytes) in cases {
            assert_eq!(count.to_human(), *bare, "to_human of {count}");
            assert_eq!(count.to_human_with("B"), *bytes, "to_human_with of {count}");
        }
    }

    #[test]
    fn appends_item_to_decimal_orders() {
        assert_eq!(150_000_000_i64.to_human_with("xx"), "150Mxx");
        assert_eq!(16_000_000_000_i64.to_human_with("5ka"), "16.0G5ka");
        assert_eq!(10245_u32.to_human_with("blobs"), "10.2Kblobs");
    }

    #[test]
    fn writes_count_in_binary_orders() {
        let cases: &[(i64, &str, &str)] = &[
            (0, "0", "0B"),
            (5, "5", "5B"),
            (1023, "1023", "1023B"),
            (1024, "1.00Ki", "1.00KiB"),
            (10245, "10.0Ki", "10.0KiB"),
            (1024000, "1000Ki", "1000KiB"),
            (1048575, "1024Ki", "1024KiB"),
            (1048576, "1.00Mi", "1.00MiB"),
            (1073741824, "1.00Gi", "1.00GiB"),
            (157286400, "150Mi", "150MiB"),
            (17179869184, "16.0Gi", "16.0GiB"),
            (182536110080, "170Gi", "170GiB"),
            (9223372036854775807, "8.00Ei", "8.00EiB"),
            (-5, "-5", "-5B"),
            (-10245, "-10.0Ki", "-10.0KiB"),
            (-182536110080, "-170Gi", "-170GiB"),
        ];
        for (count, bare, bytes) in cases {
            assert_eq!(count.to_human_bi_with(""), *bare, "to_human_bi of {count}");
            assert_eq!(count.to_human_bi(), *bytes, "to_human_bi of {count}");
        }
    }

    #[test]
    fn appends_item_to_binary_orders() {
        assert_eq!(157_286_400_i64.to_human_bi_with("xx"), "150Mixx");
        assert_eq!(17_179_869_184_u64.to_human_bi_with("5ka"), "16.0Gi5ka");
    }

    #[test]
    fn writes_speed_in_decimal_orders() {
        let cases: &[(i64, u64, &str, &str)] = &[
            (1000, 1, "item", "1.00kitem/s"),
            (123, 1, "item", "123item/s"),
            (0, 1, "item", "0.00mitem/s"),
            (1024, 1, "item", "1.02kitem/s"),
            (999, 1, "item", "999item/s"),
            (1, 10, "item", "0.10item/s"),
            (1, 11, "item", "90.9mitem/s"),
            (1, 1000, "item", "1.00mitem/s"),
            (999999, 1, "item", "1000kitem/s"),
            (1000000, 1, "item", "1.00Mitem/s"),
            (1500000, 1, "item", "1.50Mitem/s"),
            (1005000, 1, "item", "1.01Mitem/s"),
            (999999999, 1, "item", "1000Mitem/s"),
            (1000000000000, 1, "item", "1.00Titem/s"),
            (1000000000000000, 1, "item", "1000Titem/s"),
            (5000000000000000, 1, "item", "5000Titem/s"),
            (9223372036854775807, 1, "item", "9223372Titem/s"),
            (9, 8, "item", "1.13item/s"),
            (-1500, 1, "item", "-1.50kitem/s"),
            (999949, 1, "item", "1000kitem/s"),
            (2048, 1024, "item", "2.00item/s"),
            (5, 0, "item", "5 in a flash"),
            (-5, 0, "item", "-5 in a flash"),
            (2048, 1, "doc", "2.05kdoc/s"),
            (10000000000000, 1000, "req", "10.0Greq/s"),
            (2048, 1, "blobs", "2.05kblobs/s"),
        ];
        for (count, seconds, item, expected) in cases {
            let elapsed = Duration::from_secs(*seconds);
            assert_eq!(
                count.to_speed_with(elapsed, item),
                *expected,
                "speed of {count} in {seconds} s"
            );
        }
        assert_eq!(1000_i64.to_speed(Duration::from_secs(1)), "1.00kitem/s");
    }

    #[test]
    fn writes_speed_in_binary_orders() {
        let cases: &[(i64, u64, &str, &str)] = &[
            (1024, 1, "B", "1.00KiBps"),
            (1000, 1, "B", "1000Bps"),
            (0, 1, "B", "0.00Bps"),
            (1, 2, "B", "0.50Bps"),
            (1023, 1, "B", "1023Bps"),
            (1, 1024, "B", "0.00Bps"),
            (1048576, 1, "B", "1.00MiBps"),
            (1073741824, 1, "B", "1.00GiBps"),
            (1099511627776, 1, "B", "1.00TiBps"),
            (-2048, 1, "B", "-2.00KiBps"),
            (5, 0, "B", "5 in a flash"),
            (-5, 0, "B", "-5 in a flash"),
            (9, 8, "B", "1.13Bps"),
            (2048, 1, "doc", "2.00Kidocps"),
        ];
        for (count, seconds, item, expected) in cases {
            let elapsed = Duration::from_secs(*seconds);
            assert_eq!(
                count.to_speed_bi_with(elapsed, item),
                *expected,
                "speed of {count} in {seconds} s"
            );
        }
        assert_eq!(1024_i64.to_speed_bi(Duration::from_secs(1)), "1.00KiBps");
    }

    #[test]
    fn zero_time_with_zero_count_is_zero_speed() {
        assert_eq!(0_u64.to_speed(Duration::ZERO), "0.00mitem/s");
        assert_eq!(0_u64.to_speed_bi(Duration::ZERO), "0.00Bps");
    }

    #[test]
    fn formats_every_integer_type() {
        assert_eq!(255_u8.to_human(), "255");
        assert_eq!(10245_u16.to_human(), "10.2K");
        assert_eq!(10245_u32.to_human(), "10.2K");
        assert_eq!(10245_u64.to_human(), "10.2K");
        assert_eq!(10245_usize.to_human(), "10.2K");
        assert_eq!((-100_i8).to_human(), "-100");
        assert_eq!((-10245_i16).to_human(), "-10.2K");
        assert_eq!((-10245_i32).to_human(), "-10.2K");
        assert_eq!((-10245_isize).to_human(), "-10.2K");
    }

    #[test]
    fn formats_both_ends_of_the_range() {
        assert_eq!(u64::MAX.to_human(), "18.4E");
        assert_eq!(u64::MAX.to_human_bi_with(""), "16.0Ei");
        assert_eq!(i64::MIN.to_human(), "-9.22E");
        assert!(i128::MIN.to_human().starts_with("-170"));
        assert!(i128::MIN.to_human().ends_with('E'));
        assert!(i128::MIN.to_human_bi_with("").ends_with("Ei"));
    }
}
