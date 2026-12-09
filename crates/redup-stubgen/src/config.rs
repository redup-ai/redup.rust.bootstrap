//! Настройка помощника сборки.

use std::path::{Path, PathBuf};

use crate::diagnostics::Diagnostic;
use crate::error::Error;
use crate::generate;

/// Настройка кодогенерации контрактов.
///
/// Пути к файлам и каталогам включаемых proto задаются относительно каталога крейта
/// (`CARGO_MANIFEST_DIR`); результат пишется в каталог сборки (`OUT_DIR`).
pub struct Config {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) includes: Vec<PathBuf>,
    pub(crate) manifest_dir: Option<PathBuf>,
    pub(crate) out_dir: Option<PathBuf>,
    pub(crate) descriptor_name: String,
    pub(crate) module_name: String,
    pub(crate) grpc_crate: String,
    pub(crate) build_client: bool,
    pub(crate) build_server: bool,
    pub(crate) json: bool,
    pub(crate) bytes: bool,
    pub(crate) well_known_types: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            includes: Vec::new(),
            manifest_dir: None,
            out_dir: None,
            descriptor_name: "contracts.bin".to_owned(),
            module_name: "contracts.rs".to_owned(),
            grpc_crate: "redup_bootstrap_grpc".to_owned(),
            build_client: true,
            build_server: true,
            json: false,
            bytes: false,
            well_known_types: false,
        }
    }
}

impl Config {
    /// Пустая настройка с умолчаниями.
    pub fn new() -> Self {
        Self::default()
    }

    /// Файлы proto, для которых пишется код.
    #[must_use]
    pub fn files<I, P>(mut self, files: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        self.files = files
            .into_iter()
            .map(|path| path.as_ref().to_owned())
            .collect();
        self
    }

    /// Каталоги, в которых ищутся файлы proto и их импорты.
    #[must_use]
    pub fn includes<I, P>(mut self, includes: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        self.includes = includes
            .into_iter()
            .map(|path| path.as_ref().to_owned())
            .collect();
        self
    }

    /// Каталог, относительно которого читаются пути; по умолчанию `CARGO_MANIFEST_DIR`.
    #[must_use]
    pub fn manifest_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.manifest_dir = Some(path.into());
        self
    }

    /// Каталог, в который пишется код; по умолчанию `OUT_DIR`.
    #[must_use]
    pub fn out_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.out_dir = Some(path.into());
        self
    }

    /// Имя файла набора дескрипторов в каталоге сборки.
    #[must_use]
    pub fn descriptor_name(mut self, name: impl Into<String>) -> Self {
        self.descriptor_name = name.into();
        self
    }

    /// Имя файла модуля контрактов в каталоге сборки.
    #[must_use]
    pub fn module_name(mut self, name: impl Into<String>) -> Self {
        self.module_name = name.into();
        self
    }

    /// Путь к крейту с типами сервера, которым подчиняется сгенерированный код.
    ///
    /// Умолчание — `redup_bootstrap_grpc`; для сборки самого этого крейта — `crate`.
    #[must_use]
    pub fn grpc_crate(mut self, path: impl Into<String>) -> Self {
        self.grpc_crate = path.into();
        self
    }

    /// Писать клиентов tonic.
    ///
    /// Клиенты реализуют `CompressionClient` из крейта `grpc_crate`, поэтому клиентская
    /// сборка требует его в зависимостях.
    #[must_use]
    pub fn build_client(mut self, enabled: bool) -> Self {
        self.build_client = enabled;
        self
    }

    /// Писать серверы tonic.
    #[must_use]
    pub fn build_server(mut self, enabled: bool) -> Self {
        self.build_server = enabled;
        self
    }

    /// Писать JSON-проекцию сообщений (`pbjson`).
    ///
    /// Службе нужны зависимости `pbjson`, `pbjson-types` и `serde`.
    #[must_use]
    pub fn json(mut self, enabled: bool) -> Self {
        self.json = enabled;
        self
    }

    /// Хранить поля `bytes` как `bytes::Bytes` вместо `Vec<u8>`.
    ///
    /// Включённый режим даёт декодирование без копирования блоба и дешёвое клонирование.
    /// Тип доступен через `prost::bytes`, отдельная зависимость службе не нужна. По умолчанию
    /// выключен: представление на проводе не меняется, выбор обратим.
    #[must_use]
    pub fn bytes(mut self, enabled: bool) -> Self {
        self.bytes = enabled;
        self
    }

    /// Генерировать известные типы `google.protobuf` локально.
    ///
    /// По умолчанию prost заменяет обёртки скалярами (`BoolValue` → `bool`), и в сигнатуре
    /// RPC такой тип превращается в некомпилируемый `super::bool`. Включённый режим пишет
    /// сообщения `google.protobuf` в модуль контрактов, и сигнатуры ссылаются на них как на
    /// обычные сообщения. Действует на весь набор файлов конфигурации: `Timestamp`, `Empty`
    /// и другие известные типы тоже становятся локальными типами `google::protobuf`.
    /// JSON-проекция (`json`) приоритетнее и включает локальную генерацию сама.
    ///
    /// Файл известных типов общий для каталога сборки, поэтому режим включают не более чем
    /// в одном вызове `Config` на крейт: иначе вызовы с разными наборами импортов затрут
    /// файл друг друга.
    #[must_use]
    pub fn well_known_types(mut self, enabled: bool) -> Self {
        self.well_known_types = enabled;
        self
    }

    /// Сгенерировать код и вернуть предупреждения.
    ///
    /// # Ошибки
    ///
    /// Ошибка чтения proto, ошибка диагностик контракта или ошибка записи файлов.
    pub fn generate(&self) -> Result<Vec<Diagnostic>, Error> {
        generate::generate(self)
    }

    /// Сгенерировать код из `build.rs`: напечатать предупреждения и зависимости пересборки.
    ///
    /// # Ошибки
    ///
    /// Ошибка чтения proto, ошибка диагностик контракта или ошибка записи файлов.
    pub fn run(self) -> Result<(), Error> {
        let files = self.resolved_files()?;
        let includes = self.resolved_includes()?;
        for file in files.iter().chain(includes.iter()) {
            println!("cargo:rerun-if-changed={}", file.display());
        }
        let warnings = self.generate()?;
        for warning in warnings {
            println!("cargo:warning={warning}");
        }
        Ok(())
    }

    /// Каталог крейта: `CARGO_MANIFEST_DIR` или текущий.
    pub(crate) fn root_dir(&self) -> Result<PathBuf, Error> {
        if let Some(path) = &self.manifest_dir {
            return Ok(path.clone());
        }
        match std::env::var_os("CARGO_MANIFEST_DIR") {
            Some(path) => Ok(PathBuf::from(path)),
            None => Err(Error::message(
                "CARGO_MANIFEST_DIR is not set: set manifest_dir in the configuration",
            )),
        }
    }

    /// Каталог сборки: заданный или `OUT_DIR`.
    pub(crate) fn output_dir(&self) -> Result<PathBuf, Error> {
        if let Some(path) = &self.out_dir {
            return Ok(path.clone());
        }
        match std::env::var_os("OUT_DIR") {
            Some(path) => Ok(PathBuf::from(path)),
            None => Err(Error::message(
                "OUT_DIR is not set: set out_dir in the configuration",
            )),
        }
    }

    /// Файлы proto с разрешёнными путями.
    fn resolved_files(&self) -> Result<Vec<PathBuf>, Error> {
        let root = self.root_dir()?;
        Ok(self.files.iter().map(|path| root.join(path)).collect())
    }

    /// Каталоги proto с разрешёнными путями.
    fn resolved_includes(&self) -> Result<Vec<PathBuf>, Error> {
        let root = self.root_dir()?;
        Ok(self.includes.iter().map(|path| root.join(path)).collect())
    }

    /// Файлы proto с разрешёнными путями для генератора.
    pub(crate) fn files_absolute(&self) -> Result<Vec<PathBuf>, Error> {
        let files = self.resolved_files()?;
        if files.is_empty() {
            return Err(Error::message("no proto files are configured"));
        }
        for file in &files {
            if !file.exists() {
                return Err(Error::message(format!(
                    "the proto file '{}' does not exist",
                    file.display()
                )));
            }
        }
        Ok(files)
    }

    /// Каталоги proto с разрешёнными путями и проверкой существования.
    pub(crate) fn includes_absolute(&self) -> Result<Vec<PathBuf>, Error> {
        let includes = self.resolved_includes()?;
        if includes.is_empty() {
            return Err(Error::message(
                "no proto include directories are configured",
            ));
        }
        for include in &includes {
            if !include.is_dir() {
                return Err(Error::message(format!(
                    "the proto include directory '{}' does not exist",
                    include.display()
                )));
            }
        }
        Ok(includes)
    }
}
