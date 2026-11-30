//! Шаблон доверенного издателя: точный адрес или `*` в последнем сегменте пути.

use reqwest::Url;

/// Шаблон доверенного издателя токенов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IssuerPattern {
    pattern: String,
    kind: Kind,
}

/// Разобранная форма шаблона.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Точный адрес издателя: сравнение строкой.
    Exact,
    /// Шаблон: `*` заменяет непустой последний сегмент пути.
    Wildcard { prefix: String, suffix: String },
}

impl IssuerPattern {
    /// Разобрать шаблон. `*` допустим один и только в последнем сегменте пути; схема и хост
    /// обязаны быть заданы явно.
    ///
    /// # Ошибки
    ///
    /// Текст не является абсолютным http(s)-адресом или нарушает правила `*`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("the trusted issuer must not be empty".to_owned());
        }
        let Some(star) = text.find('*') else {
            let url = absolute_http(text)?;
            if url.host().is_none() {
                return Err(format!("the trusted issuer '{text}' has no host"));
            }
            return Ok(Self {
                pattern: text.to_owned(),
                kind: Kind::Exact,
            });
        };
        if text[star + 1..].contains('*') {
            return Err(format!(
                "the issuer pattern '{text}' has more than one '*'; a single wildcard is allowed"
            ));
        }
        if text[star + 1..].contains('/') {
            return Err(format!(
                "the issuer pattern '{text}' is invalid: '*' is allowed only in the last path segment"
            ));
        }
        let Some(scheme_end) = text.find("://") else {
            return Err(format!(
                "the issuer pattern '{text}' is not an absolute http(s) address"
            ));
        };
        let authority_end = text[scheme_end + 3..]
            .find('/')
            .map(|index| scheme_end + 3 + index);
        let Some(authority_end) = authority_end else {
            return Err(format!(
                "the issuer pattern '{text}' is invalid: '*' is allowed only in the path, \
                 scheme and host must be explicit"
            ));
        };
        if star < authority_end {
            return Err(format!(
                "the issuer pattern '{text}' is invalid: '*' is allowed only in the path, \
                 scheme and host must be explicit (e.g. https://idp.example/realms/tenant-*)"
            ));
        }
        let probe = text.replace('*', "x");
        let _ = absolute_http(&probe)?;
        Ok(Self {
            pattern: text.to_owned(),
            kind: Kind::Wildcard {
                prefix: text[..star].to_owned(),
                suffix: text[star + 1..].to_owned(),
            },
        })
    }

    /// Текст шаблона.
    pub(crate) fn as_str(&self) -> &str {
        &self.pattern
    }

    /// Есть ли в шаблоне `*`.
    pub(crate) fn is_wildcard(&self) -> bool {
        matches!(self.kind, Kind::Wildcard { .. })
    }

    /// Совпадает ли издатель с шаблоном.
    pub(crate) fn matches(&self, issuer: &str) -> bool {
        match &self.kind {
            Kind::Exact => issuer == self.pattern,
            Kind::Wildcard { prefix, suffix } => {
                if issuer.len() <= prefix.len() + suffix.len() {
                    return false;
                }
                if !issuer.starts_with(prefix) || !issuer.ends_with(suffix) {
                    return false;
                }
                // `*` заменяет ровно один непустой сегмент пути: `/`, `?`, `#` и пробелы
                // не должны оказаться в подставленном значении.
                issuer[prefix.len()..issuer.len() - suffix.len()]
                    .chars()
                    .all(|character| {
                        character != '/'
                            && character != '?'
                            && character != '#'
                            && !character.is_whitespace()
                    })
            }
        }
    }
}

/// Проверить абсолютный http(s)-адрес.
fn absolute_http(text: &str) -> Result<Url, String> {
    let url = Url::parse(text)
        .map_err(|error| format!("the trusted issuer '{text}' is not an absolute URL: {error}"))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(format!(
            "the trusted issuer '{text}' must use http or https"
        ));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::IssuerPattern;

    #[test]
    fn exact_issuers_match_byte_for_byte() {
        let pattern = IssuerPattern::parse("https://idp.example/realms/main").expect("a pattern");
        assert!(pattern.matches("https://idp.example/realms/main"));
        assert!(!pattern.matches("https://idp.example/realms/main/"));
        assert!(!pattern.matches("https://idp.example/realms/other"));
    }

    #[test]
    fn wildcard_is_the_last_segment() {
        let pattern =
            IssuerPattern::parse("https://idp.example/realms/tenant-*").expect("a pattern");
        assert!(pattern.is_wildcard());
        assert!(pattern.matches("https://idp.example/realms/tenant-a"));
        assert!(pattern.matches("https://idp.example/realms/tenant-8"));
        assert!(!pattern.matches("https://idp.example/realms/tenant-"));
        assert!(!pattern.matches("https://idp.example/realms/tenant-a/extra"));
        assert!(!pattern.matches("https://idp.example/realms/other"));
    }

    #[test]
    fn wildcard_does_not_cross_hosts() {
        let pattern = IssuerPattern::parse("https://idp.example/realms/main-*").expect("a pattern");
        assert!(!pattern.matches("https://evil.example/realms/main-x"));
    }

    #[test]
    fn malformed_patterns_are_rejected() {
        assert!(IssuerPattern::parse("").is_err());
        assert!(IssuerPattern::parse("idp.example/realms").is_err());
        assert!(IssuerPattern::parse("ftp://idp.example/realms/*").is_err());
        assert!(IssuerPattern::parse("https://*/realms").is_err());
        assert!(IssuerPattern::parse("https://idp.example/*/main").is_err());
        assert!(IssuerPattern::parse("https://idp.example/realms/*-x*").is_err());
    }
}
