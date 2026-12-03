//! Настройка аллокатора: порог mmap системного glibc или выбор mimalloc.
//!
//! glibc поднимает порог mmap динамически: после нескольких освобождённых крупных блоков
//! он доходит до 32 МиБ, и буферы в единицы мегабайт остаются в куче, а не возвращаются
//! операционной системе. Явный вызов `mallopt` фиксирует порог: выделения выше него идут
//! через mmap и освобождаются сразу.
//!
//! При сборке с возможностью `allocator-mimalloc` порог mmap не применяется: памятью
//! управляет mimalloc, а возврат выполняет `mi_collect` в модуле [`super::trim`].
//!
//! Настройка glibc действует только на этой платформе; на других вызов пропускается.

use std::ffi::c_int;

/// Итог настройки порога mmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tuning {
    /// Порог применён.
    Applied {
        /// Действующий порог в байтах.
        threshold: u64,
    },
    /// Настройка выключена: значения нет или оно нулевое.
    Disabled,
    /// Платформа не на glibc: настройка недоступна.
    Unsupported,
    /// Служба собрана с mimalloc: порог mmap к нему не применяется.
    Mimalloc,
    /// Значение не помещается в предел аллокатора.
    TooLarge {
        /// Заданный порог в байтах.
        threshold: u64,
    },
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
            Self::Disabled => {
                tracing::debug!("the system allocator mmap threshold is left unchanged");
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
            Self::TooLarge { threshold } => {
                tracing::warn!(
                    threshold,
                    "the system allocator mmap threshold is not applied: the value is too large"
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

/// Применяет порог mmap к системному аллокатору.
///
/// `None` и ноль означают «не трогать настройку аллокатора». После успешной установки
/// неиспользуемая память один раз возвращается операционной системе.
pub(crate) fn tune(mmap_threshold: Option<u64>) -> Tuning {
    if cfg!(feature = "allocator-mimalloc") {
        return Tuning::Mimalloc;
    }
    let Some(threshold) = mmap_threshold.filter(|value| *value > 0) else {
        return Tuning::Disabled;
    };
    if !cfg!(target_env = "gnu") {
        return Tuning::Unsupported;
    }
    let Ok(value) = c_int::try_from(threshold) else {
        return Tuning::TooLarge { threshold };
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
    use super::{Tuning, tune};

    #[cfg(not(feature = "allocator-mimalloc"))]
    #[test]
    fn threshold_is_applied_on_glibc() {
        if cfg!(target_env = "gnu") {
            assert_eq!(
                tune(Some(2 * 1024 * 1024)),
                Tuning::Applied {
                    threshold: 2 * 1024 * 1024
                }
            );
        }
    }

    #[cfg(not(feature = "allocator-mimalloc"))]
    #[test]
    fn null_and_zero_disable_the_threshold() {
        assert_eq!(tune(None), Tuning::Disabled);
        assert_eq!(tune(Some(0)), Tuning::Disabled);
    }

    #[cfg(feature = "allocator-mimalloc")]
    #[test]
    fn mimalloc_is_reported() {
        assert_eq!(tune(Some(2 * 1024 * 1024)), Tuning::Mimalloc);
        assert_eq!(tune(None), Tuning::Mimalloc);
    }

    #[cfg(all(not(feature = "allocator-mimalloc"), target_env = "gnu"))]
    #[test]
    fn value_above_the_allocator_limit_is_rejected() {
        // i32::MAX + 1: значение уже не помещается в параметр `c_int`.
        let too_large = 2_147_483_648;
        assert_eq!(
            tune(Some(too_large)),
            Tuning::TooLarge {
                threshold: too_large
            }
        );
    }

    #[cfg(all(not(feature = "allocator-mimalloc"), not(target_env = "gnu")))]
    #[test]
    fn tuning_is_unsupported_off_glibc() {
        assert_eq!(tune(Some(2 * 1024 * 1024)), Tuning::Unsupported);
    }
}
