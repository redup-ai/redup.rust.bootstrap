//! Секции-расширения: конфигурация, которую пакеты дополняют своими разделами. Хозяин не знает
//! расширений; их перечень ведётся на уровне типов, а доступ к ним — по значению.

use std::marker::PhantomData;

use crate::config::Config;
use crate::names::same_name;
use crate::node::{Field, Node, Shape, Unbuilt, section_entries};
use crate::path::Path;
use crate::problems::Problems;
use crate::raw::{Raw, RawKey};
use crate::source::{self, Loaded, Source};
use crate::validate::Report;

/// Расширение принадлежит хозяину: только его хозяин может подключить секцию.
pub trait ExtraSection: Config {
    /// Конфигурация, которой принадлежит секция.
    type Host: Config;
}

/// Перечень расширений на уровне типов: `()`, `(Option<SqlConfig>, ())`,
/// `(Option<MqConfig>, (Option<SqlConfig>, ()))`.
pub trait Extras: Sized + Default {
    /// Обходит расширения: ключ, описание и значение.
    fn each<'a>(&'a self, visit: &mut dyn FnMut(&'static str, &'static str, &'a dyn Node));

    /// Обходит расширения, открывая значения для изменения.
    fn each_mut<'a>(
        &'a mut self,
        visit: &mut dyn FnMut(&'static str, &'static str, &'a mut (dyn Node + 'a)),
    );
}

impl Extras for () {
    fn each<'a>(&'a self, _visit: &mut dyn FnMut(&'static str, &'static str, &'a dyn Node)) {}

    fn each_mut<'a>(
        &'a mut self,
        _visit: &mut dyn FnMut(&'static str, &'static str, &'a mut (dyn Node + 'a)),
    ) {
    }
}

impl<X: ExtraSection, E: Extras> Extras for (Option<X>, E) {
    fn each<'a>(&'a self, visit: &mut dyn FnMut(&'static str, &'static str, &'a dyn Node)) {
        visit(X::KEY, X::DOC, &self.0);
        self.1.each(visit);
    }

    fn each_mut<'a>(
        &'a mut self,
        visit: &mut dyn FnMut(&'static str, &'static str, &'a mut (dyn Node + 'a)),
    ) {
        visit(X::KEY, X::DOC, &mut self.0);
        self.1.each_mut(visit);
    }
}

/// Конфигурация `H` вместе с подключёнными секциями-расширениями `E`. Расширения читаются из тех же
/// источников, что и хозяин, и лежат в его секции.
///
/// Расширение необязательно: оно равно `None`, пока его секция не встретится в источниках или пока
/// ей не задан `~`. Отсутствующее расширение — выключенный модуль.
#[derive(Debug, Clone)]
pub struct Extensible<H, E> {
    /// Хозяин.
    pub host: H,
    /// Расширения в порядке, обратном подключению: первое подключённое — снаружи.
    pub extras: E,
}

impl<H: Config, E: Extras> Default for Extensible<H, E> {
    fn default() -> Self {
        Self {
            host: H::default(),
            extras: E::default(),
        }
    }
}

impl<H: Config, E: Extras> Config for Extensible<H, E> {
    const NAME: &'static str = H::NAME;
    const KEY: &'static str = H::KEY;
    const DOC: &'static str = H::DOC;
}

impl<H: Config, E: Extras> Node for Extensible<H, E> {
    fn read(raw: &Raw, path: &Path, problems: &mut Problems) -> Result<Self, Unbuilt> {
        let mut value = Self::default();
        Self::overlay(&mut value, raw, path, problems)?;
        Ok(value)
    }

    fn overlay(&mut self, raw: &Raw, path: &Path, problems: &mut Problems) -> Result<(), Unbuilt> {
        let Some(entries) = section_entries(raw, path, problems) else {
            return Err(Unbuilt);
        };
        // Ключи расширений уходят расширениям, остальные — хозяину.
        let mut own: Vec<(RawKey, Raw)> = Vec::new();
        for (key, item) in entries {
            let mut claimed = false;
            self.extras.each_mut(&mut |name, _, extra| {
                if !claimed && same_name(name, key.text()) {
                    claimed = true;
                    extra.overlay(item, &path.field(name), problems).ok();
                }
            });
            if !claimed {
                own.push((key.clone(), item.clone()));
            }
        }
        if !own.is_empty() {
            let rest = Raw::mapping(own, raw.mark().clone());
            H::overlay(&mut self.host, &rest, path, problems)?;
        }
        Ok(())
    }

    fn empty() -> Option<Self> {
        Some(Self::default())
    }

    fn fill(&mut self) {
        self.host.fill();
        self.extras.each_mut(&mut |_, _, extra| extra.fill());
    }

    fn check(&self, path: &Path, problems: &mut Problems) {
        // Хозяин проверяется своим методом — с обязательными полями и собственной проверкой;
        // по общей форме обходились бы только его поля. Расширения проверяются каждое своим.
        self.host.check(path, problems);
        self.extras
            .each(&mut |name, _, extra| extra.check(&path.field(name), problems));
    }

    fn shape(&self) -> Shape<'_> {
        let fields = match self.host.shape() {
            Shape::Section(fields) => fields,
            _ => Vec::new(),
        };
        let mut fields = fields;
        self.extras.each(&mut |name, doc, node| {
            // Расширение необязательно: без его секции соответствующий модуль выключен.
            fields.push(Field {
                name,
                doc,
                obsolete: None,
                required: false,
                node,
            })
        });
        Shape::Section(fields)
    }
}

/// Конфигурация, которую можно собирать с секциями-расширениями.
pub trait ExtensibleConfig: Config + Sized {
    /// Начинает сборку: `Host::open(&source).with::<SqlConfig>().load()`.
    fn open(source: &Source) -> Opening<'_, Self, ()> {
        Opening {
            source,
            list: PhantomData,
        }
    }
}

impl<T: Config> ExtensibleConfig for T {}

/// Сборка без перекрёстной проверки: расширения подключаются по одному.
pub struct Opening<'a, H: Config, E = ()> {
    source: &'a Source,
    list: PhantomData<fn() -> (H, E)>,
}

impl<'a, H: Config, E: Extras> Opening<'a, H, E> {
    /// Подключает секцию-расширение.
    pub fn with<X: ExtraSection<Host = H>>(self) -> Opening<'a, H, (Option<X>, E)> {
        Opening {
            source: self.source,
            list: PhantomData,
        }
    }

    /// Задаёт перекрёстную проверку хозяина и расширений; после этого расширения не подключаются.
    pub fn checking(
        self,
        checker: impl Fn(&Extensible<H, E>, &mut Report<'_>) + 'a,
    ) -> Checked<'a, H, E> {
        Checked {
            opening: self,
            checker: Box::new(checker),
        }
    }

    /// Читает и проверяет.
    pub fn load(self) -> Result<Loaded<Extensible<H, E>>, Problems> {
        source::read(self.source, |_, _| {})
    }
}

/// Перекрёстная проверка хозяина и расширений.
type Checker<'a, H, E> = Box<dyn Fn(&Extensible<H, E>, &mut Report<'_>) + 'a>;

/// Сборка с перекрёстной проверкой.
pub struct Checked<'a, H: Config, E = ()> {
    opening: Opening<'a, H, E>,
    checker: Checker<'a, H, E>,
}

impl<H: Config, E: Extras> Checked<'_, H, E> {
    /// Читает и проверяет: сначала каждую секцию, затем перекрёстно.
    pub fn load(self) -> Result<Loaded<Extensible<H, E>>, Problems> {
        let checker = self.checker;
        source::read(self.opening.source, move |value, problems| {
            checker(value, &mut Report::new(&Path::new(), problems));
        })
    }
}
