//! Настройка аллокатора: порог mmap системного glibc или выбор mimalloc.
//!
//! glibc поднимает порог mmap динамически: после нескольких освобождённых крупных блоков
//! он доходит до 32 МиБ, и буферы в единицы мегабайт остаются в куче, а не возвращаются
//! операционной системе. По умолчанию платформа фиксирует порог 2 МиБ через `mallopt`:
//! выделения выше него идут через mmap и освобождаются сразу.
//!
//! Стандартная переменная glibc `MALLOC_MMAP_THRESHOLD_` читается при запуске процесса.
//! Если она задана, платформа не перекрывает её значением по умолчанию: порог остаётся
//! таким, каким его установила glibc.
//!
//! При сборке с возможностью `allocator-mimalloc` порог mmap не применяется: памятью
//! управляет mimalloc, а возврат выполняет `mi_collect` в модуле [`super::trim`].

use std::ffi::c_int;

/// Переменная glibc с порогом mmap.
const MMAP_THRESHOLD_ENV: &str = "MALLOC_MMAP_THRESHOLD_";

/// Порог mmap по умолчанию: 2 МиБ.
const DEFAULT_MMAP_THRESHOLD: u64 = 2 * 1024 * 1024;

/// Итог настройки порога mmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tuning {
    /// Порог применён.
    Applied {
        /// Действующий порог в байтах.
        threshold: u64,
    },
    /// Порог задан переменной окружения; платформа его не перекрывает.
    Environment,
    /// Платформа не на glibc: настройка недоступна.
    Unsupported,
    /// Служба собрана с mimalloc: порог mmap к нему не применяется.
    Mimalloc,
    /// Аллокатор отклонил значение.
    Failed {
        /// Заданный порог в байтах.
        threshold: u64,
    },
}

impl Tuning {
    /// Записывает итог настройки в журнал.
    pub(crate) fn report(self) {
        match self {
            Self::Applied { threshold } => {
                tracing::info!(threshold, "the system allocator mmap threshold is applied");
            }
            Self::Environment => {
                tracing::info!(
                    "MALLOC_MMAP_THRESHOLD_ is set; the system allocator mmap threshold is left unchanged"
                );
            }
            Self::Unsupported => {
                tracing::debug!(
                    "the system allocator mmap threshold is not applied: the platform is not glibc"
                );
            }
            Self::Mimalloc => {
                tracing::info!(
                    "the mimalloc backend is enabled; the mmap threshold is not applied"
                );
            }
            Self::Failed { threshold } => {
                tracing::warn!(
                    threshold,
                    "the system allocator mmap threshold is not applied: the allocator refused it"
                );
            }
        }
    }
}

/// Настраивает порог mmap системного аллокатора.
///
/// При заданной `MALLOC_MMAP_THRESHOLD_` порог не меняется: glibc уже применила значение
/// переменной при запуске процесса. Иначе устанавливается 2 МиБ и неиспользуемая память
/// один раз возвращается операционной системе.
pub(crate) fn tune() -> Tuning {
    tune_with(std::env::var_os(MMAP_THRESHOLD_ENV).is_some())
}

/// Применяет порог mmap с учётом наличия переменной окружения.
fn tune_with(environment: bool) -> Tuning {
    if cfg!(feature = "allocator-mimalloc") {
        return Tuning::Mimalloc;
    }
    if !cfg!(target_env = "gnu") {
        return Tuning::Unsupported;
    }
    if environment {
        return Tuning::Environment;
    }
    let threshold = DEFAULT_MMAP_THRESHOLD;
    let Ok(value) = c_int::try_from(threshold) else {
        return Tuning::Failed { threshold };
    };
    if apply(value).is_none() {
        return Tuning::Failed { threshold };
    }
    Tuning::Applied { threshold }
}

/// Устанавливает порог mmap и возвращает неиспользуемую память системе.
#[cfg(target_env = "gnu")]
#[allow(unsafe_code)]
fn apply(threshold: c_int) -> Option<()> {
    // SAFETY: `mallopt` — функция glibc; параметр `M_MMAP_THRESHOLD` и значение в пределах
    // `c_int` допустимы. Вызов не удерживает указателей и не обращается к памяти Rust.
    let applied = unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, threshold) } != 0;
    if !applied {
        return None;
    }
    // SAFETY: `malloc_trim` — функция glibc; освобождение неиспользуемой памяти безопасно
    // и не влияет на живые выделения.
    unsafe {
        libc::malloc_trim(0);
    }
    Some(())
}

#[cfg(not(target_env = "gnu"))]
fn apply(_threshold: c_int) -> Option<()> {
    None
}

#[cfg(test)]
mod tests {
    use super::{Tuning, tune_with};

    #[cfg(all(not(feature = "allocator-mimalloc"), target_env = "gnu"))]
    #[test]
    fn default_threshold_is_applied() {
        assert_eq!(
            tune_with(false),
            Tuning::Applied {
                threshold: super::DEFAULT_MMAP_THRESHOLD
            }
        );
    }

    #[cfg(all(not(feature = "allocator-mimalloc"), target_env = "gnu"))]
    #[test]
    fn environment_is_respected() {
        assert_eq!(tune_with(true), Tuning::Environment);
    }

    #[cfg(feature = "allocator-mimalloc")]
    #[test]
    fn mimalloc_is_reported() {
        assert_eq!(tune_with(false), Tuning::Mimalloc);
        assert_eq!(tune_with(true), Tuning::Mimalloc);
    }

    #[cfg(all(not(feature = "allocator-mimalloc"), not(target_env = "gnu")))]
    #[test]
    fn tuning_is_unsupported_off_glibc() {
        assert_eq!(tune_with(false), Tuning::Unsupported);
        assert_eq!(tune_with(true), Tuning::Unsupported);
    }
}
