//! Таблица HTTP-маршрутов и сопоставление пути запроса.

use std::collections::{BTreeSet, HashMap};

use percent_encoding::percent_decode_str;
use redup_bootstrap_grpc::HttpRoute;

use crate::error::BuildError;

/// Один сегмент шаблона пути.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    /// Литеральный сегмент.
    Literal(String),
    /// Параметр с необязательными литеральными началом и концом.
    Param {
        name: String,
        prefix: String,
        suffix: String,
    },
}

/// Разобранный шаблон пути.
#[derive(Debug, Clone)]
struct Template {
    source: String,
    segments: Vec<Segment>,
}

/// Маршрут с разобранным шаблоном.
#[derive(Debug, Clone)]
struct Entry {
    route: HttpRoute,
    template: Template,
    specificity: usize,
}

/// Таблица маршрутов транскодинга.
#[derive(Debug)]
pub(crate) struct RouteTable {
    entries: Vec<Entry>,
}

/// Результат сопоставления запроса с таблицей.
pub(crate) enum Match {
    /// Маршрут найден.
    Found {
        route: HttpRoute,
        params: Vec<(String, String)>,
    },
    /// Путь известен, метод — нет.
    MethodNotAllowed,
    /// Путь не найден.
    NotFound,
}

/// Перекрытие маршрута транскодинга с нативным путём REST.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Conflict {
    route: String,
    native: String,
}

impl Conflict {
    /// Шаблон транскодируемого маршрута.
    pub fn route(&self) -> &str {
        &self.route
    }

    /// Нативный путь, с которым он перекрывается.
    pub fn native(&self) -> &str {
        &self.native
    }
}

/// Найденный маршрут: точность, запись и значения параметров пути.
type Candidate = (usize, HttpRoute, Vec<(String, String)>);

impl RouteTable {
    /// Строит таблицу из маршрутов кодогенерации.
    pub(crate) fn build(routes: Vec<HttpRoute>) -> Result<Self, BuildError> {
        let mut entries = Vec::with_capacity(routes.len());
        let mut seen: HashMap<(String, String), ()> = HashMap::new();
        for route in routes {
            let template = Template::parse(route.template()).map_err(|message| {
                BuildError::new(format!(
                    "the route '{}' cannot be parsed: {message}",
                    route.template()
                ))
            })?;
            let key = (route.method().to_ascii_uppercase(), template.normalized());
            if seen.insert(key, ()).is_some() {
                return Err(BuildError::new(format!(
                    "the route '{} {}' is declared twice",
                    route.method(),
                    route.template()
                )));
            }
            let specificity = template.specificity();
            entries.push(Entry {
                route,
                template,
                specificity,
            });
        }
        for (position, left) in entries.iter().enumerate() {
            for right in &entries[position + 1..] {
                if left
                    .route
                    .method()
                    .eq_ignore_ascii_case(right.route.method())
                    && left.specificity == right.specificity
                    && left.template.overlaps(&right.template)
                {
                    return Err(BuildError::new(format!(
                        "the routes '{} {}' and '{} {}' are ambiguous",
                        left.route.method(),
                        left.template.source,
                        right.route.method(),
                        right.template.source
                    )));
                }
            }
        }
        Ok(Self { entries })
    }

    /// Ищет маршрут для метода и пути запроса.
    pub(crate) fn find(&self, method: &str, path: &str) -> Match {
        let path = trim_path(path);
        let segments: Vec<&str> = if path == "/" {
            Vec::new()
        } else {
            path.trim_start_matches('/').split('/').collect()
        };
        let mut best: Option<Candidate> = None;
        let mut method_mismatch = false;
        for entry in &self.entries {
            let Some(params) = entry.template.match_path(&segments) else {
                continue;
            };
            if !entry.route.method().eq_ignore_ascii_case(method) {
                method_mismatch = true;
                continue;
            }
            match &best {
                Some((specificity, route, _)) if *specificity >= entry.specificity => {
                    if *specificity == entry.specificity
                        && route.grpc_path() != entry.route.grpc_path()
                    {
                        // Два равных по точности маршрута на один запрос — ошибка сборки,
                        // но таблица могла быть собрана в обход проверки.
                        continue;
                    }
                }
                _ => {
                    best = Some((entry.specificity, entry.route, params));
                }
            }
        }
        match best {
            Some((_, route, params)) => Match::Found { route, params },
            None if method_mismatch => Match::MethodNotAllowed,
            None => Match::NotFound,
        }
    }

    /// Перекрытия маршрутов с нативными путями `native`.
    pub(crate) fn conflicts(&self, native: &[&str]) -> Vec<Conflict> {
        let mut found = BTreeSet::new();
        let natives: Vec<Template> = native
            .iter()
            .filter_map(|path| Template::parse(path).ok())
            .collect();
        for entry in &self.entries {
            for native in &natives {
                if entry.template.overlaps(native) {
                    found.insert(Conflict {
                        route: entry.template.source.clone(),
                        native: native.source.clone(),
                    });
                }
            }
        }
        found.into_iter().collect()
    }
}

impl Template {
    /// Разбирает шаблон пути.
    fn parse(source: &str) -> Result<Self, String> {
        let source = trim_path(source);
        if !source.starts_with('/') {
            return Err("it must start with '/'".to_owned());
        }
        let mut names = BTreeSet::new();
        let mut segments = Vec::new();
        if source != "/" {
            let raw_segments = split_segments(&source[1..])?;
            for raw in raw_segments {
                if raw.is_empty() {
                    return Err("it contains an empty segment".to_owned());
                }
                let open = raw.find('{');
                let close = raw.rfind('}');
                match (open, close) {
                    (None, None) => segments.push(Segment::Literal(raw.to_owned())),
                    (Some(open), Some(close)) if close > open => {
                        if raw[open + 1..close].contains('{')
                            || raw[open + 1..close].contains('}')
                            || raw[close + 1..].contains('{')
                        {
                            return Err("a segment has more than one parameter".to_owned());
                        }
                        let inner = &raw[open + 1..close];
                        if let Some((name, _pattern)) = inner.split_once('=') {
                            return Err(format!("the parameter '{{{name}=...}}' is not supported"));
                        }
                        if inner.is_empty() {
                            return Err("a parameter has an empty name".to_owned());
                        }
                        if inner.contains('*') {
                            return Err(
                                "wildcards in a path parameter are not supported".to_owned()
                            );
                        }
                        if !names.insert(inner.to_owned()) {
                            return Err(format!("the parameter '{inner}' is declared twice"));
                        }
                        segments.push(Segment::Param {
                            name: inner.to_owned(),
                            prefix: raw[..open].to_owned(),
                            suffix: raw[close + 1..].to_owned(),
                        });
                    }
                    _ => {
                        return Err(
                            "a parameter is not closed or closed without opening".to_owned()
                        );
                    }
                }
            }
        }
        Ok(Self {
            source: source.to_owned(),
            segments,
        })
    }

    /// Сопоставляет сегменты пути; возвращает значения параметров.
    fn match_path(&self, path: &[&str]) -> Option<Vec<(String, String)>> {
        if path.len() != self.segments.len() {
            return None;
        }
        let mut params = Vec::new();
        for (segment, value) in self.segments.iter().zip(path) {
            match segment {
                Segment::Literal(literal) => {
                    if !literal.eq_ignore_ascii_case(value) {
                        return None;
                    }
                }
                Segment::Param {
                    name,
                    prefix,
                    suffix,
                } => {
                    let value = value.strip_prefix(prefix)?;
                    let value = value.strip_suffix(suffix)?;
                    if value.is_empty() {
                        return None;
                    }
                    let decoded = percent_decode_str(value).decode_utf8_lossy().into_owned();
                    params.push((name.clone(), decoded));
                }
            }
        }
        Some(params)
    }

    /// Точность шаблона: литеральные сегменты и литеральные части параметров.
    fn specificity(&self) -> usize {
        self.segments
            .iter()
            .map(|segment| match segment {
                Segment::Literal(literal) => 1000 + literal.len(),
                Segment::Param { prefix, suffix, .. } => prefix.len() + suffix.len(),
            })
            .sum()
    }

    /// Шаблон для сравнения: без хвостового `/`, литералы в нижнем регистре.
    fn normalized(&self) -> String {
        let mut text = String::from("/");
        let parts: Vec<String> = self
            .segments
            .iter()
            .map(|segment| match segment {
                Segment::Literal(literal) => literal.to_ascii_lowercase(),
                Segment::Param {
                    name,
                    prefix,
                    suffix,
                } => format!("{{{name}}}{prefix}{suffix}"),
            })
            .collect();
        text.push_str(&parts.join("/"));
        text
    }

    /// Перекрываются ли два шаблона: параметр задевает любой сегмент на своей позиции.
    fn overlaps(&self, other: &Template) -> bool {
        if self.segments.len() != other.segments.len() {
            return false;
        }
        self.segments
            .iter()
            .zip(&other.segments)
            .all(|(left, right)| match (left, right) {
                (Segment::Literal(left), Segment::Literal(right)) => {
                    left.eq_ignore_ascii_case(right)
                }
                _ => true,
            })
    }
}

/// Делит шаблон на сегменты по `/` вне фигурных скобок.
fn split_segments(source: &str) -> Result<Vec<&str>, String> {
    let mut segments = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    for (index, character) in source.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return Err("a parameter is closed without opening".to_owned());
                }
            }
            '/' if depth == 0 => {
                segments.push(&source[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("a parameter is not closed".to_owned());
    }
    segments.push(&source[start..]);
    Ok(segments)
}

/// Убирает хвостовой `/`, кроме корня.
fn trim_path(path: &str) -> String {
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        "/".to_owned()
    } else {
        path.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;

    fn route(method: &'static str, template: &'static str, path: &'static str) -> HttpRoute {
        HttpRoute::new(method, template, path, "", "req", "res")
    }

    #[test]
    fn parameters_and_verbs_match() {
        let table = RouteTable::build(vec![
            route("GET", "/v1/items/{id}", "/p.S/Get"),
            route("GET", "/v1/items/{id}:describe", "/p.S/Describe"),
        ])
        .expect("table");
        let Match::Found { route, params } = table.find("GET", "/v1/items/42") else {
            panic!("not found");
        };
        assert_eq!(route.grpc_path(), "/p.S/Get");
        assert_eq!(params, vec![("id".to_owned(), "42".to_owned())]);
        let Match::Found { route, .. } = table.find("GET", "/v1/items/42:describe") else {
            panic!("not found");
        };
        assert_eq!(route.grpc_path(), "/p.S/Describe");
    }

    #[test]
    fn literal_wins_over_parameter() {
        let table = RouteTable::build(vec![
            route("GET", "/v1/items/{id}", "/p.S/Get"),
            route("GET", "/v1/items/special", "/p.S/Special"),
        ])
        .expect("table");
        let Match::Found { route, .. } = table.find("GET", "/v1/items/special") else {
            panic!("not found");
        };
        assert_eq!(route.grpc_path(), "/p.S/Special");
    }

    #[test]
    fn method_mismatch_is_reported() {
        let table = RouteTable::build(vec![route("POST", "/v1/items", "/p.S/Add")]).expect("table");
        assert!(matches!(
            table.find("GET", "/v1/items"),
            Match::MethodNotAllowed
        ));
        assert!(matches!(table.find("GET", "/v1/none"), Match::NotFound));
    }

    #[test]
    fn native_conflicts_follow_segments() {
        let table = RouteTable::build(vec![
            route("GET", "/v1/items/{id}", "/p.S/Get"),
            route("GET", "/v1/deep", "/p.S/Deep"),
        ])
        .expect("table");
        let conflicts = table.conflicts(&["/v1/items/current", "/v1", "/openapi/{name}.json"]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].route(), "/v1/items/{id}");
        assert_eq!(conflicts[0].native(), "/v1/items/current");
    }

    #[test]
    fn conflict_table_matches_the_prototype() {
        let table = RouteTable::build(vec![
            route("GET", "/api/v1/{id}", "/p.S/Param"),
            route("GET", "/metrics2", "/p.S/Metrics"),
        ])
        .expect("table");
        // Разная длина и литералы не перекрываются.
        assert!(
            table
                .conflicts(&["/api/v1", "/metrics", "/api/v1/deep/extra"])
                .is_empty()
        );
        // Параметр задевает любой сегмент; регистр и хвостовой `/` не важны.
        let conflicts =
            table.conflicts(&["/api/v1/deep", "/API/V1/value", "/api/v1/", "/api/v1/deep/"]);
        // `/api/v1/deep` и `/api/v1/deep/` — один и тот же путь, поэтому пар две.
        assert_eq!(conflicts.len(), 2, "{conflicts:?}");
        assert!(!table.conflicts(&["/api/v1/deep/"]).is_empty());
        assert!(
            conflicts
                .iter()
                .all(|conflict| conflict.route() == "/api/v1/{id}")
        );
    }

    #[test]
    fn ambiguous_routes_are_rejected() {
        let error = RouteTable::build(vec![
            route("GET", "/v1/items/{id}", "/p.S/First"),
            route("GET", "/v1/items/{name}", "/p.S/Second"),
        ])
        .expect_err("ambiguous");
        assert!(error.to_string().contains("ambiguous"), "{error}");
    }

    #[test]
    fn unsupported_pattern_is_rejected() {
        let error = RouteTable::build(vec![route("GET", "/v1/{name=projects/*}", "/p.S/Get")])
            .expect_err("unsupported");
        assert!(error.to_string().contains("not supported"), "{error}");
    }
}
