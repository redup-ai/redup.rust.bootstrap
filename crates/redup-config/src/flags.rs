//! Флаговые значения: множество именованных битов, которое читается и пишется перечнем имён
//! через запятую — `groupMap,docMeta`.
//!
//! Тип флагов строит макрос `bitflags` одноимённого крейта, а связь с конфигурацией даёт макрос
//! [`flags!`]: он реализует [`Node`] для готового типа.
//!
//! ```
//! use bitflags::bitflags;
//! use redup_config::{Config, Source, flags, load};
//!
//! bitflags! {
//!     /// Слои, которые строит индекс.
//!     #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
//!     pub struct Layers: u32 {
//!         /// Карта групп.
//!         const GroupMap = 1;
//!         /// Метаданные документов.
//!         const DocMeta = 2;
//!     }
//! }
//!
//! flags!(Layers);
//!
//! /// Настройки индекса.
//! #[derive(Debug, Clone, Default, PartialEq, Config)]
//! struct IndexConfig {
//!     /// Слои.
//!     layers: Layers,
//! }
//!
//! // Регистр и разделители в имени не важны, части перечня разделяются запятыми.
//! let source =
//!     Source::directory("configs").environment([("Index_Layers", "docmeta, group_map")]);
//! let loaded = load::<IndexConfig>(&source)?;
//! assert_eq!(loaded.value.layers, Layers::GroupMap | Layers::DocMeta);
//! assert!(loaded.value.layers.contains(Layers::DocMeta));
//! # Ok::<(), redup_config::Problems>(())
//! ```
//!
//! Пустой перечень и неизвестное имя — ошибка чтения; весь перечень перечисляется в сообщении.
//! Имя `none` читается только тогда, когда объявлен нулевой флаг `const None = 0`; без него пустое
//! множество записывается пустым текстом.

use bitflags::Flags;

use crate::names::{folded, lower_camel};
use crate::node::{Unbuilt, read_scalar};
use crate::path::Path;
use crate::problems::Problems;
use crate::raw::Raw;
use crate::variant::Variant;

/// Читает флаговый тип: перечень имён через запятую — `groupMap,docMeta`. В имени не важны регистр
/// и разделители `_` и `-`, пустые части пропускаются. Неизвестное имя и пустой перечень — ошибки.
///
/// Часть протокола узла: вызывается кодом, который выводит макрос [`crate::flags!`].
pub fn read_flags<F>(raw: &Raw, path: &Path, problems: &mut Problems) -> Result<F, Unbuilt>
where
    F: Flags + Copy,
    F::Bits: Into<u128>,
{
    read_scalar(raw, path, problems, "a set of flags", |text| {
        let defined = F::iter_defined_names().collect::<Vec<_>>();
        let shown = || {
            defined
                .iter()
                .map(|(name, _)| lower_camel(name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut value = F::empty();
        let mut given = false;
        for part in text.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let read = folded(part);
            let Some((_, flag)) = defined.iter().find(|(name, _)| folded(name) == read) else {
                return Err(format!("unknown value; possible values: {}", shown()));
            };
            value = value.union(*flag);
            given = true;
        }
        if !given {
            return Err(format!("no flags are given; possible values: {}", shown()));
        }
        Ok(value)
    })
}

/// Записывает флаговое значение перечнем имён через запятую, в порядке объявления: `groupMap,docMeta`.
/// Значение, равное одному флагу, пишется его именем. Биты без имени дописываются числом.
///
/// Часть протокола узла: вызывается кодом, который выводит макрос [`crate::flags!`].
pub fn write_flags<F>(value: &F) -> String
where
    F: Flags,
    F::Bits: Into<u128>,
{
    if let Some(name) = value.iter_equal_names().next() {
        return lower_camel(name);
    }
    let mut names = value.iter_names();
    let mut text = String::new();
    for (name, _) in names.by_ref() {
        if !text.is_empty() {
            text.push(',');
        }
        text.push_str(&lower_camel(name));
    }
    let rest = names.remaining();
    if !rest.is_empty() {
        let unnamed = rest.bits().into();
        if !text.is_empty() {
            text.push(',');
        }
        text.push_str(&unnamed.to_string());
    }
    text
}

/// Возможные значения флагового типа: имена с весом, в порядке объявления.
///
/// Часть протокола узла: вызывается кодом, который выводит макрос [`crate::flags!`].
pub fn flag_variants<F>() -> Vec<Variant>
where
    F: Flags,
    F::Bits: Into<u128>,
{
    F::iter_defined_names()
        .map(|(name, flag)| Variant::Flag(name, flag.bits().into()))
        .collect()
}

/// Образец флагового типа: первый объявленный флаг.
///
/// Часть протокола узла: вызывается кодом, который выводит макрос [`crate::flags!`].
pub fn first_flag<F>() -> Option<F>
where
    F: Flags,
{
    F::iter_defined_names().next().map(|(_, flag)| flag)
}

/// Связывает флаговый тип с конфигурацией: поле такого типа читается и пишется перечнем имён
/// через запятую. Тип построен макросом `bitflags`; его биты — целое без знака.
///
/// ```
/// # use bitflags::bitflags;
/// # use redup_config::flags;
/// bitflags! {
///     /// Что писать в журнал.
///     #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
///     pub struct Log: u8 {
///         /// Запросы.
///         const Requests = 1;
///         /// Ответы.
///         const Responses = 2;
///     }
/// }
///
/// flags!(Log);
/// ```
#[macro_export]
macro_rules! flags {
    ($($ty:ty),+ $(,)?) => {$(
        impl $crate::Node for $ty {
            fn read(
                raw: &$crate::Raw,
                path: &$crate::Path,
                problems: &mut $crate::Problems,
            ) -> ::core::result::Result<Self, $crate::Unbuilt> {
                $crate::read_flags(raw, path, problems)
            }

            fn overlay(
                &mut self,
                raw: &$crate::Raw,
                path: &$crate::Path,
                problems: &mut $crate::Problems,
            ) -> ::core::result::Result<(), $crate::Unbuilt> {
                *self = <Self as $crate::Node>::read(raw, path, problems)?;
                ::core::result::Result::Ok(())
            }

            fn shape(&self) -> $crate::Shape<'_> {
                $crate::Shape::Scalar($crate::write_flags(self))
            }

            fn variants(&self) -> ::std::vec::Vec<$crate::Variant> {
                $crate::flag_variants::<Self>()
            }

            fn sample() -> ::core::option::Option<Self> {
                $crate::first_flag()
            }
        }
    )+};
}

#[cfg(test)]
mod tests {
    use bitflags::bitflags;

    use super::{first_flag, flag_variants, read_flags, write_flags};
    use crate::node::{Node, Shape};
    use crate::path::Path;
    use crate::problems::Problems;
    use crate::raw::Raw;
    use crate::variant::Variant;

    bitflags! {
        /// Лабораторные флаги.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        struct Lab: u8 {
            /// Ничего.
            const None = 0;
            /// Один.
            const One = 1;
            /// Два.
            const Two = 2;
            /// Четыре.
            const Four = 4;
            /// Всё.
            const All = 7;
        }
    }

    flags!(Lab);

    /// Читает флаги из текста скаляра; ошибку возвращает её текстом.
    fn read<T>(text: &str) -> Result<T, String>
    where
        T: Node + Copy,
        T: bitflags::Flags<Bits: Into<u128>>,
    {
        let raw = Raw::scalar(text, crate::mark::Mark::Model);
        let mut problems = Problems::new();
        match read_flags::<T>(&raw, &Path::new(), &mut problems) {
            Ok(value) => Ok(value),
            Err(_) => Err(problems.to_string()),
        }
    }

    /// Текст скалярной формы узла.
    fn text_of(shape: Shape<'_>) -> Option<String> {
        match shape {
            Shape::Scalar(text) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn reads_names_joined_by_commas() {
        let cases = [
            ("one,four", Lab::One | Lab::Four),
            (" two , four ", Lab::Two | Lab::Four),
            ("ALL", Lab::All),
            ("one,one", Lab::One),
            ("Two,One", Lab::One | Lab::Two),
            ("none,one", Lab::One),
            ("NONE", Lab::empty()),
        ];
        for (text, expected) in cases {
            assert_eq!(read::<Lab>(text), Ok(expected), "read {text:?}");
        }
    }

    #[test]
    fn rejects_unknown_names_and_empty_lists() {
        assert_eq!(
            read::<Lab>("purple").unwrap_err(),
            "\"purple\" is not a set of flags: unknown value; possible values: none, one, two, four, all"
        );
        let unknown = read::<Lab>("one,purple").unwrap_err();
        assert!(
            unknown.starts_with("\"one,purple\" is not a set of flags"),
            "{unknown}"
        );
        for text in [
            "",
            ",",
            " , ",
            "one purple",
            "one-four",
            "one|four",
            "5",
            "0x5",
        ] {
            let error = read::<Lab>(text).unwrap_err();
            assert!(error.contains("is not a set of flags"), "{text:?}: {error}");
        }
        for text in ["", ",", " , "] {
            let error = read::<Lab>(text).unwrap_err();
            assert!(error.contains("no flags are given"), "{text:?}: {error}");
        }
    }

    #[test]
    fn writes_names_in_declaration_order() {
        let cases = [
            (Lab::One | Lab::Four, "one,four"),
            (Lab::Four | Lab::One, "one,four"),
            (Lab::All, "all"),
            (Lab::One, "one"),
            (Lab::empty(), "none"),
            (Lab::One | Lab::from_bits_retain(8), "one,8"),
            (Lab::from_bits_retain(24), "24"),
        ];
        for (value, expected) in cases {
            assert_eq!(write_flags(&value), expected, "write {value:?}");
            assert_eq!(text_of(value.shape()).as_deref(), Some(expected));
        }
    }

    #[test]
    fn hints_carry_weights_and_sample_is_the_first_flag() {
        assert_eq!(first_flag::<Lab>(), Some(Lab::None));
        assert_eq!(
            flag_variants::<Lab>(),
            [
                Variant::Flag("None", 0),
                Variant::Flag("One", 1),
                Variant::Flag("Two", 2),
                Variant::Flag("Four", 4),
                Variant::Flag("All", 7),
            ]
        );
        assert_eq!(<Lab as Node>::sample(), Some(Lab::None));
    }

    bitflags! {
        /// Флаги без нулевого члена.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        struct NoZero: u16 {
            /// Первый.
            const First = 1;
            /// Второй.
            const Second = 2;
        }
    }

    flags!(NoZero);

    #[test]
    fn zero_without_a_name_is_written_as_empty_text() {
        assert_eq!(write_flags(&NoZero::empty()), "");
        assert_eq!(write_flags(&NoZero::all()), "first,second");
        assert_eq!(first_flag::<NoZero>(), Some(NoZero::First));
        assert_eq!(read::<NoZero>("first,second"), Ok(NoZero::all()));
    }
}
