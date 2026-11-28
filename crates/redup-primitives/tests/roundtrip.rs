//! Свойства «разбор после печати»: что записано, то и читается.

use std::time::Duration;

use proptest::prelude::*;
use redup_primitives::{
    Address, Hash128, Timestamp, format_duration, format_size, parse_duration, parse_size,
};

/// Диапазон моментов времени: от `0000-01-01` до `9999-12-31`.
const MIN_UNIX_SECONDS: i64 = -62_167_219_200;
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;

proptest! {
    // Результаты прогонов не записываются в файлы: упавший тест печатает минимальный контрпример.
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Любая длительность записывается и читается без потерь.
    #[test]
    fn duration_reads_back_after_writing(secs in any::<u64>(), nanos in 0u32..1_000_000_000) {
        let value = Duration::new(secs, nanos);
        prop_assert_eq!(parse_duration(&format_duration(value)), Ok(value));
    }

    /// Целое число записывается с суффиксом и читается тем же значением.
    #[test]
    fn signed_size_reads_back_after_writing(value in any::<i64>()) {
        prop_assert_eq!(parse_size::<i64>(&format_size(value)), Ok(value));
    }

    /// Беззнаковое число записывается с суффиксом и читается тем же значением.
    #[test]
    fn unsigned_size_reads_back_after_writing(value in any::<u64>()) {
        prop_assert_eq!(parse_size::<u64>(&format_size(value)), Ok(value));
    }

    /// Узкий целый тип читает свою запись, пока значение укладывается в тип.
    #[test]
    fn narrow_size_reads_back_after_writing(value in any::<i16>()) {
        prop_assert_eq!(parse_size::<i16>(&format_size(value)), Ok(value));
    }

    /// Запись с суффиксом равна числу, умноженному на множитель суффикса.
    #[test]
    fn suffix_multiplies_the_number(digit in 1u32..1000, step in 0u32..6, binary in any::<bool>()) {
        let base = if binary { 1_024_u128 } else { 1_000 };
        let letter = ["k", "M", "G", "T", "P", "E"][step as usize];
        let suffix = format!("{letter}{}", if binary { "i" } else { "" });
        let expected = u128::from(digit) * base.pow(step + 1);
        prop_assert_eq!(parse_size::<u128>(&format!("{digit}{suffix}")), Ok(expected));
    }

    /// Любой момент времени из поддерживаемых годов записывается и читается тем же моментом.
    #[test]
    fn timestamp_reads_back_after_writing(seconds in MIN_UNIX_SECONDS..=MAX_UNIX_SECONDS) {
        let value = Timestamp::from_unix_seconds(seconds).map_err(|_| TestCaseError::fail("seconds must fit"))?;
        prop_assert_eq!(value.to_string().parse::<Timestamp>(), Ok(value));
    }

    /// Любой отпечаток записывается 32 цифрами и читается тем же числом.
    #[test]
    fn hash_reads_back_after_writing(value in any::<u128>()) {
        let text = Hash128::from(value).to_string();
        prop_assert_eq!(text.len(), 32);
        prop_assert_eq!(text.parse::<Hash128>().map(u128::from), Ok(value));
    }

    /// Адрес читается, записывается и снова читается тем же адресом.
    #[test]
    fn address_reads_back_after_writing(
        host in "[a-z0-9][a-z0-9.-]{0,20}",
        port in 1u16..=65_535,
        with_scheme in 0u8..3,
    ) {
        let scheme = match with_scheme {
            0 => "",
            1 => "http://",
            _ => "https://",
        };
        let address = Address::parse(&format!("{scheme}{host}:{port}")).map_err(|_| TestCaseError::fail("address must be readable"))?;
        prop_assert_eq!(address.host(), host.as_str());
        prop_assert_eq!(address.port(), port);
        // Порт 443 означает TLS только без схемы; явная схема сильнее.
        prop_assert_eq!(address.is_tls(), with_scheme == 2 || (with_scheme == 0 && port == 443));
        let written = address.to_string();
        prop_assert_eq!(written.parse::<Address>(), Ok(address));
    }
}
