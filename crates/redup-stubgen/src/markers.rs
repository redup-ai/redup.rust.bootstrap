//! Маркеры в комментариях proto: разбор, известные имена и поиск опечаток.

/// Длина кандидата в маркеры: короче — не тег, длиннее — не маркер платформы.
const MIN_TAG: usize = 3;
/// Верхняя граница кандидата.
const MAX_TAG: usize = 32;

/// Известный маркер.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Marker {
    /// Поле `string` или `StringValue` — идентификатор.
    Guid,
    /// Поле `bytes` или `string` — отпечаток в 128 бит.
    Hash128,
    /// Перечисление — битовая маска.
    Flag,
    /// Сообщение не сжимается.
    Dense,
    /// Метод опубликован как инструмент MCP; значение — имя инструмента.
    Mcp(Option<String>),
    /// Метод вызывается без аутентификации.
    Anonymous,
    /// Токен необязателен.
    OptionalAuth,
    /// Нужна свежая повторная аутентификация.
    StepUp,
}

impl Marker {
    /// Имя маркера в контракте.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Guid => "guid",
            Self::Hash128 => "hash128",
            Self::Flag => "flag",
            Self::Dense => "dense",
            Self::Mcp(_) => "mcp",
            Self::Anonymous => "anonymous",
            Self::OptionalAuth => "optional-auth",
            Self::StepUp => "step-up",
        }
    }

    /// Маркер относится к аутентификации.
    pub(crate) fn is_auth(&self) -> bool {
        matches!(self, Self::Anonymous | Self::OptionalAuth | Self::StepUp)
    }
}

/// Имена известных маркеров.
const KNOWN: [&str; 8] = [
    "guid",
    "hash128",
    "flag",
    "dense",
    "mcp",
    "anonymous",
    "optional-auth",
    "step-up",
];

/// Тег — известный маркер: его надо убрать из документации кода.
pub(crate) fn is_known_tag(tag: &str) -> bool {
    let name = tag
        .split_once(':')
        .map(|(name, _)| name)
        .unwrap_or(tag)
        .to_ascii_lowercase();
    KNOWN.contains(&name.as_str())
}

/// Текст комментария без известных маркеров: ими не описывают инструмент.
pub(crate) fn strip_known_tags(comment: &str) -> String {
    let mut text = String::with_capacity(comment.len());
    let mut rest = comment;
    while let Some(start) = rest.find('[') {
        let (before, after) = rest.split_at(start);
        text.push_str(before);
        let tail = &after[1..];
        match tail.find(']') {
            Some(end) if is_known_tag(&tail[..end]) => {
                rest = &tail[end + 1..];
                rest = rest.strip_prefix(' ').unwrap_or(rest);
            }
            _ => {
                text.push('[');
                rest = tail;
            }
        }
    }
    text.push_str(rest);
    text.trim().to_owned()
}

/// Маркер, найденный в комментарии, и его место в тексте.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// Известный маркер.
    pub(crate) marker: Marker,
    /// Как маркер записан в комментарии вместе со скобками.
    pub(crate) text: String,
}

/// Неизвестный тег, похожий на маркер.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NearMiss {
    /// Как тег записан в комментарии вместе со скобками.
    pub(crate) text: String,
    /// Ближайший известный маркер.
    pub(crate) suggestion: &'static str,
}

/// Что найдено в комментарии.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Parsed {
    /// Известные маркеры в порядке записи; повтор маркера отбрасывается.
    pub(crate) markers: Vec<Found>,
    /// Теги, похожие на известные маркеры, но с опечаткой.
    pub(crate) near_misses: Vec<NearMiss>,
}

/// Разбирает комментарий: ведущий и хвостовой, хвостовой приоритетнее.
///
/// Маркер, записанный дважды, учитывается один раз; при разных значениях `[mcp:…]` побеждает
/// хвостовой комментарий.
pub(crate) fn parse(leading: &str, trailing: &str) -> Parsed {
    let mut parsed = Parsed::default();
    for comment in [trailing, leading] {
        for tag in tags(comment) {
            match classify(&tag) {
                Classified::Known(marker) => {
                    if !parsed
                        .markers
                        .iter()
                        .any(|found| found.marker.name() == marker.name())
                    {
                        parsed.markers.push(Found {
                            marker,
                            text: format!("[{tag}]"),
                        });
                    }
                }
                Classified::NearMiss(suggestion) => {
                    if !parsed
                        .near_misses
                        .iter()
                        .any(|near| near.text == format!("[{tag}]"))
                    {
                        parsed.near_misses.push(NearMiss {
                            text: format!("[{tag}]"),
                            suggestion,
                        });
                    }
                }
                Classified::Unknown => {}
            }
        }
    }
    parsed
}

/// Тег внутри комментария, пригодный на роль маркера.
fn tags(comment: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = comment;
    while let Some(start) = rest.find('[') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find(']') else {
            break;
        };
        let tag = &rest[..end];
        if is_candidate(tag) {
            tags.push(tag.to_owned());
        }
        rest = &rest[end + 1..];
    }
    tags
}

/// Тег может быть маркером: длина, буквы, цифры, `_` и `-`; у `mcp` — ещё имя после `:`.
fn is_candidate(tag: &str) -> bool {
    let Some((name, argument)) = tag.split_once(':') else {
        return is_tag_name(tag);
    };
    if !is_tag_name(name) {
        return false;
    }
    !argument.is_empty()
        && argument.len() <= MAX_TAG
        && argument
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// Имя тега: 3–32 символа, начинается с буквы.
fn is_tag_name(name: &str) -> bool {
    (MIN_TAG..=MAX_TAG).contains(&name.len())
        && name
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// К чему относится тег.
enum Classified {
    /// Известный маркер.
    Known(Marker),
    /// Похож на известный, но с опечаткой.
    NearMiss(&'static str),
    /// Не маркер.
    Unknown,
}

/// Разбирает тег без скобок.
fn classify(tag: &str) -> Classified {
    let (name, argument) = match tag.split_once(':') {
        Some((name, argument)) => (name, Some(argument)),
        None => (tag, None),
    };
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "guid" if argument.is_none() => Classified::Known(Marker::Guid),
        "hash128" if argument.is_none() => Classified::Known(Marker::Hash128),
        "flag" if argument.is_none() => Classified::Known(Marker::Flag),
        "dense" if argument.is_none() => Classified::Known(Marker::Dense),
        "mcp" => Classified::Known(Marker::Mcp(argument.map(str::to_owned))),
        "anonymous" if argument.is_none() => Classified::Known(Marker::Anonymous),
        "optional-auth" if argument.is_none() => Classified::Known(Marker::OptionalAuth),
        "step-up" if argument.is_none() => Classified::Known(Marker::StepUp),
        _ => {
            let threshold = if lower.len() <= 5 { 1 } else { 2 };
            for known in KNOWN {
                if distance(&lower, known) <= threshold {
                    return Classified::NearMiss(known);
                }
            }
            Classified::Unknown
        }
    }
}

/// Расстояние Дамерау–Левенштейна (оптимальное выравнивание строк): соседние перестановки
/// считаются одной правкой.
fn distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let mut table = vec![vec![0_usize; right.len() + 1]; left.len() + 1];
    for (row, line) in table.iter_mut().enumerate() {
        line[0] = row;
    }
    for (column, cell) in table[0].iter_mut().enumerate() {
        *cell = column;
    }
    for row in 1..=left.len() {
        for column in 1..=right.len() {
            let cost = usize::from(left[row - 1] != right[column - 1]);
            table[row][column] = (table[row - 1][column] + 1)
                .min(table[row][column - 1] + 1)
                .min(table[row - 1][column - 1] + cost);
            if row > 1
                && column > 1
                && left[row - 1] == right[column - 2]
                && left[row - 2] == right[column - 1]
            {
                table[row][column] = table[row][column].min(table[row - 2][column - 2] + 1);
            }
        }
    }
    table[left.len()][right.len()]
}

#[cfg(test)]
mod tests {
    use super::{Marker, Parsed, distance, parse};

    fn names(parsed: &Parsed) -> Vec<&'static str> {
        parsed
            .markers
            .iter()
            .map(|found| found.marker.name())
            .collect()
    }

    #[test]
    fn reads_known_markers_ignoring_case() {
        let parsed = parse("Идентификатор. [GUID]", "");
        assert_eq!(
            parsed.markers,
            [super::Found {
                marker: Marker::Guid,
                text: "[GUID]".to_owned()
            }]
        );
    }

    #[test]
    fn reads_mcp_tool_name() {
        let parsed = parse("[mcp:find_document] Вернуть документ.", "");
        assert_eq!(
            parsed.markers[0].marker,
            Marker::Mcp(Some("find_document".to_owned()))
        );
    }

    #[test]
    fn trailing_comment_wins_over_leading() {
        let parsed = parse("[mcp:first]", "[mcp:second]");
        assert_eq!(
            parsed.markers[0].marker,
            Marker::Mcp(Some("second".to_owned()))
        );
    }

    #[test]
    fn repeats_of_a_marker_are_ignored() {
        let parsed = parse("[guid] [guid]", "");
        assert_eq!(names(&parsed), ["guid"]);
    }

    #[test]
    fn reports_near_miss_with_suggestion() {
        let parsed = parse("[guidd]", "");
        assert_eq!(parsed.near_misses.len(), 1);
        assert_eq!(parsed.near_misses[0].suggestion, "guid");
    }

    #[test]
    fn ignores_ordinary_brackets() {
        let parsed = parse("Поле [1, 2] и [см. раздел].", "");
        assert!(parsed.markers.is_empty());
        assert!(parsed.near_misses.is_empty());
    }

    #[test]
    fn known_marker_with_argument_is_a_near_miss() {
        let parsed = parse("[guid:value]", "");
        assert!(parsed.markers.is_empty());
        assert_eq!(parsed.near_misses.len(), 1);
    }

    #[test]
    fn distance_counts_transposition_as_one_edit() {
        assert_eq!(distance("guid", "gudi"), 1);
        assert_eq!(distance("guid", "gud"), 1);
        assert_eq!(distance("anonymous", "anonimous"), 1);
    }
}
