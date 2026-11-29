//! Предел памяти контейнера по данным cgroup.
//!
//! Читается cgroup v2 (`/sys/fs/cgroup/memory.max`); если файла нет — cgroup v1
//! (`/sys/fs/cgroup/memory/memory.limit_in_bytes`). Разбор текстов выделен в
//! чистые функции (`limit_from`, `limit_reading`) и тестируется на образцах без
//! настоящих cgroup.

/// Путь к файлу предела памяти cgroup v2.
const V2_PATH: &str = "/sys/fs/cgroup/memory.max";

/// Путь к файлу предела памяти cgroup v1.
const V1_PATH: &str = "/sys/fs/cgroup/memory/memory.limit_in_bytes";

/// Число байт, начиная с которого значение cgroup v1 считается отсутствием предела.
///
/// Порог: 2^62 байт (4 ЭиБ). Обоснование. Ядро записывает «предела нет» в v1
/// максимально представимым для счётчика страниц числом: `PAGE_COUNTER_MAX`
/// (на 64-битных системах с страницей 4 КиБ это `LONG_MAX`, округлённый вниз до
/// страницы, — 9 223 372 036 854 771 712 ≈ 2^63), а старые ядра и некоторые
/// среды исполнения писали `u64::MAX`. Реальные пределы контейнеров не превышают
/// объём узла — единицы ТиБ (порядок 2^43), что в сотни тысяч раз меньше
/// порога, поэтому порог 2^62 отличает «предела нет» от любого реального
/// значения с запасом в обе стороны.
const V1_UNLIMITED_THRESHOLD: u64 = 1u64 << 62;

/// Предел памяти контейнера в байтах; `None`, если предела нет или его
/// не удалось определить.
///
/// Сначала читается cgroup v2 (`memory.max`, значение `max` означает отсутствие
/// предела); если файла нет — cgroup v1 (`memory.limit_in_bytes`). Если не
/// читается ни один файл либо текст не удаётся разобрать, возвращается `None`
/// с записью предупреждения в журнал.
pub(crate) fn container_limit() -> Option<u64> {
    // При наличии v2 файла v1 не читается вовсе.
    let v2 = read_text(V2_PATH);
    let v1 = if v2.is_none() {
        read_text(V1_PATH)
    } else {
        None
    };

    match limit_reading(v2.as_deref(), v1.as_deref()) {
        LimitReading::Limited(limit) => {
            tracing::debug!(
                limit,
                path = path_of(v2.is_some()),
                "container memory limit is detected"
            );
            Some(limit)
        }
        // Предела нет — внутри контейнера штатный исход, вне его единственно возможный.
        LimitReading::Unlimited | LimitReading::Unknown => {
            tracing::debug!(
                path = path_of(v2.is_some()),
                readable = v2.is_some() || v1.is_some(),
                "container memory limit is not detected: there is no limit or the cgroup limit file is not recognized"
            );
            None
        }
    }
}

/// Имя файла, по которому определялся предел: `"memory.max"` для v2 либо
/// `"memory.limit_in_bytes"` для v1. Используется только как структурное поле
/// журнала.
fn path_of(v2: bool) -> &'static str {
    if v2 { V2_PATH } else { V1_PATH }
}

/// Читает текст файла целиком; ошибка чтения даёт `None`. Обрезкой текста
/// занимается разбор (`limit_reading`).
fn read_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Разбор итога чтения файлов предела: предел найден, «предела нет» либо
/// данные не разобрать.
///
/// Логика разбора выделена в чистую функцию, чтобы тестировать её на образцах
/// текстов без настоящих cgroup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LimitReading {
    /// Контейнеру назначен конечный предел памяти, байт.
    Limited(u64),
    /// Явно записано отсутствие предела: `max` в v2 или пороговое число в v1.
    Unlimited,
    /// Текстов нет либо они не разобраны — предел определить не удалось.
    Unknown,
}

/// Разбирает тексты файлов предела cgroup v2 и v1 в [`LimitReading`].
///
/// При наличии текста v2 текст v1 не рассматривается вовсе (как если бы файла
/// v1 не существовало). Пустые и испорченные тексты дают [`LimitReading::Unknown`].
pub(crate) fn limit_reading(v2: Option<&str>, v1: Option<&str>) -> LimitReading {
    if let Some(text) = v2 {
        return parse_v2(text.trim());
    }
    if let Some(text) = v1 {
        return parse_v1(text.trim());
    }
    LimitReading::Unknown
}

/// Разбирает тексты файлов предела cgroup v2 и v1 в предел в байтах.
///
/// Возврат `None` объединяет два случая — «предела нет» (`Unlimited`) и
/// «данные не разобрать» (`Unknown`); при необходимости их различения
/// используется [`limit_reading`]. При наличии текста v2 текст v1 не нужен.
#[cfg(test)]
pub(crate) fn limit_from(v2: Option<&str>, v1: Option<&str>) -> Option<u64> {
    match limit_reading(v2, v1) {
        LimitReading::Limited(limit) => Some(limit),
        LimitReading::Unlimited | LimitReading::Unknown => None,
    }
}

/// Разбирает значение `memory.max` cgroup v2: число — предел, `max` —
/// «предела нет», прочее — не разобрать.
fn parse_v2(text: &str) -> LimitReading {
    if text == "max" {
        return LimitReading::Unlimited;
    }
    match text.parse::<u64>() {
        Ok(limit) => LimitReading::Limited(limit),
        Err(_) => LimitReading::Unknown,
    }
}

/// Разбирает значение `memory.limit_in_bytes` cgroup v1: число меньше порога —
/// предел, число не меньше порога — «предела нет», прочее — не разобрать.
fn parse_v1(text: &str) -> LimitReading {
    match text.parse::<u64>() {
        Ok(limit) if limit >= V1_UNLIMITED_THRESHOLD => LimitReading::Unlimited,
        Ok(limit) => LimitReading::Limited(limit),
        Err(_) => LimitReading::Unknown,
    }
}

#[cfg(test)]
mod tests {
    // В тестах допускается expect: неудачный разбор образца здесь — ошибка теста.
    #![allow(clippy::expect_used)]

    use super::{LimitReading, container_limit, limit_from, limit_reading};
    use crate::memory::resident_bytes;

    #[test]
    fn v2_max_means_no_limit() {
        assert_eq!(limit_from(Some("max\n"), None), None);
        assert_eq!(
            limit_reading(Some("max"), Some("123")),
            LimitReading::Unlimited
        );
    }

    #[test]
    fn v2_number_is_limit() {
        assert_eq!(limit_from(Some("1073741824\n"), None), Some(1_073_741_824));
        assert_eq!(limit_from(Some("0"), None), Some(0));
    }

    #[test]
    fn v1_huge_number_means_no_limit() {
        // Типичное значение ядра: PAGE_COUNTER_MAX = LONG_MAX, округлённый до страницы.
        assert_eq!(limit_from(None, Some("9223372036854771712")), None);
        // Старые ядра и среды исполнения писали u64::MAX.
        assert_eq!(limit_from(None, Some("18446744073709551615")), None);
        // Сам порог (2^62 = 4 ЭиБ) и всё, что выше, — «предела нет».
        assert_eq!(limit_from(None, Some("4611686018427387904")), None);
    }

    #[test]
    fn v1_ordinary_number_is_limit() {
        assert_eq!(limit_from(None, Some("268435456\n")), Some(268_435_456));
        // Граница порога снизу: последнее значение, ещё трактуемое как предел.
        assert_eq!(
            limit_from(None, Some("4611686018427387903")),
            Some(4_611_686_018_427_387_903)
        );
    }

    #[test]
    fn v2_presence_makes_v1_irrelevant() {
        // Число в v2 при мусоре в v1: v1 не рассматривается.
        assert_eq!(limit_from(Some("4096\n"), Some("мусор")), Some(4_096));
        // «max» в v2 при обычном числе в v1: всё равно «предела нет».
        assert_eq!(limit_from(Some("max"), Some("4096")), None);
        // Испорченный v2 при годном v1: файл v2 есть, значит система v2 — v1 не спасает.
        assert_eq!(
            limit_reading(Some("abc"), Some("4096")),
            LimitReading::Unknown
        );
    }

    #[test]
    fn empty_or_broken_texts_are_unknown() {
        assert_eq!(limit_from(None, None), None);
        assert_eq!(limit_reading(None, None), LimitReading::Unknown);
        assert_eq!(limit_reading(Some(""), Some("")), LimitReading::Unknown);
        assert_eq!(limit_reading(Some(" \n"), None), LimitReading::Unknown);
        assert_eq!(limit_reading(Some("-1"), None), LimitReading::Unknown);
        assert_eq!(limit_reading(Some("12 GiB"), None), LimitReading::Unknown);
        assert_eq!(limit_reading(None, Some("")), LimitReading::Unknown);
        assert_eq!(limit_reading(None, Some("abc")), LimitReading::Unknown);
    }

    #[test]
    fn container_limit_does_not_panic() {
        // Значение зависит от машины (наличия cgroup v2/v1); проверяется лишь
        // отсутствие паники, само значение печатается в выводе теста.
        let limit = container_limit();
        println!("container_limit on this machine: {limit:?}");
        let resident = resident_bytes();
        println!("resident_bytes on this machine: {resident:?}");
    }
}
