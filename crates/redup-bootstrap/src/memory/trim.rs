//! Возврат неиспользуемой памяти операционной системе.
//!
//! По умолчанию используется glibc: `malloc_trim` возвращает системе свободные страницы кучи.
//! При сборке с возможностью `allocator-mimalloc` вызывается `mi_collect` mimalloc, а на glibc
//! дополнительно `malloc_trim` — C-библиотеки могут выделять память мимо глобального
//! аллокатора Rust. Живые выделения не затрагиваются, поэтому операцию можно выполнять
//! на ходу — по запросу диагностики.

use std::time::Duration;

/// Результат возврата памяти.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Trim {
    collected_bytes: u64,
    elapsed: Duration,
}

impl Trim {
    /// Сколько байт резидентной памяти вернулось системе.
    pub(crate) fn collected_bytes(&self) -> u64 {
        self.collected_bytes
    }

    /// Сколько времени заняла операция.
    pub(crate) fn elapsed(&self) -> Duration {
        self.elapsed
    }
}

/// Возвращает неиспользуемую память аллокатора операционной системе.
///
/// `None` — аллокатор не умеет возвращать память: платформа не на glibc и собрана без mimalloc.
#[cfg(any(feature = "allocator-mimalloc", target_env = "gnu"))]
pub(crate) fn trim() -> Option<Trim> {
    let before = super::resident_bytes();
    let started = std::time::Instant::now();
    release();
    let elapsed = started.elapsed();
    let collected_bytes = before
        .zip(super::resident_bytes())
        .map_or(0, |(before, after)| before.saturating_sub(after));
    tracing::debug!(
        collected_bytes,
        "the unused allocator memory is returned to the operating system"
    );
    Some(Trim {
        collected_bytes,
        elapsed,
    })
}

#[cfg(all(not(feature = "allocator-mimalloc"), not(target_env = "gnu")))]
pub(crate) fn trim() -> Option<Trim> {
    None
}

/// Освобождает неиспользуемую память mimalloc и glibc.
#[cfg(feature = "allocator-mimalloc")]
#[allow(unsafe_code)]
fn release() {
    // SAFETY: `mi_collect` — функция mimalloc; принудительный сбор свободных страниц безопасен
    // и не затрагивает живые выделения.
    unsafe {
        libmimalloc_sys::mi_collect(true);
    }
    // C-библиотеки могут выделять память через glibc, даже когда Rust использует mimalloc.
    #[cfg(target_env = "gnu")]
    // SAFETY: `malloc_trim` — функция glibc; освобождение неиспользуемой памяти безопасно
    // и не влияет на живые выделения.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Возвращает неиспользуемую память glibc операционной системе.
#[cfg(all(not(feature = "allocator-mimalloc"), target_env = "gnu"))]
#[allow(unsafe_code)]
fn release() {
    // SAFETY: `malloc_trim` — функция glibc; освобождение неиспользуемой памяти безопасно
    // и не влияет на живые выделения.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::trim;

    #[test]
    fn trimming_returns_a_result_when_supported() {
        if cfg!(feature = "allocator-mimalloc") || cfg!(target_env = "gnu") {
            let result = trim().expect("the allocator supports trimming");
            println!(
                "trim collected {} bytes in {:?}",
                result.collected_bytes(),
                result.elapsed()
            );
        } else {
            assert!(trim().is_none());
        }
    }
}
