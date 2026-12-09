//! Запись сгенерированных файлов: модуль контрактов, службы, маркеры и манифесты.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::Error;
use crate::generate::OutputPaths;
use crate::names::{package_modules, package_path};
use crate::scan::Scanned;

mod clients;
mod manifests;
mod marker_impls;
mod services;
mod strip;

pub(crate) use strip::strip_markers;

/// Пишет все файлы контракта.
pub(crate) fn write(
    paths: &OutputPaths<'_>,
    scanned: &Scanned<'_>,
    routes: &crate::routes::RouteTable,
    openapi: &[String],
) -> Result<(), Error> {
    for package in &scanned.packages {
        let leaf = format!("{}.markers.rs", package.name);
        write_file(
            &paths.file(&leaf),
            &marker_impls::render(package, paths.bytes),
        )?;
        let leaf = format!("{}.manifests.rs", package.name);
        write_file(&paths.file(&leaf), &manifests::render(package))?;
        if paths.build_server {
            let leaf = format!("{}.services.rs", package.name);
            let has_openapi = openapi.iter().any(|name| name == package.name);
            write_file(
                &paths.file(&leaf),
                &services::render(paths, package, routes, has_openapi),
            )?;
        }
        if paths.build_client {
            let leaf = format!("{}.clients.rs", package.name);
            write_file(&paths.file(&leaf), &clients::render(paths, package))?;
        }
    }
    let module = render_module(paths, scanned);
    write_file(&paths.file(paths.module_name), &module)?;
    Ok(())
}

/// Пишет файл, сообщая путь при ошибке.
fn write_file(path: &Path, text: &str) -> Result<(), Error> {
    std::fs::write(path, text).map_err(|error| {
        Error::with_source(
            format!("the generated file '{}' is not written", path.display()),
            error,
        )
    })
}

/// Модуль контрактов: дерево пакетов и включение файлов.
fn render_module(paths: &OutputPaths<'_>, scanned: &Scanned<'_>) -> String {
    let mut root = Node::default();
    for package in &scanned.packages {
        root.insert(&package_modules(package.name), package.name);
    }
    let mut text = String::new();
    text.push_str("// Сообщения, клиенты, серверы и маркеры контрактов.\n");
    text.push_str("// Файл создан сборкой из proto-файлов; правки будут потеряны.\n\n");
    root.render(&mut text, "", "", paths);
    render_well_known_types(&mut text, paths);
    if scanned.packages.len() == 1 {
        let path = package_path(scanned.packages[0].name);
        text.push_str(&format!(
            "// Пакет единственный: его содержимое доступно сразу.\npub use self::{path}::*;\n"
        ));
    }
    text
}

/// Узел дерева модулей пакетов.
#[derive(Default)]
struct Node {
    children: BTreeMap<String, Node>,
    package: Option<String>,
}

impl Node {
    /// Добавляет путь компонентов к пакету `package`.
    fn insert(&mut self, components: &[String], package: &str) {
        let Some((head, tail)) = components.split_first() else {
            self.package = Some(package.to_owned());
            return;
        };
        self.children
            .entry(head.clone())
            .or_default()
            .insert(tail, package);
    }

    /// Пишет модули узла с отступом `indent` и полным именем `prefix`.
    fn render(&self, text: &mut String, indent: &str, prefix: &str, paths: &OutputPaths<'_>) {
        for (name, node) in &self.children {
            let full = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            text.push_str(indent);
            text.push_str(&format!("/// Пакет `{full}`.\n"));
            text.push_str(indent);
            text.push_str(
                "#[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]\n",
            );
            text.push_str(indent);
            text.push_str(&format!("pub mod {name} {{\n"));
            let inner = format!("{indent}    ");
            node.render(text, &inner, &full, paths);
            if let Some(package) = &node.package {
                render_package(text, &inner, package, paths);
            }
            text.push_str(indent);
            text.push_str("}\n\n");
        }
    }
}

/// Включает локально сгенерированные известные типы `google.protobuf`.
///
/// Модуль стоит рядом с пакетами контракта: из них сигнатуры RPC и поля ссылаются на типы
/// через `super`-путь так же, как на обычные сообщения. Без режима `well_known_types` файла
/// нет, и вставка пропускается.
fn render_well_known_types(text: &mut String, paths: &OutputPaths<'_>) {
    if !paths.well_known_types || !paths.file("google.protobuf.rs").exists() {
        return;
    }
    text.push_str("/// Пакет `google.protobuf`: известные типы, сгенерированные локально.\n");
    text.push_str("#[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]\n");
    text.push_str("pub mod google {\n");
    text.push_str("    /// Пакет `google.protobuf`.\n");
    text.push_str(
        "    #[allow(missing_docs, unreachable_pub, clippy::all, non_upper_case_globals)]\n",
    );
    text.push_str("    pub mod protobuf {\n");
    text.push_str("        include!(concat!(env!(\"OUT_DIR\"), \"/google.protobuf.rs\"));\n");
    text.push_str("    }\n");
    text.push_str("}\n\n");
}

/// Включает файлы одного пакета.
fn render_package(text: &mut String, indent: &str, package: &str, paths: &OutputPaths<'_>) {
    let mut include = |name: String| {
        text.push_str(indent);
        text.push_str(&format!(
            "include!(concat!(env!(\"OUT_DIR\"), \"/{name}\"));\n"
        ));
    };
    include(format!("{package}.rs"));
    if paths.json {
        include(format!("{package}.serde.rs"));
    }
    include(format!("{package}.markers.rs"));
    include(format!("{package}.manifests.rs"));
    if paths.build_client {
        include(format!("{package}.clients.rs"));
    }
    if paths.build_server {
        include(format!("{package}.services.rs"));
    }
}
