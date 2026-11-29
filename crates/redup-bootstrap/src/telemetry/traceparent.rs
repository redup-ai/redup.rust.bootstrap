//! Заголовок `traceparent`: идентификаторы трассировки и родительского отрезка.

/// Идентификатор трассировки: 16 байт.
pub(crate) type TraceId = [u8; 16];

/// Идентификатор отрезка: 8 байт.
pub(crate) type SpanId = [u8; 8];

/// Заголовок с идентификаторами трассировки.
pub(crate) const HEADER: &str = "traceparent";

/// Родительский контекст запроса: в какой трассировке и под каким отрезком он происходит.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TraceParent {
    /// Идентификатор трассировки.
    pub(crate) trace_id: TraceId,
    /// Идентификатор родительского отрезка.
    pub(crate) span_id: SpanId,
    /// Записывается ли трассировка.
    pub(crate) sampled: bool,
}

/// Разбирает заголовок `traceparent` в форме `версия-трассировка-отрезок-флаги`. `None` — заголовок
/// повреждён или содержит одни нули: такой заголовок игнорируется.
pub(crate) fn parse(header: &str) -> Option<TraceParent> {
    let mut parts = header.trim().split('-');
    let version = parts.next()?;
    let trace = parts.next()?;
    let span = parts.next()?;
    let flags = parts.next()?;
    if parts.next().is_some() || version.len() != 2 || flags.len() != 2 || version == "ff" {
        return None;
    }
    let trace_id = decode::<16>(trace)?;
    let span_id = decode::<8>(span)?;
    let flag = u8::from_str_radix(flags, 16).ok()?;
    Some(TraceParent {
        trace_id,
        span_id,
        sampled: flag & 1 == 1,
    })
}

/// Пишет идентификатор шестнадцатеричными цифрами нижнего регистра.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    text
}

/// Читает `N` байт из шестнадцатеричной записи; все нули — не идентификатор.
fn decode<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 {
        return None;
    }
    let mut bytes = [0u8; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    bytes.iter().any(|byte| *byte != 0).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{hex, parse};

    #[test]
    fn valid_header_is_read() {
        let parent = parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
            .expect("a valid header");
        assert_eq!(hex(&parent.trace_id), "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(hex(&parent.span_id), "00f067aa0ba902b7");
        assert!(parent.sampled);
    }

    #[test]
    fn not_sampled_flag_is_read() {
        let parent = parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-00")
            .expect("a valid header");
        assert!(!parent.sampled);
    }

    #[test]
    fn surrounding_whitespace_and_upper_case_are_tolerated() {
        assert!(parse(" 00-4BF92F3577B34DA6A3CE929D0E0E4736-00F067AA0BA902B7-01 ").is_some());
    }

    #[test]
    fn broken_headers_are_ignored() {
        assert_eq!(parse(""), None);
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-extra"),
            None
        );
        assert_eq!(
            parse("0-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e47-00f067aa0ba902b7-01"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b-01"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-1"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-zz"),
            None
        );
        assert_eq!(
            parse("ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
            None
        );
    }

    #[test]
    fn newer_version_with_the_same_layout_is_read() {
        // Заголовок следующей версии с той же структурой читается по правилам текущей.
        assert!(parse("01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01").is_some());
    }

    #[test]
    fn all_zero_identifiers_are_not_identifiers() {
        assert_eq!(
            parse("00-00000000000000000000000000000000-00f067aa0ba902b7-01"),
            None
        );
        assert_eq!(
            parse("00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01"),
            None
        );
    }
}
