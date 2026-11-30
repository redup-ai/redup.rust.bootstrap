//! Каталог инструментов: манифесты контрактов, привязанные службами.
//!
//! Служба привязывает манифесты своего контракта к группе. Каталог инертен: без секции `mcp`
//! привязки ни на что не влияют, ошибки разбираются при запуске шлюза.

use std::sync::{Arc, Mutex, MutexGuard};

use redup_stubgen_runtime::{FieldFormat, Tool};

/// Манифесты одного контракта в группе.
#[derive(Clone)]
pub(crate) struct Binding {
    /// Инструменты контракта.
    pub(crate) tools: &'static [Tool],
    /// Разметка полей моделей контракта.
    pub(crate) formats: &'static [FieldFormat],
    /// Группа инструментов.
    pub(crate) group: String,
}

/// Каталог манифестов, наполняемый службами при сборке.
#[derive(Clone, Default)]
pub struct McpCatalog {
    inner: Arc<Mutex<Vec<Binding>>>,
}

impl McpCatalog {
    /// Пустой каталог.
    pub fn new() -> Self {
        Self::default()
    }

    /// Привязать инструменты контракта к группе.
    ///
    /// Повторная привязка того же контракта в другую группу допустима: инструмент попадёт в обе
    /// группы. Совпадение имён инструментов и пустые имена разбираются при запуске шлюза.
    pub fn bind(
        &self,
        group: impl Into<String>,
        tools: &'static [Tool],
        formats: &'static [FieldFormat],
    ) {
        lock(&self.inner).push(Binding {
            tools,
            formats,
            group: group.into(),
        });
    }

    /// Привязки в порядке объявления.
    pub(crate) fn bindings(&self) -> Vec<Binding> {
        lock(&self.inner).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use redup_stubgen_runtime::{FieldFormat, Tool};

    use super::McpCatalog;

    static TOOLS: &[Tool] = &[];
    static FORMATS: &[FieldFormat] = &[];

    #[test]
    fn bindings_are_kept_in_order() {
        let catalog = McpCatalog::new();
        catalog.bind("one", TOOLS, FORMATS);
        catalog.bind("two", TOOLS, FORMATS);
        let bindings = catalog.bindings();
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0].group, "one");
        assert_eq!(bindings[1].group, "two");
    }

    #[test]
    fn a_clone_sees_the_same_bindings() {
        let catalog = McpCatalog::new();
        let clone = catalog.clone();
        catalog.bind("one", TOOLS, FORMATS);
        assert_eq!(clone.bindings().len(), 1);
    }
}
