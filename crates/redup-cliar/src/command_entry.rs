//! Запись реестра: описание команды и её выполнение.

use crate::command_info::CommandInfo;
use crate::runner::Runner;

/// Команда, зарегистрированная в приложении.
pub(crate) struct CommandEntry {
    /// Описание для разбора и каталога.
    pub(crate) info: CommandInfo,
    /// Выполнение.
    pub(crate) run: Runner,
}
