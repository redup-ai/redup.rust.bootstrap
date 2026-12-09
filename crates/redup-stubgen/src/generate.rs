//! Порядок генерации: код tonic, разбор дескрипторов, проверки, файлы модуля.

use std::path::{Path, PathBuf};

use crate::codegen;
use crate::config::Config;
use crate::descriptor;
use crate::diagnostics::{Diagnostic, Severity};
use crate::error::Error;
use crate::openapi;
use crate::routes;
use crate::scan;

/// Генерирует код по настройке `config`.
pub(crate) fn generate(config: &Config) -> Result<Vec<Diagnostic>, Error> {
    let out_dir = config.output_dir()?;
    std::fs::create_dir_all(&out_dir).map_err(|error| {
        Error::with_source(
            format!(
                "the output directory '{}' is not created",
                out_dir.display()
            ),
            error,
        )
    })?;
    let generated = descriptor::compile(config)?;
    let well_known = config.json || config.well_known_types;
    let mut scanned = scan::scan(&generated.set.file, &generated.packages, well_known);
    let mut routed = routes::scan(&generated.bytes, &generated.packages);
    scanned.diagnostics.append(&mut routed.diagnostics);
    let (errors, warnings): (Vec<_>, Vec<_>) = std::mem::take(&mut scanned.diagnostics)
        .into_iter()
        .partition(|diagnostic| diagnostic.severity == Severity::Error);
    if !errors.is_empty() {
        return Err(Error::from_diagnostics(errors));
    }
    let paths = OutputPaths {
        out_dir: &out_dir,
        descriptor_name: &config.descriptor_name,
        module_name: &config.module_name,
        grpc_crate: &config.grpc_crate,
        build_client: config.build_client,
        build_server: config.build_server,
        json: config.json,
        bytes: config.bytes,
        well_known_types: config.well_known_types,
    };
    let mut openapi_packages = Vec::new();
    for package in &scanned.packages {
        let Some(json) = openapi::render(package, &routed) else {
            continue;
        };
        let file = format!("{}.openapi.json", package.name);
        std::fs::write(out_dir.join(&file), json).map_err(|error| {
            Error::with_source(
                format!("the OpenAPI document '{file}' is not written"),
                error,
            )
        })?;
        openapi_packages.push(package.name.to_owned());
    }
    codegen::write(&paths, &scanned, &routed, &openapi_packages)?;
    if config.json {
        write_json(&out_dir, &generated.bytes, &generated.packages)?;
    }
    codegen::strip_markers(&out_dir, &generated.packages, config.json)?;
    Ok(warnings)
}

/// Готовит JSON-проекцию пакетов.
fn write_json(out_dir: &Path, bytes: &[u8], packages: &[String]) -> Result<(), Error> {
    let prefixes: Vec<String> = packages
        .iter()
        .map(|package| format!(".{package}"))
        .collect();
    let prefixes: Vec<&str> = prefixes.iter().map(String::as_str).collect();
    pbjson_build::Builder::new()
        .register_descriptors(bytes)
        .and_then(|builder| builder.out_dir(out_dir).build(prefixes.as_slice()))
        .map_err(|error| Error::with_source("the JSON projection is not generated", error))
}

/// Пути и настройки, нужные генераторам файлов.
pub(crate) struct OutputPaths<'a> {
    /// Каталог сборки.
    pub(crate) out_dir: &'a Path,
    /// Имя файла набора дескрипторов.
    pub(crate) descriptor_name: &'a str,
    /// Имя файла модуля контрактов.
    pub(crate) module_name: &'a str,
    /// Путь к крейту с типами сервера.
    pub(crate) grpc_crate: &'a str,
    /// Писать клиентов.
    pub(crate) build_client: bool,
    /// Писать серверы.
    pub(crate) build_server: bool,
    /// Писать JSON-проекцию.
    pub(crate) json: bool,
    /// Хранить поля `bytes` как `bytes::Bytes`.
    pub(crate) bytes: bool,
    /// Известные типы `google.protobuf` сгенерированы локально.
    pub(crate) well_known_types: bool,
}

impl OutputPaths<'_> {
    /// Путь к файлу в каталоге сборки.
    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.out_dir.join(name)
    }
}
