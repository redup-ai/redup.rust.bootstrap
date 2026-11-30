//! Приложение утилиты: регистрация команд, разбор строки, журнал и коды выхода.

use std::ffi::OsString;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::app_meta::AppMeta;
use crate::builtin::VersionArgs;
use crate::command::Command;
use crate::command_entry::CommandEntry;
use crate::command_info::CommandInfo;
use crate::context::Context;
use crate::error::Error;
use crate::exit_code::ExitCode;
use crate::global_args::GlobalArgs;
use crate::interrupt::Interrupt;
use crate::logging::{self, LogHandle, LogSink};
use crate::output::Output;
use crate::registry::Registry;
use crate::runner::CommandFuture;
use crate::terminal::{Capabilities, StreamSink, Terminal, TerminalSink};

/// Приложение утилиты.
///
/// Приложение собирает команды, разбирает аргументы и выбирает код выхода. Оно же поднимает
/// журнал, футер и обработку сигналов. Выполнение требует среды Tokio: сигналы и асинхронные
/// команды опираются на неё.
pub struct App {
    name: String,
    about: String,
    version: String,
    help_header: Option<String>,
    hotkeys: bool,
    entries: Vec<CommandEntry>,
}

impl App {
    /// Новое приложение с встроенной командой `version`.
    pub fn new(
        name: impl Into<String>,
        about: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        let mut app = Self {
            name: name.into(),
            about: about.into(),
            version: version.into(),
            help_header: None,
            hotkeys: true,
            entries: Vec::new(),
        };
        app.push::<VersionArgs>("version", "Show the tool version", false, false);
        app
    }

    /// Вводный блок общего help перед списком команд.
    pub fn help_header(mut self, text: impl Into<String>) -> Self {
        self.help_header = Some(text.into());
        self
    }

    /// Выключить горячие клавиши смены уровня журнала.
    ///
    /// Нужно утилитам, которые сами читают стандартный ввод: слушатель перехватывает клавиши.
    pub fn disable_log_level_hotkeys(mut self) -> Self {
        self.hotkeys = false;
        self
    }

    /// Зарегистрировать команду, видимую в терминале и в каталоге MCP.
    pub fn command<A: Command>(&mut self, name: &'static str, about: &'static str) -> &mut Self {
        self.push::<A>(name, about, true, false);
        self
    }

    /// Зарегистрировать команду, скрытую от каталога MCP.
    pub fn command_hidden<A: Command>(
        &mut self,
        name: &'static str,
        about: &'static str,
    ) -> &mut Self {
        self.push::<A>(name, about, false, false);
        self
    }

    /// Зарегистрировать команду, занимающую стандартный вывод протоколом.
    pub fn command_protocol<A: Command>(
        &mut self,
        name: &'static str,
        about: &'static str,
    ) -> &mut Self {
        self.push::<A>(name, about, false, true);
        self
    }

    /// Описания зарегистрированных команд.
    pub fn commands(&self) -> impl Iterator<Item = &CommandInfo> {
        self.entries.iter().map(|entry| &entry.info)
    }

    /// Выполнить утилиту с аргументами процесса.
    pub async fn run(self) -> ExitCode {
        self.run_with(std::env::args_os().skip(1)).await
    }

    /// Выполнить утилиту с заданными аргументами.
    ///
    /// Аргументы не включают имя программы. Метод требует среды Tokio.
    pub async fn run_with<I, S>(self, args: I) -> ExitCode
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString> + Clone,
    {
        let root = self.build_root();
        let registry = Arc::new(Registry::new(root.clone(), self.entries));
        let argv = std::iter::once(OsString::from(self.name.clone()))
            .chain(args.into_iter().map(Into::into));
        let matches = match root.try_get_matches_from(argv) {
            Ok(matches) => matches,
            Err(error) => return exit_for_parse_error(&error),
        };
        let Some((command_name, leaf)) = matches.subcommand() else {
            return ExitCode::Command;
        };
        let Some(entry) = registry.entry(command_name) else {
            eprintln!("error: unknown command '{command_name}'");
            return ExitCode::Command;
        };
        let protocol = entry.info.protocol;

        let global = GlobalArgs::resolve(&matches, leaf);
        let terminal = Terminal::stdout();
        let footer = !protocol && global.status.unwrap_or(true) && terminal.is_footer_available();
        terminal.set_footer_available(footer);
        let color_capable = if protocol {
            Capabilities::stderr_color_capable()
        } else {
            Capabilities::color_capable()
        };
        let mut config = global.logging;
        config.monochrome = config.monochrome || !color_capable;
        terminal.set_monochrome(config.monochrome);
        let sink: Arc<dyn LogSink> = if protocol {
            Arc::new(StreamSink::new(Output::stderr()))
        } else {
            Arc::new(TerminalSink::new(terminal.clone()))
        };
        logging::configure(config, sink);

        let output = if protocol {
            Output::stderr()
        } else {
            Output::stdout()
        };
        let cancellation = CancellationToken::new();
        let meta = Arc::new(AppMeta::new(
            self.name.clone(),
            self.about.clone(),
            self.version.clone(),
        ));
        let context = Context::new(
            cancellation.clone(),
            output.clone(),
            LogHandle::new(),
            terminal.clone(),
            meta,
            Arc::clone(&registry),
        );
        let interrupt = Arc::new(Interrupt::new(cancellation, terminal.clone()));
        let signals = tokio::spawn(Arc::clone(&interrupt).run());
        let hotkeys = if protocol || !self.hotkeys {
            None
        } else {
            crate::hotkeys::start(LogHandle::new(), Arc::clone(&interrupt), terminal.clone())
        };

        let result = (entry.run)(leaf.clone(), context).await;
        signals.abort();
        drop(hotkeys);
        terminal.restore();
        logging::flush();
        let _ = output.flush();
        match result {
            Ok(()) => ExitCode::Success,
            Err(error) => {
                eprintln!("error: {error}");
                error.exit_code()
            }
        }
    }

    /// Зарегистрировать команду с заданными признаками.
    fn push<A: Command>(
        &mut self,
        name: &'static str,
        about: &'static str,
        visible: bool,
        protocol: bool,
    ) {
        let command = <A as clap::Args>::augment_args(clap::Command::new(name)).about(about);
        self.entries.push(CommandEntry {
            info: CommandInfo {
                name,
                about,
                command,
                visible,
                protocol,
                schema: schema_of::<A>,
            },
            run: run_of::<A>,
        });
    }

    /// Собрать корневую команду `clap`.
    fn build_root(&self) -> clap::Command {
        // Глобальные опции добавляются первыми: `clap` берёт описание команды из структуры
        // аргументов, поэтому имя, описание и версия задаются после.
        let mut root =
            <GlobalArgs as clap::Args>::augment_args(clap::Command::new(self.name.clone()));
        root = root
            .about(self.about.clone())
            .version(self.version.clone())
            .subcommand_required(true);
        if let Some(header) = &self.help_header {
            root = root.before_help(header.clone());
        }
        for entry in &self.entries {
            root = root.subcommand(entry.info.command.clone());
        }
        root
    }
}

/// Код выхода по ошибке разбора командной строки.
fn exit_for_parse_error(error: &clap::Error) -> ExitCode {
    use clap::error::ErrorKind;

    let code = match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => ExitCode::Success,
        ErrorKind::MissingSubcommand | ErrorKind::InvalidSubcommand => ExitCode::Command,
        _ => ExitCode::Usage,
    };
    let _ = error.print();
    code
}

/// Схема аргументов команды.
fn schema_of<A: Command>() -> serde_json::Value {
    schemars::schema_for!(A).to_value()
}

/// Выполнение команды по разобранным аргументам.
fn run_of<A: Command>(matches: clap::ArgMatches, context: Context) -> CommandFuture {
    match <A as clap::FromArgMatches>::from_arg_matches(&matches) {
        Ok(args) => Box::pin(args.run(context)),
        Err(error) => Box::pin(async move {
            Err(Error::internal(format!(
                "arguments were parsed but not bound: {error}"
            )))
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tokio_util::sync::CancellationToken;

    use super::App;
    use crate::app_meta::AppMeta;
    use crate::command::Command;
    use crate::context::Context;
    use crate::error::{Error, Result};
    use crate::logging::LogHandle;
    use crate::output::Output;
    use crate::registry::Registry;
    use crate::terminal::Terminal;

    #[derive(Debug, clap::Args, schemars::JsonSchema)]
    struct EchoArgs {
        /// Текст для печати.
        #[arg(long)]
        text: String,
    }

    impl Command for EchoArgs {
        async fn run(self, context: Context) -> Result<()> {
            context.line(self.text)
        }
    }

    #[derive(Debug, clap::Args, schemars::JsonSchema)]
    struct FailArgs {}

    impl Command for FailArgs {
        async fn run(self, _context: Context) -> Result<()> {
            Err(Error::user("requested failure"))
        }
    }

    fn application() -> App {
        let mut app = App::new("tool", "Проверочная утилита", "1.2.3");
        app.command::<EchoArgs>("echo", "Напечатать текст");
        app.command::<FailArgs>("fail", "Завершиться ошибкой");
        app
    }

    fn context(registry: Arc<Registry>, output: Output) -> Context {
        let (terminal, _buffer) = Terminal::buffer(80, 24, false);
        Context::new(
            CancellationToken::new(),
            output,
            LogHandle::new(),
            terminal,
            Arc::new(AppMeta::new("tool", "Проверочная утилита", "1.2.3")),
            registry,
        )
    }

    #[tokio::test]
    async fn command_runs_through_the_common_parser() {
        let app = application();
        let root = app.build_root();
        let registry = Arc::new(Registry::new(root, app.entries));
        let (output, buffer) = Output::buffer();
        registry
            .dispatch(
                "echo",
                &["--text".to_owned(), "hello".to_owned()],
                context(Arc::clone(&registry), output),
            )
            .await
            .expect("command succeeds");
        assert_eq!(buffer.take_string(), "hello\n");
    }

    #[tokio::test]
    async fn missing_argument_is_a_user_error() {
        let app = application();
        let root = app.build_root();
        let registry = Arc::new(Registry::new(root, app.entries));
        let (output, _buffer) = Output::buffer();
        let error = registry
            .dispatch("echo", &[], context(Arc::clone(&registry), output))
            .await
            .expect_err("required argument is missing");
        assert_eq!(error.exit_code(), crate::exit_code::ExitCode::Usage);
    }

    #[tokio::test]
    async fn command_error_keeps_its_code() {
        let app = application();
        let root = app.build_root();
        let registry = Arc::new(Registry::new(root, app.entries));
        let (output, _buffer) = Output::buffer();
        let error = registry
            .dispatch("fail", &[], context(Arc::clone(&registry), output))
            .await
            .expect_err("command fails");
        assert_eq!(error, Error::user("requested failure"));
        assert_eq!(error.exit_code(), crate::exit_code::ExitCode::Usage);
    }

    #[test]
    fn version_command_is_hidden_from_tools() {
        let app = application();
        let version = app
            .commands()
            .find(|info| info.name == "version")
            .expect("version command exists");
        assert!(!version.visible);
    }

    #[test]
    fn schema_describes_arguments() {
        let app = application();
        let echo = app
            .commands()
            .find(|info| info.name == "echo")
            .expect("echo command exists");
        let schema = (echo.schema)();
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["text"]["type"], "string");
    }
}
