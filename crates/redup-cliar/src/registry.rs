//! Каталог команд приложения и вызов команды по имени.

use crate::command_entry::CommandEntry;
use crate::command_info::CommandInfo;
use crate::context::Context;
use crate::error::{Error, Result};

/// Каталог зарегистрированных команд.
///
/// Каталог строится приложением один раз и доступен контексту: так команда MCP вызывает другие
/// команды через тот же разбор аргументов, что и терминал.
pub(crate) struct Registry {
    root: clap::Command,
    entries: Vec<CommandEntry>,
}

impl Registry {
    /// Собрать каталог из корневой команды и записей.
    pub(crate) fn new(root: clap::Command, entries: Vec<CommandEntry>) -> Self {
        Self { root, entries }
    }

    /// Описания команд.
    pub(crate) fn commands(&self) -> impl Iterator<Item = &CommandInfo> {
        self.entries.iter().map(|entry| &entry.info)
    }

    /// Запись команды по имени.
    pub(crate) fn entry(&self, name: &str) -> Option<&CommandEntry> {
        self.entries.iter().find(|entry| entry.info.name == name)
    }

    /// Выполнить команду, разобрав заданные аргументы.
    ///
    /// # Ошибки
    ///
    /// Неизвестная команда, ошибка разбора или ошибка выполнения.
    pub(crate) async fn dispatch(
        &self,
        name: &str,
        args: &[String],
        context: Context,
    ) -> Result<()> {
        let Some(entry) = self.entries.iter().find(|entry| entry.info.name == name) else {
            return Err(Error::user(format!("unknown command '{name}'")));
        };
        let mut argv = Vec::with_capacity(args.len() + 2);
        argv.push(self.root.get_name().to_owned());
        argv.push(name.to_owned());
        argv.extend(args.iter().cloned());
        let matches = self
            .root
            .clone()
            .try_get_matches_from(argv)
            .map_err(|error| Error::user(error.to_string()))?;
        let Some((_, leaf)) = matches.subcommand() else {
            return Err(Error::user(format!("command '{name}' was not recognized")));
        };
        (entry.run)(leaf.clone(), context).await
    }
}
