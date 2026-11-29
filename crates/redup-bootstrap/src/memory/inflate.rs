//! Занятие памяти до заданного предела безопасным кодом.
//!
//! Процесс занимает память порциями — `Vec::try_reserve_exact` с заполнением нулями, чтобы
//! страницы стали резидентными, — пока резидентное использование не достигнет предела. Работа
//! идёт в отдельном потоке, чтобы не блокировать среду исполнения; асинхронная функция лишь
//! ждёт результат и остаётся отменяемой.

use crate::memory::resident_bytes;

/// Размер первой порции занятия памяти: 64 МиБ.
const START_CHUNK_BYTES: usize = 64 * 1024 * 1024;

/// Минимальная порция занятия памяти: 4 КиБ.
const MIN_CHUNK_BYTES: usize = 4 * 1024;

/// Ошибка занятия памяти.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InflateError {
    /// Отказ выделения даже минимальной порции раньше, чем достигнут предел.
    Allocation {
        /// Размер порции, которую не удалось выделить, байт.
        attempted: usize,
    },
    /// Фоновая задача прервана до завершения.
    Join(String),
}

impl std::fmt::Display for InflateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Allocation { attempted } => {
                write!(
                    f,
                    "failed to allocate even the minimum memory chunk of {attempted} bytes before reaching the limit"
                )
            }
            Self::Join(reason) => {
                write!(
                    f,
                    "memory inflation background task was terminated: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for InflateError {}

/// Занимает память порциями до заданного предела `limit` (байт), удерживая
/// каждую порцию, пока резидентное использование процесса не достигнет предела.
///
/// Порядок работы:
/// - перед началом в журнал пишется `info` с пределом и текущим использованием;
/// - если `limit` не больше текущего использования, память не занимается,
///   возвращается успех — занимать нечего;
/// - если текущее использование неизвестно (не читается `/proc/self/status`),
///   занятие всё равно выполняется: порции выделяются, пока не откажет
///   выделение, — по смыслу механизма процесс обречён и должен быть снят ядром;
/// - порция начинается с 64 МиБ и уменьшается вдвое при отказе выделения до
///   минимальной порции 4 КиБ; порция сверх остатка до предела не выделяется;
/// - если выделить не удаётся даже минимальную порцию раньше, чем достигнут
///   предел, возвращается [`InflateError::Allocation`].
///
/// Занятие выполняется в отдельном потоке (`spawn_blocking`) и не блокирует
/// среду исполнения. Ожидание отменяемо, однако уже запущенный фоновый поток
/// при отмене не прерывается — он дорабатывает до предела; по смыслу механизма
/// это допустимо: процесс, запустивший апоптоз, и так обречён.
///
/// Возврат `Ok(())` означает, что предел достигнут, а процесс уцелел: занятая память
/// удерживается до конца процесса, и вызывающая сторона может занять ещё. Обычно возврата не
/// бывает — ядро снимает процесс при пересечении предела контейнера ещё во время занятия.
pub(crate) async fn inflate(limit: u64) -> Result<(), InflateError> {
    let current = resident_bytes();
    if let Some(resident) = current
        && resident >= limit
    {
        tracing::info!(
            limit,
            resident,
            "memory inflation is skipped: the process is already at or above the limit"
        );
        return Ok(());
    }
    match current {
        Some(resident) => {
            tracing::info!(limit, resident, "inflating process memory up to the limit")
        }
        None => tracing::info!(
            limit,
            "inflating process memory up to the limit; the current resident usage is unknown"
        ),
    }

    let handle = tokio::task::spawn_blocking(move || inflate_blocking(limit, current));
    match handle.await {
        Ok(result) => result,
        Err(error) => Err(InflateError::Join(error.to_string())),
    }
}

/// Рабочая функция занятия памяти; выполняется в отдельном потоке.
///
/// Хранит все занятые порции в `chunks` до достижения предела. Если текущее
/// использование нечитаемо, порции выделяются до отказа выделения — остановить
/// цикл по пределу нечем; это соответствует назначению механизма.
///
/// Заполнение нулями после резервирования — намеренное: прямое `vec![0u8; size]`
/// аллоцировало бы без обработки отказа, а обработка отказа выделения — суть
/// этой функции, поэтому `clippy::slow_vector_initialization` отключён.
#[allow(clippy::slow_vector_initialization)]
fn inflate_blocking(limit: u64, initial: Option<u64>) -> Result<(), InflateError> {
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut chunk_size = START_CHUNK_BYTES;
    let mut held_bytes: usize = 0;

    let mut usage = initial;
    loop {
        // Свежее измерение на каждой итерации: порции занимают память плавно.
        if let Some(resident) = resident_bytes() {
            usage = Some(resident);
            if resident >= limit {
                tracing::debug!(
                    limit,
                    resident,
                    held = held_bytes,
                    chunks = chunks.len(),
                    "memory inflation reached the limit"
                );
                // Память остаётся занятой до конца процесса.
                std::mem::forget(chunks);
                return Ok(());
            }
        }
        // Порция не превышает остаток до предела, чтобы не перепрыгивать его
        // заметно сильнее одной страницы. При нечитаемом использовании остаток
        // неизвестен — порция берётся целиком.
        let remaining = usage.map_or(chunk_size, |resident| {
            usize::try_from(limit - resident).unwrap_or(chunk_size)
        });
        let size = chunk_size.min(remaining);

        // Слот под описатель порции резервируется заранее, чтобы `push`
        // не мог реаллоцировать список занятых порций.
        chunks
            .try_reserve_exact(1)
            .map_err(|_| InflateError::Allocation { attempted: size })?;
        let mut chunk: Vec<u8> = Vec::new();
        match chunk.try_reserve_exact(size) {
            Ok(()) => {
                // Заполнение нулями переводит выделенные страницы в резидентные.
                chunk.resize(size, 0);
                held_bytes = held_bytes.saturating_add(size);
                chunks.push(chunk);
            }
            Err(_) if chunk_size > MIN_CHUNK_BYTES => {
                chunk_size = (chunk_size / 2).max(MIN_CHUNK_BYTES);
            }
            Err(_) => {
                tracing::warn!(
                    limit,
                    attempted = size,
                    held = held_bytes,
                    "memory inflation failed: even the minimum chunk could not be allocated before reaching the limit"
                );
                return Err(InflateError::Allocation { attempted: size });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // В тестах допускаются expect, разворачивание результата и явный panic:
    // аварийное завершение здесь — штатный способ сообщить об ошибке теста.
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use std::time::Duration;

    use super::inflate;
    use crate::memory::resident_bytes::{resident_bytes, status_field_bytes};

    /// Таймаут дочернего процесса занятия памяти.
    const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

    /// Переменная окружения, отличающая дочерний процесс теста занятия памяти.
    const CHILD_ENV: &str = "APOPTOSIS_TEST_INFLATE_CHILD";

    /// Переменная окружения с объёмом занятия сверх текущего использования в
    /// дочернем процессе теста, байт.
    const CHILD_EXTRA_ENV: &str = "APOPTOSIS_TEST_INFLATE_EXTRA_BYTES";

    /// Объём занятия дочернего процесса сверх текущего использования.
    /// Общий объём занятия в тестах ограничен 64 МиБ; 48 МиБ оставляют запас
    /// на учёт аллокатора.
    const CHILD_EXTRA_BYTES: u64 = 48 * 1024 * 1024;

    /// Допуск на занижение `VmHWM`: hiwater-учёт ядра обновляется лениво,
    /// и пик может быть записан с недочётом (наблюдается ~0,5 МиБ на 48 МиБ).
    const CHILD_HWM_TOLERANCE: u64 = 1024 * 1024;

    /// `inflate` с пределом не выше текущего использования ничего не делает
    /// и возвращает успех.
    #[tokio::test]
    async fn inflate_skips_when_limit_not_above_usage() {
        let Some(resident) = resident_bytes() else {
            // На Linux с /proc использование должно читаться; без него тест неинформативен.
            return;
        };
        assert_eq!(inflate(resident).await, Ok(()));
        assert_eq!(inflate(resident / 2).await, Ok(()));
    }

    /// Тело дочернего процесса: занимает память на заданный объём сверх
    /// текущего и печатает использование до и после. Запускается только
    /// родительским тестом с установленной переменной окружения.
    ///
    /// «После» — пиковое резидентное использование (`VmHWM`): занятые порции
    /// освобождаются к моменту возврата `inflate`, поэтому текущее
    /// использование после возврата возвращается к исходному, а пик остаётся.
    /// В рабочем сценарии возврата из `inflate` не бывает вовсе — процесс
    /// снимается ядром при пересечении предела контейнера.
    #[tokio::test]
    #[ignore = "запускается только как дочерний процесс теста inflate_grows_resident_in_subprocess"]
    async fn inflate_child_stub() {
        if std::env::var(CHILD_ENV).as_deref() != Ok("1") {
            // Ручной запуск без пометки дочернего процесса ничего не делает.
            return;
        }
        let extra: u64 = std::env::var(CHILD_EXTRA_ENV)
            .map_err(|error| format!("env {CHILD_EXTRA_ENV} is missing: {error}"))
            .and_then(|text| {
                text.parse::<u64>()
                    .map_err(|error| format!("env {CHILD_EXTRA_ENV} is not a number: {error}"))
            })
            .expect("child process arguments are prepared by the parent test");
        let before = resident_bytes().expect("child process reads resident usage");
        let limit = before + extra;
        let result = tokio::time::timeout(std::time::Duration::from_secs(60), inflate(limit))
            .await
            .expect("child process inflation finishes within the timeout");
        let status = std::fs::read_to_string(crate::memory::resident_bytes::STATUS_PATH)
            .expect("child process reads the status file");
        let after = status_field_bytes(&status, "VmHWM:")
            .expect("child process reads the peak resident usage");
        println!("APOPTOSIS_BEFORE={before}");
        println!("APOPTOSIS_AFTER={after}");
        assert_eq!(result, Ok(()), "child inflation must succeed");
        assert!(
            after >= limit.saturating_sub(CHILD_HWM_TOLERANCE),
            "peak resident usage must reach the limit {limit}: before={before}, after={after}"
        );
    }

    /// Занятие памяти проверяется в дочернем процессе: тест перезапускает
    /// собственный исполняемый файл с игнорируемым тестом-заглушкой и
    /// проверяет, что резидентное использование выросло не меньше заданного
    /// объёма, а код выхода дочернего процесса нулевой.
    #[test]
    fn inflate_grows_resident_in_subprocess() {
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("the test binary path is always available");
        };
        // Полное имя теста-заглушки собирается из пути модуля, чтобы файл
        // не зависел от того, куда перенесён (crate::memory основного крейта).
        // module_path!() содержит имя крейта первым сегментом, а фильтр теста —
        // нет, поэтому префикс отрезается.
        let full = concat!(module_path!(), "::inflate_child_stub");
        let crate_prefix = concat!(env!("CARGO_CRATE_NAME"), "::");
        let child_test = full.strip_prefix(crate_prefix).unwrap_or(full);
        let mut child = std::process::Command::new(exe)
            .arg(child_test)
            .args(["--exact", "--ignored", "--nocapture"])
            .env(CHILD_ENV, "1")
            .env(CHILD_EXTRA_ENV, CHILD_EXTRA_BYTES.to_string())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("child test process spawns");
        let deadline = std::time::Instant::now() + CHILD_TIMEOUT;
        let status = loop {
            match child.try_wait().expect("child process state is polled") {
                Some(status) => break Some(status),
                None if std::time::Instant::now() >= deadline => break None,
                None => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        };
        let Some(status) = status else {
            let _ = child.kill();
            panic!("child test process did not finish within the deadline");
        };

        let output = child
            .wait_with_output()
            .expect("child process output is collected");
        let stdout = String::from_utf8_lossy(&output.stdout);
        println!("{stdout}");
        println!("{}", String::from_utf8_lossy(&output.stderr));
        assert!(
            status.success(),
            "child test process must exit with code 0: {status:?}"
        );
        let Some(before) = parse_marker(&stdout, "APOPTOSIS_BEFORE=") else {
            panic!("child stdout must contain the APOPTOSIS_BEFORE marker");
        };
        let Some(after) = parse_marker(&stdout, "APOPTOSIS_AFTER=") else {
            panic!("child stdout must contain the APOPTOSIS_AFTER marker");
        };
        assert!(
            after.saturating_sub(before) >= CHILD_EXTRA_BYTES - CHILD_HWM_TOLERANCE,
            "resident usage must grow by at least {CHILD_EXTRA_BYTES} bytes (peak, with accounting tolerance): before={before}, after={after}"
        );
    }

    /// Достаёт число из строки с маркером в выводе дочернего процесса.
    fn parse_marker(stdout: &str, marker: &str) -> Option<u64> {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(marker))
            .and_then(|text| text.trim().parse().ok())
    }
}
