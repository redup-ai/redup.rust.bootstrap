//! Глобальные опции утилиты: журнал и статус-футер.
//!
//! Опции разбираются на любом уровне командной строки: до имени команды и после него. Порядок
//! задания уровня журнала учитывается: побеждает последний из `-T…-F` и `--log-level`.

use clap::{ArgAction, ArgMatches};

use crate::logging::{Level, LogConfig};

/// Значения глобальных опций после разбора.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlobalValues {
    /// Настройки журнала.
    pub(crate) logging: LogConfig,
    /// Принудительное включение (`true`) или выключение (`false`) футера; `None` — автоопределение.
    pub(crate) status: Option<bool>,
}

/// Глобальные опции командной строки.
#[derive(Debug, Default, clap::Args)]
pub(crate) struct GlobalArgs {
    /// Add process time column, seconds.
    #[arg(short = 'p', long = "add-process-time", global = true, action = ArgAction::SetTrue)]
    pub(crate) add_process_time: bool,
    /// Add world time column.
    #[arg(short = 't', long = "add-time", global = true, action = ArgAction::SetTrue)]
    pub(crate) add_time: bool,
    /// Add level column.
    #[arg(short = 'l', long = "add-level", global = true, action = ArgAction::SetTrue)]
    pub(crate) add_level: bool,
    /// Add logger column.
    #[arg(short = 'g', long = "add-logger", global = true, action = ArgAction::SetTrue)]
    pub(crate) add_logger: bool,
    /// Disable color.
    #[arg(long = "monochrome", global = true, action = ArgAction::SetTrue)]
    pub(crate) monochrome: bool,
    /// Enable the status footer.
    #[arg(long = "status", global = true, action = ArgAction::SetTrue)]
    pub(crate) status: bool,
    /// Disable the status footer.
    #[arg(long = "no-status", global = true, action = ArgAction::SetTrue)]
    pub(crate) no_status: bool,
    /// Global min log level: trace, debug, info, warn, error, fatal, off.
    #[arg(
        long = "log-level",
        global = true,
        value_name = "LEVEL",
        value_parser = parse_level
    )]
    pub(crate) log_level: Option<Level>,
    /// Log level `trace`.
    #[arg(short = 'T', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_trace: bool,
    /// Log level `debug`.
    #[arg(short = 'D', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_debug: bool,
    /// Log level `info`.
    #[arg(short = 'I', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_info: bool,
    /// Log level `warn`.
    #[arg(short = 'W', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_warn: bool,
    /// Log level `error`.
    #[arg(short = 'E', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_error: bool,
    /// Log level `fatal`.
    #[arg(short = 'F', global = true, action = ArgAction::SetTrue)]
    pub(crate) level_fatal: bool,
}

impl GlobalArgs {
    /// Собрать значения опций из разбора корневой команды и подкоманды.
    pub(crate) fn resolve(root: &ArgMatches, leaf: &ArgMatches) -> GlobalValues {
        let level = resolve_level(root, leaf);
        let status = resolve_status(root, leaf);
        let monochrome = flag(root, leaf, "monochrome");
        GlobalValues {
            logging: LogConfig {
                level,
                process_time: flag(root, leaf, "add_process_time"),
                time: flag(root, leaf, "add_time"),
                level_column: flag(root, leaf, "add_level"),
                logger: flag(root, leaf, "add_logger"),
                monochrome,
            },
            status,
        }
    }
}

/// Разобрать уровень журнала указанием `--log-level`.
fn parse_level(text: &str) -> Result<Level, String> {
    text.parse()
}

/// Значение флага на любом уровне разбора.
fn flag(root: &ArgMatches, leaf: &ArgMatches, id: &str) -> bool {
    leaf.get_flag(id) || root.get_flag(id)
}

/// Позиция последнего задания аргумента в командной строке.
///
/// Значения по умолчанию (в том числе `false` у флагов) тоже имеют индекс, поэтому источник
/// значения проверяется отдельно.
fn last_index(matches: &ArgMatches, id: &str) -> Option<usize> {
    if matches.value_source(id) != Some(clap::parser::ValueSource::CommandLine) {
        return None;
    }
    matches.indices_of(id).and_then(|indices| indices.max())
}

/// Задан ли аргумент хотя бы раз.
fn present(matches: &ArgMatches, id: &str) -> bool {
    last_index(matches, id).is_some()
}

/// Уровни, задаваемые короткими флагами.
const LEVEL_FLAGS: [(&str, Level); 6] = [
    ("level_trace", Level::Trace),
    ("level_debug", Level::Debug),
    ("level_info", Level::Info),
    ("level_warn", Level::Warn),
    ("level_error", Level::Error),
    ("level_fatal", Level::Fatal),
];

/// Уровень по последнему заданию среди `-T…-F` и `--log-level`.
fn resolve_level(root: &ArgMatches, leaf: &ArgMatches) -> Level {
    let leaf_has_flags =
        LEVEL_FLAGS.iter().any(|(id, _)| present(leaf, id)) || present(leaf, "log_level");
    let source = if leaf_has_flags { leaf } else { root };
    let mut best: Option<(usize, Level)> = None;
    for (id, level) in LEVEL_FLAGS {
        if let Some(position) = last_index(source, id)
            && best.is_none_or(|(current, _)| position >= current)
        {
            best = Some((position, level));
        }
    }
    if let Some(position) = last_index(source, "log_level") {
        let level = source
            .get_one::<Level>("log_level")
            .copied()
            .unwrap_or(Level::Info);
        if best.is_none_or(|(current, _)| position >= current) {
            best = Some((position, level));
        }
    }
    best.map_or(Level::Info, |(_, level)| level)
}

/// Включение футера по паре `--status`/`--no-status`: побеждает последний.
fn resolve_status(root: &ArgMatches, leaf: &ArgMatches) -> Option<bool> {
    let leaf_has_flags = present(leaf, "status") || present(leaf, "no_status");
    let source = if leaf_has_flags { leaf } else { root };
    match (
        last_index(source, "status"),
        last_index(source, "no_status"),
    ) {
        (Some(on), Some(off)) => Some(on > off),
        (Some(_), None) => Some(true),
        (None, Some(_)) => Some(false),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use clap::Args as _;
    use clap::Command;

    use super::{GlobalArgs, Level};

    fn parse(arguments: &[&str]) -> (clap::ArgMatches, clap::ArgMatches) {
        let command =
            GlobalArgs::augment_args(Command::new("tool")).subcommand(Command::new("ping"));
        let matches = command
            .try_get_matches_from(std::iter::once("tool").chain(arguments.iter().copied()))
            .expect("arguments are valid");
        let leaf = match matches.subcommand() {
            Some((_, leaf)) => leaf.clone(),
            None => unreachable!("subcommand is required in this test"),
        };
        (matches, leaf)
    }

    #[test]
    fn last_level_flag_wins() {
        let (root, leaf) = parse(&["-DT", "ping"]);
        assert_eq!(
            GlobalArgs::resolve(&root, &leaf).logging.level,
            Level::Trace
        );
    }

    #[test]
    fn log_level_after_flags_wins() {
        let (root, leaf) = parse(&["-T", "--log-level", "error", "ping"]);
        assert_eq!(
            GlobalArgs::resolve(&root, &leaf).logging.level,
            Level::Error
        );
    }

    #[test]
    fn status_pair_uses_last_occurrence() {
        let (root, leaf) = parse(&["--status", "--no-status", "ping"]);
        assert_eq!(GlobalArgs::resolve(&root, &leaf).status, Some(false));
    }
}
