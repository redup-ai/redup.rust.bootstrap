//! Построитель описания зависимости.

use std::sync::Arc;

use redup_abstractions::{Dependency, Probe};

use crate::dependency::dependencies::Dependencies;
use crate::dependency::init::Init;
use crate::dependency::spec::DependencySpec;
use crate::error::Error;
use crate::watch_mode::WatchMode;

/// Построитель описания зависимости: накапливает зонд, инициализацию и переопределение режима до
/// создания зависимости вызовом [`DependencyBuilder::start`].
pub struct DependencyBuilder<'a> {
    dependencies: &'a mut Dependencies,
    spec: DependencySpec,
}

impl<'a> DependencyBuilder<'a> {
    /// Построитель зависимости `name` модуля.
    pub(crate) fn new(dependencies: &'a mut Dependencies, name: impl Into<String>) -> Self {
        Self {
            dependencies,
            spec: DependencySpec {
                name: name.into(),
                probe: None,
                init: None,
                mode: None,
            },
        }
    }

    /// Задать зонд зависимости. У зависимости не более одного зонда; повторный вызов заменяет
    /// уже заданный зонд.
    pub fn probe(mut self, probe: impl Probe + 'static) -> Self {
        self.spec.probe = Some(Arc::new(probe));
        self
    }

    /// Задать инициализацию зависимости.
    pub fn init(mut self, init: Init) -> Self {
        self.spec.init = Some(init);
        self
    }

    /// Переопределить режим наблюдения одной зависимости вместо режима по умолчанию модуля.
    pub fn mode(mut self, mode: WatchMode) -> Self {
        self.spec.mode = Some(mode);
        self
    }

    /// Зарегистрировать зависимость в модуле и запустить её фоновый цикл. Вызывается в точке
    /// создания модуля, внутри среды исполнения.
    pub fn start(self) -> Result<Dependency, Error> {
        self.dependencies.register(self.spec)
    }
}
