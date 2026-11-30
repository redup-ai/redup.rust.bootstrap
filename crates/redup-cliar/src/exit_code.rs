//! Коды выхода утилиты.

/// Код завершения процесса.
///
/// Значения совпадают с принятыми у утилит платформы: 0 — успех, 1 — нет или неизвестна команда,
/// 2 — ошибка пользователя, 3 — внутренняя ошибка, 130 — принудительный выход по второму SIGINT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitCode {
    /// Команда выполнена.
    Success = 0,
    /// Команда не указана или не найдена.
    Command = 1,
    /// Ошибка пользователя: аргументы, значения, состояние среды.
    Usage = 2,
    /// Внутренняя ошибка утилиты.
    Internal = 3,
    /// Принудительное завершение по повторному SIGINT.
    Interrupted = 130,
}

impl ExitCode {
    /// Числовой код завершения.
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Завершить процесс с этим кодом.
    pub fn exit_process(self) -> ! {
        std::process::exit(self.code());
    }
}

impl From<ExitCode> for i32 {
    fn from(code: ExitCode) -> Self {
        code.code()
    }
}
