//! Сервер MCP: каталог инструментов и выполнение вызовов.

use std::sync::Arc;

use redup_cliar::Context;
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer};
use tokio::sync::Mutex;

use crate::catalog::Catalog;
use crate::executor;

/// Сервер MCP одной утилиты.
pub(crate) struct Server {
    context: Context,
    tools: Vec<Tool>,
    calls: Mutex<()>,
}

impl Server {
    /// Сервер по командам приложения.
    pub(crate) fn new(context: Context) -> Arc<Self> {
        let tools = Catalog::build(context.commands()).tools().to_vec();
        Arc::new(Self {
            context,
            tools,
            calls: Mutex::new(()),
        })
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(self.context.meta().name(), self.context.meta().version()),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        // Вызовы сериализуются: уровень журнала и терминал общие на процесс.
        let _guard = self.calls.lock().await;
        let arguments = request.arguments.unwrap_or_default();
        let outcome = executor::call(&self.context, &request.name, &arguments, context.ct).await;
        let content = vec![ContentBlock::text(outcome.text)];
        let result = if outcome.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        };
        Ok(CallToolResponse::Complete(result))
    }
}
