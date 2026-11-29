//! Модуль без настроек.

use redup_config::Config;

/// Секция без полей: у модуля нет настроек. Секция не читается, модуль считается заданным.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Config)]
pub struct NoSettings {}
