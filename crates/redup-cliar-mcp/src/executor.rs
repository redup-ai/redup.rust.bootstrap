//! Выполнение инструмента MCP: аргументы, перехват вывода и журнала, ошибки.

use redup_cliar::logging::{Capture, capture_scope};
use redup_cliar::{Context, Output};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

use crate::args;
use crate::collect;

/// Результат вызова инструмента: текст и признак ошибки.
pub(crate) struct Outcome {
    /// Текст результата.
    pub(crate) text: String,
    /// Команда завершилась ошибкой.
    pub(crate) is_error: bool,
}

/// Выполнить команду по имени с JSON-аргументами.
pub(crate) async fn call(
    context: &Context,
    name: &str,
    arguments: &Map<String, Value>,
    cancellation: CancellationToken,
) -> Outcome {
    let Some(info) = context.commands().find(|info| info.name == name) else {
        return Outcome {
            text: format!("Unknown tool '{name}'."),
            is_error: true,
        };
    };
    let argv = match args::build(info, arguments) {
        Ok(argv) => argv,
        Err(error) => {
            return Outcome {
                text: error,
                is_error: true,
            };
        }
    };

    let (output, buffer) = Output::buffer();
    let capture = Capture::new();
    let child = context
        .with_output(output)
        .with_cancellation(cancellation.clone());
    let result = capture_scope(capture.clone(), child.dispatch(name, &argv)).await;

    if cancellation.is_cancelled() {
        return Outcome {
            text: collect::collect(Some("Command cancelled."), &buffer, &capture, None),
            is_error: true,
        };
    }
    match result {
        Ok(()) => Outcome {
            text: collect::collect(
                None,
                &buffer,
                &capture,
                Some("Command completed successfully."),
            ),
            is_error: false,
        },
        Err(error) => Outcome {
            text: collect::collect(Some(&error.to_string()), &buffer, &capture, None),
            is_error: true,
        },
    }
}
