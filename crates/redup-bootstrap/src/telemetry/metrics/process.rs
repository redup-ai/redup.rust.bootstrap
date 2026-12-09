//! Показатели процесса из `/proc`: время процессора, момент старта, потоки и дескрипторы.

use std::time::Duration;

/// Число тактов счёта времени в секунду: ядро Linux считает время процесса в сотых долях секунды.
const CLOCK_TICKS: u64 = 100;

/// Показатели процесса на момент чтения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Process {
    /// Время процессора с момента старта процесса: пользователя и системы.
    pub(crate) cpu: Duration,
    /// Время процессора в пользовательском режиме с момента старта процесса.
    pub(crate) cpu_user: Duration,
    /// Время процессора в режиме ядра с момента старта процесса.
    pub(crate) cpu_system: Duration,
    /// Момент старта процесса, в секундах с начала эпохи.
    pub(crate) started_at: u64,
    /// Число потоков, если известно.
    pub(crate) threads: Option<u64>,
    /// Число открытых файловых дескрипторов, если известно.
    pub(crate) open_fds: Option<u64>,
    /// Мягкий предел открытых файловых дескрипторов, если известен.
    pub(crate) max_fds: Option<u64>,
}

impl Process {
    /// Читает показатели текущего процесса. `None`, если основные файлы `/proc` недоступны или не
    /// разобрались — тогда показатели не публикуются. Потоки и дескрипторы читаются отдельно: их
    /// отсутствие не отменяет остальные показатели.
    pub(crate) fn read() -> Option<Self> {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        let (user, system, started) = parse_stat(&stat)?;
        let stat_all = std::fs::read_to_string("/proc/stat").ok()?;
        let boot = boot_time(&stat_all)?;
        let ticks = user.checked_add(system)?;
        let threads = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| parse_threads(&status));
        let max_fds = std::fs::read_to_string("/proc/self/limits")
            .ok()
            .and_then(|limits| parse_max_fds(&limits));
        Some(Self {
            cpu: from_ticks(ticks),
            cpu_user: from_ticks(user),
            cpu_system: from_ticks(system),
            started_at: boot.checked_add(started / CLOCK_TICKS)?,
            threads,
            open_fds: open_fds(),
            max_fds,
        })
    }
}

/// Длительность по числу тактов счёта времени.
fn from_ticks(ticks: u64) -> Duration {
    Duration::from_secs_f64(ticks as f64 / CLOCK_TICKS as f64)
}

/// Число открытых дескрипторов: записи `/proc/self/fd`. Сама открытая для чтения директория входит
/// в список, поэтому единица вычитается.
fn open_fds() -> Option<u64> {
    let count = std::fs::read_dir("/proc/self/fd")
        .ok()?
        .filter_map(Result::ok)
        .count();
    u64::try_from(count.saturating_sub(1)).ok()
}

/// Число потоков из `/proc/self/status`: строка `Threads:`.
pub(crate) fn parse_threads(status: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Threads:")?.trim().parse().ok())
}

/// Мягкий предел открытых файловых дескрипторов из `/proc/self/limits`: строка `Max open files`.
/// `unlimited` предела не даёт.
pub(crate) fn parse_max_fds(limits: &str) -> Option<u64> {
    let line = limits
        .lines()
        .find(|line| line.starts_with("Max open files"))?;
    line.split_whitespace().nth(3)?.parse().ok()
}

/// Разбирает `/proc/self/stat`: время пользователя (поле 14), системы (поле 15) и момент старта
/// (поле 22), в тактах.
///
/// Второе поле — имя процесса в скобках — может содержать пробелы и скобки, поэтому разбор идёт
/// от последней закрывающей скобки.
pub(crate) fn parse_stat(text: &str) -> Option<(u64, u64, u64)> {
    let rest = text.rsplit_once(')')?.1;
    let fields = rest.split_whitespace();
    // Первое поле после скобок — состояние (поле 3).
    let nth = |distance: usize| fields.clone().nth(distance)?.parse::<u64>().ok();
    let user = nth(11)?;
    let system = nth(12)?;
    let started = nth(19)?;
    Some((user, system, started))
}

/// Разбирает момент загрузки системы из `/proc/stat`: строка `btime`, секунды с начала эпохи.
pub(crate) fn boot_time(text: &str) -> Option<u64> {
    text.lines()
        .find(|line| line.starts_with("btime "))
        .and_then(|line| line["btime".len()..].trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::{Process, boot_time, parse_max_fds, parse_stat, parse_threads};

    /// Образец `/proc/self/stat` службы с пробелом в имени процесса.
    const STAT: &str = "4242 (trial worker) S 1 4242 4242 0 -1 4194304 1234 0 0 0 150 40 0 0 20 0 3 0 987654 120000 5000 18446744073709551615 \n";

    #[test]
    fn cpu_time_and_start_are_read_from_stat() {
        assert_eq!(parse_stat(STAT), Some((150, 40, 987654)));
    }

    #[test]
    fn stat_without_parentheses_is_rejected() {
        assert_eq!(parse_stat("4242 trial S 1"), None);
    }

    #[test]
    fn boot_time_is_read_from_proc_stat() {
        const TEXT: &str = "cpu  10 0 5 1000 0 0 0 0 0 0\ncpu0 5 0 2 500 0 0 0 0 0 0\nbtime 1795815300\nprocesses 1234\n";
        assert_eq!(boot_time(TEXT), Some(1_795_815_300));
        assert_eq!(boot_time("cpu 1 1 1 1"), None);
    }

    #[test]
    fn threads_are_read_from_status() {
        const STATUS: &str = "Name:\ttrial\nVmRSS:\t  12345 kB\nThreads:\t12\n";
        assert_eq!(parse_threads(STATUS), Some(12));
        assert_eq!(parse_threads("Name:\ttrial\n"), None);
    }

    #[test]
    fn soft_limit_of_descriptors_is_read_from_limits() {
        const LIMITS: &str = "Limit                     Soft Limit           Hard Limit           Units\nMax open files            1048576              1048576              files\n";
        assert_eq!(parse_max_fds(LIMITS), Some(1_048_576));
        const UNLIMITED: &str =
            "Max open files            unlimited            unlimited            files\n";
        assert_eq!(parse_max_fds(UNLIMITED), None);
        assert_eq!(parse_max_fds("Max processes 1 2 processes"), None);
    }

    #[test]
    fn process_read_is_consistent_with_the_clock() {
        // Файлы доступны в Linux; тест ничего не предполагает о значениях, кроме роста.
        let first = Process::read().expect("the process statistics are readable");
        let busy: u64 = (0u64..2_000_000).map(|value| value.wrapping_mul(3)).sum();
        let second = Process::read().expect("the process statistics are readable");
        assert!(busy > 0);
        assert!(second.cpu >= first.cpu);
        assert_eq!(second.cpu, second.cpu_user + second.cpu_system);
        assert!(second.cpu_user >= first.cpu_user);
        assert!(second.cpu_system >= first.cpu_system);
        assert_eq!(second.started_at, first.started_at);
        assert!(second.started_at > 1_700_000_000);
        assert!(first.threads.is_some_and(|threads| threads >= 1));
        assert!(first.open_fds.is_some_and(|fds| fds >= 1));
        assert!(first.max_fds.is_some_and(|fds| fds > 0));
    }
}
