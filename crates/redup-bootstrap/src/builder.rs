//! Сборка инстанса.

use std::sync::Arc;

use redup_config::{Config, Source, load};
use tokio_util::sync::CancellationToken;

use crate::apoptosis::Apoptosis;
use crate::bootstrap_config::BootstrapConfig;
use crate::context::Context;
use crate::dependency::{Dependencies, WatchSettings};
use crate::entry::Entry;
use crate::error::Error;
use crate::halt::Halt;
use crate::instance::Instance;
use crate::link::Link;
use crate::module::Module;
use crate::no_settings::NoSettings;

/// Сборка инстанса: читает конфигурацию, создаёт модули в порядке объявления и связывает их.
///
/// Связи передаются значениями: модуль объявляет их типом [`Module::Args`], а сборка передаёт их
/// аргументом. Модуль нельзя добавить раньше его поставщика — порядок запуска задан сборкой,
/// остановка идёт в обратном порядке.
pub struct Builder {
    source: Source,
    config: BootstrapConfig,
    entries: Vec<Entry>,
    token: CancellationToken,
    halt: Halt,
}

impl Builder {
    /// Сборка с конфигурацией платформы из источника.
    pub fn new(source: &Source) -> Result<Self, Error> {
        let loaded = load::<BootstrapConfig>(source).map_err(|problems| Error::Config {
            owner: "the platform".to_owned(),
            problems,
        })?;
        Ok(Self {
            source: source.clone(),
            config: loaded.value,
            entries: Vec::new(),
            token: CancellationToken::new(),
            halt: Halt::new(),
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
        Instance::new(self.entries, self.config, self.token, self.halt)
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
        Self::warned(M::NAME, warnings);
        let watchers = self.config.watchers();
        let settings =
            WatchSettings::new(watchers.mode(), watchers.pull_delay(), watchers.time_out());
        let mut dependencies = Dependencies::new(M::NAME, settings);
        let apoptosis = Apoptosis::new(self.config.control().oom().is_some(), self.halt.clone());
        let mut context = Context::new(
            M::NAME,
            &mut dependencies,
            self.token.child_token(),
            apoptosis,
        );
        let module = M::create(value, args, &mut context)
            .await
            .map_err(|source| Error::Create {
                module: M::NAME,
                source,
            })?;
        let module = Arc::new(module);
        self.entries.push(Entry {
            name: M::NAME,
            module: module.clone() as Arc<dyn crate::runtime::Runtime>,
            health: context.into_health(),
            dependencies,
        });
        Ok(Link::on(module))
    }

    fn warned(module: &'static str, warnings: Vec<redup_config::Problem>) {
        for warning in warnings {
            tracing::warn!(module, warning = %warning, "configuration warning");
        }
    }
}

fn module_owner(module: &'static str) -> String {
    format!("module '{module}'")
}
