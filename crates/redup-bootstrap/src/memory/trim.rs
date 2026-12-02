//! Возврат неиспользуемой памяти операционной системе.
//!
//! `malloc_trim` заставляет glibc вернуть системе свободные страницы кучи. Живые выделения
//! не затрагиваются, поэтому операцию можно выполнять на ходу — по запросу диагностики.
//! На других платформах операция недоступна.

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
/// `None` — платформа не на glibc: операция недоступна.
#[cfg(target_env = "gnu")]
#[allow(unsafe_code)]
pub(crate) fn trim() -> Option<Trim> {
    let before = super::resident_bytes();
    let started = std::time::Instant::now();
    // SAFETY: `malloc_trim` — функция glibc; освобождение неиспользуемой памяти безопасно
    // и не влияет на живые выделения.
    unsafe {
        libc::malloc_trim(0);
    }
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

#[cfg(not(target_env = "gnu"))]
pub(crate) fn trim() -> Option<Trim> {
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::trim;

    #[test]
    fn trimming_returns_a_result_on_glibc() {
        if cfg!(target_env = "gnu") {
            let result = trim().expect("glibc supports trimming");
            println!(
                "trim collected {} bytes in {:?}",
                result.collected_bytes(),
                result.elapsed()
            );
        }
    }
}
