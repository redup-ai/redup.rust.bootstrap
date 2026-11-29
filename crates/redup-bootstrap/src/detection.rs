//! Способ узнать о нехватке памяти.

use redup_config::Config;

/// Откуда служба узнаёт о нехватке памяти, которую не исправить.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Config)]
pub(crate) enum Detection {
    /// Только по явному отчёту модуля.
    #[default]
    Manual,
    /// Ещё и по ошибке исчерпания ресурса на границе запроса.
    Boundary,
}
