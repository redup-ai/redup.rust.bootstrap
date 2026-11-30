//! Сервер MCP: список инструментов по пути и вызов.

use std::sync::Arc;

use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer};

use crate::call;
use crate::gateway::GatewayState;

/// Группа, видимая текущему запросу: `None` — агрегат `/mcp`.
#[derive(Debug, Clone)]
pub(crate) struct VisibleGroup(pub(crate) Option<String>);

/// Сервер MCP одного шлюза. В режиме без состояния создаётся на каждый запрос.
pub(crate) struct Server {
    state: Arc<GatewayState>,
}

impl Server {
    /// Сервер поверх общего состояния шлюза.
    pub(crate) fn new(state: Arc<GatewayState>) -> Self {
        Self { state }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(
                self.state.server_name.clone(),
                self.state.server_version.clone(),
            ),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let group = visible_group(&context);
        let tools = self
            .state
            .published()
            .map_or_else(Vec::new, |published| published.visible(group.as_deref()));
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let group = visible_group(&context);
        let Some(published) = self.state.published() else {
            return Err(ErrorData::internal_error("The MCP gate is starting.", None));
        };
        let Some(tool) = published.find(group.as_deref(), &request.name) else {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool: '{}'.", request.name),
                None,
            ));
        };
        let parts = context.extensions.get::<http::request::Parts>();
        let headers = parts.map_or_else(http::HeaderMap::new, |parts| parts.headers.clone());
        let extensions = parts.map_or_else(http::Extensions::new, |parts| parts.extensions.clone());
        let arguments = request.arguments.unwrap_or_default();
        let result = call::call(
            &self.state,
            tool,
            &arguments,
            &headers,
            &extensions,
            context.ct,
        )
        .await;
        Ok(CallToolResponse::Complete(result))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.state
            .published()
            .and_then(|published| published.any(name))
            .map(|tool| tool.protocol.clone())
    }
}

/// Группа из расширений HTTP-запроса.
fn visible_group(context: &RequestContext<RoleServer>) -> Option<String> {
    context
        .extensions
        .get::<http::request::Parts>()
        .and_then(|parts| parts.extensions.get::<VisibleGroup>())
        .and_then(|group| group.0.clone())
}
