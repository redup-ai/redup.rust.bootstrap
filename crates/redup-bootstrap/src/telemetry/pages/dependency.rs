//! Общая часть таблиц зависимостей для страниц `/info` и `/info/{имя}`.

use redup_abstractions::{DependencyActivity, DependencyInfo};

use super::layout::{PLACEHOLDER, row, text_cell};

/// Заголовки таблицы зависимостей с колонкой модуля.
pub(super) const HEADERS_WITH_MODULE: [&str; 6] = [
    "Модуль",
    "Зависимость",
    "Состояние",
    "Наблюдение",
    "Влияет на фазу",
    "Последняя ошибка",
];

/// Заголовки таблицы зависимостей одного модуля: без колонки модуля.
pub(super) const HEADERS: [&str; 5] = [
    "Зависимость",
    "Состояние",
    "Наблюдение",
    "Влияет на фазу",
    "Последняя ошибка",
];

/// Собирает ячейки одной строки таблицы зависимостей; имя модуля добавляется,
/// если передано.
pub(super) fn row_cells(module: Option<&str>, name: &str, dep: &DependencyInfo) -> String {
    let mut cells: Vec<String> = Vec::new();
    if let Some(module_name) = module {
        cells.push(text_cell(module_name));
    }
    cells.push(text_cell(name));
    cells.push(text_cell(&dep.state().to_string()));
    cells.push(text_cell(activity_name(dep.activity())));
    cells.push(text_cell(if dep.gating() { "да" } else { "нет" }));
    cells.push(match dep.last_error() {
        Some(error) => text_cell(error),
        None => text_cell(PLACEHOLDER),
    });
    row(&cells)
}

/// Название наблюдения, как оно пишется у типа.
fn activity_name(activity: DependencyActivity) -> &'static str {
    match activity {
        DependencyActivity::Active => "Active",
        DependencyActivity::Completed => "Completed",
        DependencyActivity::Placebo => "Placebo",
    }
}
