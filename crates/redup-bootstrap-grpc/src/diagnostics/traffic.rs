//! Нагрузка проверки трафика: сжимаемая и случайная, с повторным использованием буфера.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use bytes::Bytes;
use tonic::Status;

/// Начальное состояние генератора случайной нагрузки; тот же seed у `bt traffic`.
const RANDOM_SEED: u32 = 1;
/// Байт сжимаемой нагрузки.
const COMPRESSIBLE_BYTE: u8 = 42;

/// Кэш нагрузок проверки трафика.
///
/// Сжимаемая и случайная нагрузки держатся слабыми ссылками и не смешиваются: сборка мусора
/// освобождает буфер, и следующая проверка создаёт его заново. Это делает диагностику памяти
/// осмысленной.
#[derive(Debug, Default)]
pub struct TrafficPayloads {
    compressible: Mutex<Weak<Vec<u8>>>,
    random: Mutex<Weak<Vec<u8>>>,
}

impl TrafficPayloads {
    /// Пустой кэш.
    pub fn new() -> Self {
        Self::default()
    }

    /// Нагрузка заданного размера.
    ///
    /// # Ошибки
    ///
    /// [`Status`] с кодом `RESOURCE_EXHAUSTED` — память под нагрузку не выделилась.
    pub fn payload(&self, size: u32, compressible: bool) -> Result<Bytes, Status> {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if size == 0 {
            return Ok(Bytes::new());
        }
        let slot = if compressible {
            &self.compressible
        } else {
            &self.random
        };
        let mut cached = lock(slot);
        if let Some(buffer) = cached.upgrade()
            && buffer.len() >= size
        {
            return Ok(Bytes::copy_from_slice(&buffer[..size]));
        }
        let buffer = Arc::new(build(size, compressible)?);
        *cached = Arc::downgrade(&buffer);
        tracing::info!(size, compressible, "a weak traffic payload is created");
        Ok(Bytes::copy_from_slice(&buffer[..size]))
    }
}

/// Собрать нагрузку: все байты `42` либо псевдослучайные с постоянным зерном.
fn build(size: usize, compressible: bool) -> Result<Vec<u8>, Status> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(size).map_err(|_| {
        Status::resource_exhausted(format!(
            "Cannot allocate {size} bytes for the traffic payload."
        ))
    })?;
    if compressible {
        buffer.resize(size, COMPRESSIBLE_BYTE);
    } else {
        let mut state = RANDOM_SEED;
        for _ in 0..size {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            buffer.push((state & 0xff) as u8);
        }
    }
    Ok(buffer)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::TrafficPayloads;

    #[test]
    fn sizes_are_exact() {
        let payloads = TrafficPayloads::new();
        for size in [1, 10, 1024] {
            assert_eq!(
                payloads.payload(size, true).expect("a payload").len(),
                size as usize
            );
            assert_eq!(
                payloads.payload(size, false).expect("a payload").len(),
                size as usize
            );
        }
        assert!(payloads.payload(0, true).expect("a payload").is_empty());
    }

    #[test]
    fn compressible_and_random_payloads_differ() {
        let payloads = TrafficPayloads::new();
        let compressible = payloads.payload(64, true).expect("a payload");
        let random = payloads.payload(64, false).expect("a payload");
        assert!(compressible.iter().all(|byte| *byte == 42));
        assert!(random.iter().any(|byte| *byte != 42));
        // Повторный запрос того же размера отдаёт те же байты.
        assert_eq!(random, payloads.payload(64, false).expect("a payload"));
    }

    #[test]
    fn a_smaller_request_reuses_the_buffer() {
        let payloads = TrafficPayloads::new();
        let large = payloads.payload(128, false).expect("a payload");
        let small = payloads.payload(16, false).expect("a payload");
        assert_eq!(small.as_ref(), &large[..16]);
    }
}
