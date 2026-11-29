//! Форматирование величин для человека: размеры, длительности, числа нагрузки.

/// Форматирует размер в человекочитаемом виде: байты, КиБ, МиБ или ГиБ
/// с одним знаком после разделителя.
pub(super) fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} Б");
    }
    let (value, unit) = if bytes < 1_048_576 {
        (bytes as f64 / 1024.0, "КиБ")
    } else if bytes < 1_073_741_824 {
        (bytes as f64 / 1_048_576.0, "МиБ")
    } else {
        (bytes as f64 / 1_073_741_824.0, "ГиБ")
    };
    format!("{} {unit}", format_decimal(value, 1))
}

/// Форматирует длительность: непустые старшие единицы, секунды всегда.
///
/// При наличии минут или часов секунды и минуты дополняются до двух разрядов.
pub(super) fn format_duration(duration: std::time::Duration) -> String {
    let total = duration.as_secs();
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    let mut parts: Vec<String> = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}ч"));
    }
    if hours > 0 || minutes > 0 {
        if hours > 0 {
            parts.push(format!("{minutes:02}м"));
        } else {
            parts.push(format!("{minutes}м"));
        }
        parts.push(format!("{seconds:02}с"));
    } else {
        parts.push(format!("{seconds}с"));
    }
    parts.join(" ")
}

/// Форматирует число нагрузки: три знака после разделителя.
pub(super) fn format_load(value: f64) -> String {
    format_decimal(value, 3)
}

/// Форматирует число с фиксированным числом знаков и запятой-разделителем.
fn format_decimal(value: f64, decimals: usize) -> String {
    format!("{:.*}", decimals, value).replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::{format_duration, format_load, format_size};
    use std::time::Duration;

    #[test]
    fn size_edges() {
        assert_eq!(format_size(0), "0 Б");
        assert_eq!(format_size(1), "1 Б");
        assert_eq!(format_size(1023), "1023 Б");
        assert_eq!(format_size(1024), "1,0 КиБ");
        assert_eq!(format_size(1_048_576), "1,0 МиБ");
        assert_eq!(format_size(1_073_741_824), "1,0 ГиБ");
        assert_eq!(format_size(277_348_352), "264,5 МиБ");
    }

    #[test]
    fn duration_edges() {
        assert_eq!(format_duration(Duration::from_secs(0)), "0с");
        assert_eq!(format_duration(Duration::from_secs(59)), "59с");
        assert_eq!(format_duration(Duration::from_secs(60)), "1м 00с");
        assert_eq!(format_duration(Duration::from_secs(3600)), "1ч 00м 00с");
        assert_eq!(format_duration(Duration::from_secs(86_400)), "24ч 00м 00с");
        assert_eq!(format_duration(Duration::from_secs(90_061)), "25ч 01м 01с");
    }

    #[test]
    fn load_three_digits() {
        assert_eq!(format_load(1.0), "1,000");
        assert_eq!(format_load(0.125), "0,125");
        assert_eq!(format_load(2.0 / 3.0), "0,667");
    }
}
