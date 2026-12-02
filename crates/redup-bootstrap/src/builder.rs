//! Сборка инстанса.

use std::sync::Arc;

use redup_bootstrap_client::{CallLoad, ClientFactory, Settings as ClientSettings};
use redup_bootstrap_grpc::{Binder, CompressionSettings, InProcess, ServerSettings};
use redup_config::{Config, Problem, Source, load, status};
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::bootstrap_config::BootstrapConfig;
use crate::config_record::ConfigRecord;
use crate::context::Context;
use crate::dependency::{Dependencies, WatchSettings};
use crate::entry::Entry;
use crate::error::Error;
use crate::guard::{CallGuards, SurfaceGuards};
use crate::halt::Halt;
use crate::http::HttpSurfaces;
use crate::instance::Instance;
use crate::link::Link;
use crate::memory;
use crate::module::Module;
use crate::no_settings::NoSettings;
use crate::stopper::Stopper;
use crate::telemetry::Telemetry;
use crate::telemetry::service::Service;

/// Результат сборки: всё, из чего инстанс создаёт себя и своих читателей сведений.
pub(crate) struct Assembled {
    pub(crate) entries: Vec<Entry>,
    pub(crate) dependencies: Vec<Dependencies>,
    pub(crate) configs: Vec<ConfigRecord>,
    pub(crate) telemetry: Telemetry,
    pub(crate) config: BootstrapConfig,
    pub(crate) service: Service,
    pub(crate) token: CancellationToken,
    pub(crate) halt: Halt,
    pub(crate) instance_id: String,
    pub(crate) grpc: Binder,
    pub(crate) http: HttpSurfaces,
    pub(crate) in_process: InProcess,
    pub(crate) guards: CallGuards,
    pub(crate) clients: Arc<ClientFactory>,
}

/// Сборка инстанса: читает конфигурацию, ставит журнал, создаёт модули в порядке объявления и
/// связывает их.
///
/// Связи передаются значениями: модуль объявляет их типом [`Module::Args`], а сборка передаёт их
/// аргументом. Модуль нельзя добавить раньше его поставщика — порядок запуска задан сборкой,
/// остановка идёт в обратном порядке.
pub struct Builder {
    source: Source,
    service: Service,
    telemetry: Telemetry,
    entries: Vec<Entry>,
    dependencies: Vec<Dependencies>,
    configs: Vec<ConfigRecord>,
    config: BootstrapConfig,
    token: CancellationToken,
    halt: Halt,
    instance_id: String,
    grpc: Binder,
    http: HttpSurfaces,
    in_process: InProcess,
    guards: CallGuards,
    surface_guards: SurfaceGuards,
    clients: Arc<ClientFactory>,
}

impl Builder {
    /// Сборка службы `service` с конфигурацией платформы из источника `source`.
    ///
    /// Журнал ставится здесь же, чтобы сообщения сборки не терялись.
    pub fn new(source: &Source, service: Service) -> Result<Self, Error> {
        let loaded = load::<BootstrapConfig>(source).map_err(|problems| Error::Config {
            owner: "the platform".to_owned(),
            problems,
        })?;
        let config = loaded.value;
        // Порог аллокатора ставится до телеметрии: её буферы тоже должны подчиняться порогу.
        let tuning = memory::tune(config.memory().mmap_threshold());
        let telemetry = Telemetry::install(&service, &config)?;
        tuning.report();
        let warnings = Self::warned("Bootstrap", &loaded.warnings);
        let configs = vec![ConfigRecord::new("Bootstrap", status(&config), warnings)];
        let instance_id = uuid::Uuid::new_v4().to_string();
        let (server_settings, client_settings) = settings(&config, &instance_id);
        let grpc = Binder::new(server_settings);
        let clients = Arc::new(ClientFactory::new(
            client_settings,
            Arc::new(telemetry.load()) as Arc<dyn CallLoad>,
        ));
        Ok(Self {
            source: source.clone(),
            service,
            telemetry,
            entries: Vec::new(),
            dependencies: Vec::new(),
            configs,
            config,
            token: CancellationToken::new(),
            halt: Halt::new(),
            instance_id,
            grpc,
            http: HttpSurfaces::default(),
            in_process: InProcess::new(),
            guards: CallGuards::default(),
            surface_guards: SurfaceGuards::default(),
            clients,
        })
    }

    /// Добавить модуль. Секции конфигурации нет — действуют умолчания. Возвращает ссылку для
    /// зависимых модулей. Модуль с повторившимся именем — ошибка.
    pub async fn add<M: Module>(&mut self, args: M::Args) -> Result<Link<M>, Error> {
        self.register::<M>(args, false).await
    }

    /// Добавить модуль, который включён, только когда его секция конфигурации задана. Без секции
    /// или с обнулённой секцией модуль не регистрируется, а ссылка на него остаётся пустой.
    /// Модуль без настроек [`NoSettings`] включён всегда.
    pub async fn optional<M: Module>(&mut self, args: M::Args) -> Result<Link<M>, Error> {
        self.register::<M>(args, true).await
    }

    /// Завершить сборку.
    pub fn build(self) -> Instance {
        Instance::new(Assembled {
            entries: self.entries,
            dependencies: self.dependencies,
            configs: self.configs,
            telemetry: self.telemetry,
            config: self.config,
            service: self.service,
            token: self.token,
            halt: self.halt,
            instance_id: self.instance_id,
            grpc: self.grpc,
            http: self.http,
            in_process: self.in_process,
            guards: self.guards,
            clients: self.clients,
        })
    }

    async fn register<M: Module>(
        &mut self,
        args: M::Args,
        optional: bool,
    ) -> Result<Link<M>, Error> {
        if self.entries.iter().any(|entry| entry.name == M::NAME) {
            return Err(Error::DuplicateModule { name: M::NAME });
        }
        let (value, warnings) = if M::Config::NAME == NoSettings::NAME {
            // Модулю без настроек нечего читать, и необязательность для него не имеет смысла.
            (M::Config::default(), Vec::new())
        } else if optional {
            let loaded =
                load::<Option<M::Config>>(&self.source).map_err(|problems| Error::Config {
                    owner: module_owner(M::NAME),
                    problems,
                })?;
            let Some(value) = loaded.value else {
                tracing::info!(
                    module = M::NAME,
                    "module is off: its configuration section is absent"
                );
                return Ok(Link::off());
            };
            (value, loaded.warnings)
        } else {
            let loaded = load::<M::Config>(&self.source).map_err(|problems| Error::Config {
                owner: module_owner(M::NAME),
                problems,
            })?;
            (loaded.value, loaded.warnings)
        };
        let warnings = Self::warned(M::NAME, &warnings);
        // Состояние конфигурации сохраняется для страницы сведений: секция с уже скрытыми секретами.
        let config = (M::Config::NAME != NoSettings::NAME).then(|| {
            self.configs
                .push(ConfigRecord::new(M::Config::NAME, status(&value), warnings));
            M::Config::NAME.to_owned()
        });
        let watchers = self.config.watchers();
        let settings =
            WatchSettings::new(watchers.mode(), watchers.pull_delay(), watchers.time_out());
        let mut dependencies = Dependencies::new(M::NAME, settings);
        let apoptosis = Apoptosis::new(self.config.control().oom().is_some(), self.halt.clone());
        let stopper = Stopper::new(self.halt.clone());
        let mut context = Context::new(
            M::NAME,
            &mut dependencies,
            self.token.child_token(),
            apoptosis,
            stopper,
            crate::context::Platform {
                telemetry: &self.telemetry,
                grpc: &self.grpc,
                clients: &self.clients,
                http: &self.http,
                in_process: &self.in_process,
                guards: &self.guards,
                surface_guards: &self.surface_guards,
                service: &self.service,
            },
        );
        let module = M::create(value, args, &mut context)
            .await
            .map_err(|source| Error::Create {
                module: M::NAME,
                source,
            })?;
        let module = std::sync::Arc::new(module);
        self.entries.push(Entry {
            name: M::NAME,
            module: module.clone(),
            health: context.into_health(),
            config,
        });
        self.dependencies.push(dependencies);
        Ok(Link::on(module))
    }

    /// Записывает предупреждения конфигурации в журнал и возвращает их тексты.
    fn warned(module: &str, warnings: &[Problem]) -> Vec<String> {
        warnings
            .iter()
            .map(|warning| {
                tracing::warn!(module, warning = %warning, "configuration warning");
                warning.to_string()
            })
            .collect()
    }
}

fn module_owner(module: &'static str) -> String {
    format!("module '{module}'")
}

/// Настройки gRPC для сборки: сервер из секции `grpc`, клиенты — из неё же или умолчаний.
fn settings(config: &BootstrapConfig, instance_id: &str) -> (ServerSettings, ClientSettings) {
    let grpc = config.grpc().cloned().unwrap_or_default();
    let server = ServerSettings {
        compression: CompressionSettings::server(grpc.default_compression()),
        concurrent_limit: grpc.concurrent_requests_limit().map(|limit| limit as usize),
        ..ServerSettings::default()
    };
    let client = ClientSettings {
        channel: grpc.client().clone(),
        unary_timeout: grpc.default_time_out(),
        stream_timeout: grpc.default_stream_time_out(),
        compression: grpc.default_compression(),
        compression_threshold: grpc.compression_threshold(),
        instance_id: instance_id.to_owned(),
    };
    (server, client)
}
