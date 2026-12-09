//! Запуск генератора tonic и набор дескрипторов контракта.
//!
//! prost и tonic разбирают proto-файлы один раз; набор дескрипторов с `SourceCodeInfo` служит
//! и проверкам маркеров (комментарии), и отражению gRPC, и JSON-проекции.

use std::path::Path;

use prost::Message as _;
use prost_types::FileDescriptorSet;

use crate::config::Config;
use crate::error::Error;

/// Каталог встроенных proto-файлов помощника: стандартные `google/api` для HTTP-аннотаций.
///
/// Путь запоминается при сборке самого помощника. Каталог есть и у пакета из реестра: Cargo
/// распаковывает исходники рядом и не удаляет их до конца сборки службы.
const BUNDLED_PROTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/proto");

/// Результат работы генератора tonic.
pub(crate) struct Generated {
    /// Набор дескрипторов с комментариями.
    pub(crate) set: FileDescriptorSet,
    /// Байты набора — для отражения и JSON-проекции.
    pub(crate) bytes: Vec<u8>,
    /// Пакеты, для которых написан код.
    pub(crate) packages: Vec<String>,
}

/// Запускает генерацию tonic и читает набор дескрипторов.
pub(crate) fn compile(config: &Config) -> Result<Generated, Error> {
    let out_dir = config.output_dir()?;
    let descriptor = out_dir.join(&config.descriptor_name);
    let files = config.files_absolute()?;
    let mut includes = config.includes_absolute()?;
    // Стандартные `google/api` идут последними: одноимённый файл из каталога службы важнее.
    includes.push(Path::new(BUNDLED_PROTO).to_path_buf());
    let protoc = protoc_bin_vendored::protoc_bin_path()
        .map_err(|error| Error::with_source("the vendored protoc is not found", error))?;
    let protoc_include = protoc_bin_vendored::include_path()
        .map_err(|error| Error::with_source("the vendored protoc includes are not found", error))?;
    includes.push(protoc_include);
    let mut prost = prost_build::Config::new();
    prost.protoc_executable(protoc);
    if config.bytes {
        // Поля `bytes` — `bytes::Bytes`: декодирование срезает буфер сообщения без копирования.
        prost.bytes(["."]);
    }
    if config.json {
        // JSON-проекция нуждается в известных типах со своим `serde`.
        prost.compile_well_known_types();
        prost.extern_path(".google.protobuf", "::pbjson_types");
    } else if config.well_known_types {
        // Известные типы пишутся в модуль контрактов: ссылки на них в сигнатурах RPC
        // становятся путями `google::protobuf`, а не внешними скалярными типами.
        prost.compile_well_known_types();
    }
    tonic_prost_build::configure()
        .out_dir(&out_dir)
        .build_client(config.build_client)
        .build_server(config.build_server)
        // Методы без реализации отвечают UNIMPLEMENTED, а не требуют заглушки от автора.
        .generate_default_stubs(true)
        .file_descriptor_set_path(&descriptor)
        .compile_with_config(prost, &files, &includes)
        .map_err(|error| Error::with_source("the contracts are not generated", error))?;
    let bytes = std::fs::read(&descriptor).map_err(|error| {
        Error::with_source(
            format!("the descriptor set '{}' is not read", descriptor.display()),
            error,
        )
    })?;
    let set = FileDescriptorSet::decode(bytes.as_slice())
        .map_err(|error| Error::with_source("the descriptor set is not decoded", error))?;
    let packages = packages(&set)
        .into_iter()
        .filter(|package| writes_code(&out_dir, package))
        .collect();
    Ok(Generated {
        set,
        bytes,
        packages,
    })
}

/// Пакеты набора дескрипторов, для которых пишется Rust-код.
pub(crate) fn packages(set: &FileDescriptorSet) -> Vec<String> {
    let mut packages: Vec<String> = Vec::new();
    for file in &set.file {
        let Some(package) = &file.package else {
            continue;
        };
        if package.is_empty() || package == "google.protobuf" {
            continue;
        }
        if !packages.contains(package) {
            packages.push(package.clone());
        }
    }
    packages
}

/// prost написал файл пакета.
fn writes_code(out_dir: &Path, package: &str) -> bool {
    out_dir.join(format!("{package}.rs")).exists()
}
