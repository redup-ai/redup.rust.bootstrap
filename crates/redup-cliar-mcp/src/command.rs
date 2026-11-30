//! Встроенная команда `mcp`: сервер MCP на стандартных потоках.

use redup_cliar::{Command, Context, Error, Result};

use crate::handler::Server;

/// Команда `mcp`.
#[derive(Debug, clap::Args, schemars::JsonSchema)]
pub struct McpCommand {}

impl Command for McpCommand {
    async fn run(self, context: Context) -> Result<()> {
        let server = Server::new(context.clone());
        let transport = rmcp::transport::io::stdio();
        let running = rmcp::serve_server(server, transport)
            .await
            .map_err(|error| Error::internal(format!("MCP server failed to start: {error}")))?;
        tokio::select! {
            result = running.waiting() => {
                result.map_err(|error| Error::internal(format!("MCP server stopped: {error}")))?;
            }
            () = context.cancelled() => {
                // Сервер останавливается вместе с будущим ожидания.
            }
        }
        Ok(())
    }
}
