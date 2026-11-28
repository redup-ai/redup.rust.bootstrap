//! Адрес службы: `host:4200`, `https://host`, `[::1]:4200`.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::net::Ipv6Addr;
use std::str::FromStr;

use crate::address_error::AddressError;
use crate::scheme::Scheme;

/// Порт службы, записанной без схемы.
const GRPC_PORT: u16 = 4200;
/// Стандартный порт открытого текста.
const HTTP_PORT: u16 = 80;
/// Стандартный порт TLS.
const HTTPS_PORT: u16 = 443;

/// Адрес службы: хост, порт и схема.
///
/// Хост — имя в нижнем регистре, IPv4 или адрес IPv6 в квадратных скобках. Схема задаёт и режим
/// соединения, и порт по умолчанию:
///
/// | Запись | Порт | Соединение |
/// |---|---|---|
/// | `host` | 4200 | открытый текст |
/// | `host:5005` | 5005 | открытый текст |
/// | `host:443` | 443 | TLS |
/// | `http://host` | 80 | открытый текст |
/// | `https://host` | 443 | TLS |
/// | `grpc://host` | 4200 | открытый текст |
/// | `grpcs://host` | 443 | TLS |
///
/// Два адреса равны, если у них совпадают хост, порт и режим соединения. Запись на равенство не
/// влияет: `host:4200` и `http://host:4200` — один адрес.
///
/// ```
/// # use redup_primitives::Address;
/// let address = Address::parse("grpcs://example.com")?;
/// assert_eq!(address.host(), "example.com");
/// assert_eq!(address.port(), 443);
/// assert!(address.is_tls());
/// assert_eq!(address.to_string(), "https://example.com:443");
/// assert_eq!(Address::parse("[::1]:4200")?, Address::parse("http://[::1]:4200")?);
/// assert_eq!(Address::parse_list("a:4200; b:5005")?.len(), 2);
/// # Ok::<(), redup_primitives::AddressError>(())
/// ```
#[derive(Clone)]
pub struct Address {
    /// Хост в нижнем регистре; адрес IPv6 — в квадратных скобках.
    host: String,
    /// Порт от 1 до 65535.
    port: u16,
    /// Схема, с которой адрес записывается.
    scheme: Scheme,
}

impl Address {
    /// Читает адрес из текста. Пробелы и `;` по краям отбрасываются.
    ///
    /// Адрес без схемы читается как открытый текст, а порт 443 без схемы означает TLS. Явная
    /// схема сильнее этого правила: `http://host:443` остаётся открытым текстом.
    ///
    /// # Ошибки
    ///
    /// Возвращает [`AddressError::Empty`] для пустой строки, [`AddressError::InvalidHost`] для
    /// испорченного хоста и [`AddressError::InvalidPort`] для испорченного порта.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let line = text
            .trim_matches(|c: char| c.is_whitespace() || c == ';')
            .to_ascii_lowercase();
        if line.is_empty() {
            return Err(AddressError::Empty);
        }

        let (scheme, default_port, authority) = strip_scheme(&line);
        let (host, port) = split_authority(authority)?;
        validate_host(host)?;

        // Явная схема задаёт и режим соединения; без схемы порт 443 означает TLS.
        let (port, scheme) = match (scheme, read_port(port)?) {
            (Scheme::Http, port) => (port.unwrap_or(default_port), Scheme::Http),
            (Scheme::Https, port) => (port.unwrap_or(default_port), Scheme::Https),
            (Scheme::None, Some(HTTPS_PORT)) => (HTTPS_PORT, Scheme::Https),
            (Scheme::None, Some(port)) => (port, Scheme::None),
            (Scheme::None, None) => (GRPC_PORT, Scheme::None),
        };
        Ok(Self {
            host: host.to_owned(),
            port,
            scheme,
        })
    }

    /// Читает список адресов, разделённых `;`. Пустые элементы пропускаются.
    ///
    /// # Ошибки
    ///
    /// Возвращает ошибку первого адреса, который не читается.
    pub fn parse_list(text: &str) -> Result<Vec<Self>, AddressError> {
        text.split(';')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(Self::parse)
            .collect()
    }

    /// Хост в нижнем регистре; адрес IPv6 — в квадратных скобках.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Порт от 1 до 65535.
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Схема, с которой адрес записывается.
    pub const fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Режим соединения: `true` — TLS.
    pub const fn is_tls(&self) -> bool {
        matches!(self.scheme, Scheme::Https)
    }

    /// Адрес со схемой соединения: `http://host:4200` или `https://host:443`.
    pub fn uri(&self) -> String {
        let scheme = if self.is_tls() { "https" } else { "http" };
        format!("{scheme}://{}:{}", self.host, self.port)
    }
}

impl FromStr for Address {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// Записывает адрес так, как он был прочитан: со своей схемой или без неё.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.scheme {
            Scheme::None => write!(f, "{}:{}", self.host, self.port),
            Scheme::Http => write!(f, "http://{}:{}", self.host, self.port),
            Scheme::Https => write!(f, "https://{}:{}", self.host, self.port),
        }
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({self})")
    }
}

impl PartialEq for Address {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host && self.port == other.port && self.is_tls() == other.is_tls()
    }
}

impl Eq for Address {}

impl Hash for Address {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.host.hash(state);
        self.port.hash(state);
        self.is_tls().hash(state);
    }
}

impl PartialOrd for Address {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Address {
    fn cmp(&self, other: &Self) -> Ordering {
        self.host
            .cmp(&other.host)
            .then(self.port.cmp(&other.port))
            .then(self.is_tls().cmp(&other.is_tls()))
    }
}

/// Отделяет схему и её порт по умолчанию. `grpc` и `grpcs` отличаются от `http` и `https`
/// только портом.
fn strip_scheme(line: &str) -> (Scheme, u16, &str) {
    let schemes = [
        ("https://", Scheme::Https, HTTPS_PORT),
        ("http://", Scheme::Http, HTTP_PORT),
        ("grpcs://", Scheme::Https, HTTPS_PORT),
        ("grpc://", Scheme::Http, GRPC_PORT),
    ];
    for (prefix, scheme, port) in schemes {
        if let Some(authority) = line.strip_prefix(prefix) {
            return (scheme, port, authority);
        }
    }
    (Scheme::None, 0, line)
}

/// Разделяет хост и порт. Двоеточия внутри скобок адреса IPv6 разделителями не считаются.
fn split_authority(authority: &str) -> Result<(&str, Option<&str>), AddressError> {
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| AddressError::InvalidHost(authority.to_owned()))?;
        let host = &authority[..end + 2];
        let tail = &rest[end + 1..];
        return match tail {
            "" => Ok((host, None)),
            tail => match tail.strip_prefix(':') {
                Some(port) => Ok((host, Some(port))),
                None => Err(AddressError::InvalidHost(authority.to_owned())),
            },
        };
    }
    Ok(match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    })
}

/// Проверяет хост: имя из допустимых символов или адрес IPv6 в скобках.
fn validate_host(host: &str) -> Result<(), AddressError> {
    let valid = match host.strip_prefix('[') {
        Some(bracketed) => match bracketed.strip_suffix(']') {
            Some(address) => !address.contains('%') && address.parse::<Ipv6Addr>().is_ok(),
            None => false,
        },
        None => {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        }
    };
    if valid {
        Ok(())
    } else {
        Err(AddressError::InvalidHost(host.to_owned()))
    }
}

/// Читает порт из одних цифр в диапазоне от 1 до 65535; `None` — порт не записан.
fn read_port(port: Option<&str>) -> Result<Option<u16>, AddressError> {
    let Some(port) = port else {
        return Ok(None);
    };
    let digits = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    match (digits, port.parse::<u16>()) {
        (true, Ok(port)) if port != 0 => Ok(Some(port)),
        _ => Err(AddressError::InvalidPort(port.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;
    use std::collections::HashSet;

    use super::{Address, AddressError, Scheme};

    /// Читает адрес или сообщает ошибку чтения.
    fn parse(text: &str) -> Address {
        Address::parse(text).expect(text)
    }

    #[test]
    fn reads_scheme_host_port_and_mode() {
        let cases = [
            ("host", "host", 4200, false, Scheme::None),
            ("host:5005", "host", 5005, false, Scheme::None),
            ("host:443", "host", 443, true, Scheme::Https),
            ("http://host", "host", 80, false, Scheme::Http),
            ("http://host:5005", "host", 5005, false, Scheme::Http),
            ("https://host", "host", 443, true, Scheme::Https),
            ("https://host:8443", "host", 8443, true, Scheme::Https),
            ("grpc://host", "host", 4200, false, Scheme::Http),
            ("grpcs://host", "host", 443, true, Scheme::Https),
            ("grpc://host:4300", "host", 4300, false, Scheme::Http),
            ("host:65535", "host", 65535, false, Scheme::None),
        ];
        for (text, host, port, tls, scheme) in cases {
            let address = parse(text);
            assert_eq!(address.host(), host, "host of {text:?}");
            assert_eq!(address.port(), port, "port of {text:?}");
            assert_eq!(address.is_tls(), tls, "mode of {text:?}");
            assert_eq!(address.scheme(), scheme, "scheme of {text:?}");
        }
    }

    #[test]
    fn explicit_scheme_beats_port_heuristic() {
        let address = parse("http://host:443");
        assert!(!address.is_tls());
        assert_eq!(address.port(), 443);

        let address = parse("grpcs://host:80");
        assert!(address.is_tls());
        assert_eq!(address.port(), 80);
    }

    #[test]
    fn port_443_without_scheme_is_read_as_tls() {
        let address = parse("host:443");
        assert!(address.is_tls());
        assert_eq!(address.scheme(), Scheme::Https);
        assert_eq!(address.to_string(), "https://host:443");
    }

    #[test]
    fn builds_uri_from_effective_mode() {
        assert_eq!(parse("grpcs://host").uri(), "https://host:443");
        assert_eq!(parse("grpc://host").uri(), "http://host:4200");
        assert_eq!(parse("host:5005").uri(), "http://host:5005");
        assert_eq!(parse("host:443").uri(), "https://host:443");
        assert_eq!(parse("http://[::1]:8080").uri(), "http://[::1]:8080");
    }

    #[test]
    fn equality_ignores_writing_but_not_mode() {
        let secured = parse("https://host:443");
        let plain = parse("http://host:443");
        let same_secured = parse("grpcs://host:443");
        assert_ne!(secured, plain);
        assert_ne!(secured.cmp(&plain), Ordering::Equal);
        assert_eq!(secured, same_secured);
        assert_eq!(secured.cmp(&same_secured), Ordering::Equal);

        let addresses: HashSet<Address> = [secured].into_iter().collect();
        assert!(addresses.contains(&same_secured));

        assert_eq!(parse("host:4200"), parse("http://host:4200"));
        assert_eq!(parse("host"), parse("grpc://host"));
        assert_eq!(parse("host:443"), parse("https://host:443"));
        assert_ne!(parse("host"), parse("host:4201"));
    }

    #[test]
    fn orders_by_host_then_port_then_mode() {
        let mut addresses = [
            parse("b:4200"),
            parse("https://a:4200"),
            parse("a:4200"),
            parse("a:80"),
        ];
        addresses.sort();
        let written: Vec<String> = addresses.iter().map(ToString::to_string).collect();
        assert_eq!(written, ["a:80", "a:4200", "https://a:4200", "b:4200"]);
    }

    #[test]
    fn writes_its_own_writing() {
        let cases = [
            ("host:4200", "host:4200"),
            ("host:443", "https://host:443"),
            ("http://host:80", "http://host:80"),
            ("http://host:443", "http://host:443"),
            ("https://host:443", "https://host:443"),
            ("grpc://host", "http://host:4200"),
            ("grpcs://host", "https://host:443"),
            ("grpc://host:4300", "http://host:4300"),
            ("[::1]:4200", "[::1]:4200"),
            ("https://[::1]:8443", "https://[::1]:8443"),
        ];
        for (text, written) in cases {
            let address = parse(text);
            assert_eq!(address.to_string(), written, "write {text:?}");
            assert_eq!(
                text.parse::<Address>().as_ref(),
                Ok(&address),
                "read back {text:?}"
            );
        }
    }

    #[test]
    fn trims_spaces_and_semicolons_and_lowercases_text() {
        for text in [
            "  host:4200  ",
            "host:4200;",
            ";host:4200",
            "host;",
            "\thost:4200\n",
        ] {
            assert_eq!(parse(text), parse("host:4200"), "read {text:?}");
        }
        assert_eq!(parse("HOST:4200").host(), "host");
        assert_eq!(parse("Https://Host.Example.COM").host(), "host.example.com");
        assert_eq!(parse("HTTPS://host:80").to_string(), "https://host:80");
        assert_eq!(parse("host:04200").port(), 4200);
    }

    #[test]
    fn reads_ipv6_address_in_brackets() {
        let cases = [
            ("[::1]:4200", "[::1]", 4200, false),
            ("[::1]", "[::1]", 4200, false),
            ("[2001:db8::1]", "[2001:db8::1]", 4200, false),
            ("http://[::1]:8080", "[::1]", 8080, false),
            ("grpc://[2001:db8::1]", "[2001:db8::1]", 4200, false),
            ("https://[2001:DB8::1]:443", "[2001:db8::1]", 443, true),
            ("grpcs://[::1]", "[::1]", 443, true),
            ("[::1]:443", "[::1]", 443, true),
            ("[::ffff:127.0.0.1]:4200", "[::ffff:127.0.0.1]", 4200, false),
        ];
        for (text, host, port, tls) in cases {
            let address = parse(text);
            assert_eq!(address.host(), host, "host of {text:?}");
            assert_eq!(address.port(), port, "port of {text:?}");
            assert_eq!(address.is_tls(), tls, "mode of {text:?}");
        }
        assert_eq!(
            parse("[2001:db8::1]:4200").to_string(),
            "[2001:db8::1]:4200"
        );
    }

    #[test]
    fn rejects_ipv6_without_brackets_or_malformed() {
        let cases = [
            ("::1", ""),
            ("::1:4200", ""),
            ("::1]", ""),
            ("[::1", "[::1"),
            ("[::1]x", "[::1]x"),
            ("[::1] :80", "[::1] :80"),
            ("[::1]]", "[::1]]"),
            ("[zz::1]", "[zz::1]"),
            ("[]", "[]"),
            ("[fe80::1%eth0]:80", "[fe80::1%eth0]"),
        ];
        for (text, host) in cases {
            assert_eq!(
                Address::parse(text),
                Err(AddressError::InvalidHost(host.to_owned())),
                "read {text:?}"
            );
        }
        for (text, port) in [("[::1]:4200:1", "4200:1"), ("[::1]:0", "0"), ("[::1]:", "")] {
            assert_eq!(
                Address::parse(text),
                Err(AddressError::InvalidPort(port.to_owned())),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_empty_line() {
        for text in ["", "   ", ";", " \t;", ";;"] {
            assert_eq!(
                Address::parse(text),
                Err(AddressError::Empty),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_malformed_host() {
        let cases = [
            ("http://", ""),
            ("https://", ""),
            (":4200", ""),
            ("host_1:4200", "host_1"),
            ("user@host:4200", "user@host"),
            ("мой-хост:4200", "мой-хост"),
        ];
        for (text, host) in cases {
            assert_eq!(
                Address::parse(text),
                Err(AddressError::InvalidHost(host.to_owned())),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn rejects_malformed_port() {
        let cases = [
            ("host:port", "port"),
            ("host:99999", "99999"),
            ("host:65536", "65536"),
            ("host:0", "0"),
            ("host:-1", "-1"),
            ("host:+5", "+5"),
            ("host: 5", " 5"),
            ("host:", ""),
            ("host:4200/path", "4200/path"),
            ("host:4200?x", "4200?x"),
            ("host:1:2", "1:2"),
            ("httpx://host", "//host"),
            ("host:٤٢", "٤٢"),
            ("http://host:0", "0"),
        ];
        for (text, port) in cases {
            assert_eq!(
                Address::parse(text),
                Err(AddressError::InvalidPort(port.to_owned())),
                "read {text:?}"
            );
        }
    }

    #[test]
    fn reads_list_separated_by_semicolon() {
        let lists = [
            ("a;b", vec!["a:4200", "b:4200"]),
            ("a;b;", vec!["a:4200", "b:4200"]),
            ("a;;b", vec!["a:4200", "b:4200"]),
            (" a ; b ", vec!["a:4200", "b:4200"]),
            ("http://a:80;b:443", vec!["http://a:80", "https://b:443"]),
            ("a;;", vec!["a:4200"]),
            ("", vec![]),
            (";", vec![]),
            (" ; ", vec![]),
        ];
        for (text, expected) in lists {
            let written: Vec<String> = Address::parse_list(text)
                .expect(text)
                .iter()
                .map(ToString::to_string)
                .collect();
            assert_eq!(written, expected, "read {text:?}");
        }
    }

    #[test]
    fn fails_list_on_first_bad_address() {
        assert_eq!(
            Address::parse_list("a;b:bad"),
            Err(AddressError::InvalidPort("bad".to_owned()))
        );
        assert_eq!(
            Address::parse_list("a;b_1"),
            Err(AddressError::InvalidHost("b_1".to_owned()))
        );
    }
}
