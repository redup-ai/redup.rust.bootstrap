//! Значения аргументов командной строки: чтение и запись.
//!
//! Элементарные значения — числа с суффиксами, длительности, адреса, моменты времени и
//! отпечатки — читаются грамматикой [`redup_primitives`]. Обёртки — перечисления, `Option`,
//! списки и словари — задают состав: список разделяется запятыми, словарь — парами
//! `ключ=значение`; значения с пробелом или запятой обрамляются кавычками.

mod cli_value;
mod list;
mod map;
mod quoting;

pub use cli_value::CliValue;
pub use list::{format_list, parse_list};
pub use map::{format_map, parse_map};
pub use quoting::{dequote, enquote, find_unquoted, split_unquoted};
