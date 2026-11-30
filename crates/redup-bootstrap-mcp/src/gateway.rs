//! Опубликованные инструменты шлюза: сборка каталога, схемы и решения о публикации.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use prost::Message as _;
use prost_reflect::{DescriptorPool, MessageDescriptor};
use prost_types::FileDescriptorSet;
use redup_bootstrap_grpc::{Binder, CallKind, InProcess};
use redup_stubgen_runtime::{Idempotency, Tool as ManifestTool, ToolParam};

use crate::catalog::Binding;
use crate::config::McpConfig;
use crate::error::McpError;
use crate::formats::Formats;
use crate::metrics::{Metrics, ToolMetrics};

/// Состояние шлюза, общее HTTP-службе и модулю.
pub(crate) struct GatewayState {
    pub(crate) in_process: InProcess,
    /// Предел вызова инструмента.
    pub(crate) call_timeout: Option<Duration>,
    /// Имя сервера MCP.
    pub(crate) server_name: String,
    /// Версия сервера MCP.
    pub(crate) server_version: String,
    published: OnceLock<Published>,
}

impl GatewayState {
    /// Состояние без опубликованных инструментов: они появятся в точке запуска.
    pub(crate) fn new(
        in_process: InProcess,
        call_timeout: Option<Duration>,
        server_name: String,
        server_version: String,
    ) -> Self {
        Self {
            in_process,
            call_timeout,
            server_name,
            server_version,
            published: OnceLock::new(),
        }
    }

    /// Опубликовать инструменты. Повторная публикация игнорируется.
    pub(crate) fn publish(&self, published: Published) {
        let _ = self.published.set(published);
    }

    /// Опубликованные инструменты, если шлюз запущен.
    pub(crate) fn published(&self) -> Option<&Published> {
        self.published.get()
    }
}

/// Опубликованные инструменты и их группы.
pub(crate) struct Published {
    /// Инструменты в порядке имени.
    tools: Vec<PublishedTool>,
    /// Инструменты по имени.
    by_name: HashMap<String, usize>,
    /// Группы в порядке имени.
    groups: Vec<String>,
    /// Разметка моделей `[guid]` и `[hash128]`.
    formats: Formats,
}

impl Published {
    /// Собирает инструменты из каталога, проверяет методы и схемы.
    ///
    /// # Ошибки
    ///
    /// Пустая группа, повтор имени инструмента, метод не привязан или не найден в дескрипторах,
    /// схема не собралась.
    pub(crate) fn build(
        bindings: &[Binding],
        binder: &Binder,
        config: &McpConfig,
        metrics: &Metrics,
        enforced: bool,
    ) -> Result<Self, McpError> {
        let pool = descriptor_pool(binder)?;
        let formats = Formats::from_bindings(bindings);
        let mut candidates = Vec::new();
        let mut by_name: HashMap<String, usize> = HashMap::new();
        for binding in bindings {
            if binding.group.is_empty() {
                return Err(McpError::new("The MCP tool group must not be empty."));
            }
            for tool in binding.tools {
                let published =
                    PublishedTool::build(tool, &binding.group, binder, &pool, &formats, metrics)?;
                if let Some(first) = by_name.get(tool.name) {
                    let other = candidates
                        .get(*first)
                        .map_or("another contract", |tool: &PublishedTool| {
                            tool.method.as_str()
                        });
                    return Err(McpError::new(format!(
                        "Duplicate MCP tool name '{}': declared by {} and {}. Tool names must be \
                         globally unique; use the [mcp:name] marker to disambiguate.",
                        tool.name, other, tool.method
                    )));
                }
                by_name.insert(tool.name.to_owned(), candidates.len());
                candidates.push(published);
            }
        }

        let mut hidden = Vec::new();
        let mut filtered = Vec::new();
        for tool in candidates {
            if !published(&tool, config, enforced) {
                hidden.push(tool.name.clone());
                continue;
            }
            filtered.push(tool);
        }

        if let Some(groups) = config.groups() {
            let known: Vec<&str> = filtered.iter().map(|tool| tool.group.as_str()).collect();
            for group in groups {
                if !known.contains(&group.as_str()) {
                    tracing::warn!(group, "the MCP configuration lists an unknown group");
                }
            }
            let allowed: Vec<&str> = groups.iter().map(String::as_str).collect();
            filtered.retain(|tool| allowed.contains(&tool.group.as_str()));
        }
        if let Some(tools) = config.tools() {
            let known: Vec<&str> = filtered.iter().map(|tool| tool.name.as_str()).collect();
            for tool in tools {
                if !known.contains(&tool.as_str()) {
                    tracing::warn!(tool, "the MCP configuration lists an unknown tool");
                }
            }
            let allowed: Vec<&str> = tools.iter().map(String::as_str).collect();
            filtered.retain(|tool| allowed.contains(&tool.name.as_str()));
        }

        if !hidden.is_empty() {
            tracing::warn!(
                tools = ?hidden,
                "MCP tools are hidden: mutations are not published without enforced \
                 authentication or allowMutations"
            );
        }
        if config.allow_mutations() && !enforced && filtered.iter().any(|tool| !tool.read_only) {
            tracing::warn!(
                "the MCP gate publishes mutating tools without enforced authentication \
                 (allowMutations: true)"
            );
        }

        filtered.sort_by(|left, right| left.name.cmp(&right.name));
        let mut groups: Vec<String> = filtered
            .iter()
            .map(|tool| tool.group.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        groups.sort();
        let by_name = filtered
            .iter()
            .enumerate()
            .map(|(index, tool)| (tool.name.clone(), index))
            .collect();
        if filtered.is_empty() {
            tracing::info!("the MCP gate starts with no published tools");
        } else {
            tracing::info!(
                tools = filtered.len(),
                groups = groups.len(),
                "the MCP gate publishes tools"
            );
        }
        Ok(Self {
            tools: filtered,
            by_name,
            groups,
            formats,
        })
    }

    /// Инструменты, видимые по пути запроса: `~` — все, иначе только группа.
    pub(crate) fn visible(&self, group: Option<&str>) -> Vec<rmcp::model::Tool> {
        self.tools
            .iter()
            .filter(|tool| group.is_none_or(|group| tool.group == group))
            .map(|tool| tool.protocol.clone())
            .collect()
    }

    /// Инструмент по имени в видимом подмножестве.
    pub(crate) fn find(&self, group: Option<&str>, name: &str) -> Option<&PublishedTool> {
        let tool = self
            .by_name
            .get(name)
            .and_then(|index| self.tools.get(*index))?;
        group
            .is_none_or(|group| tool.group == group)
            .then_some(tool)
    }

    /// Инструмент по имени независимо от группы: проверка заголовка `Mcp-Tool-Name`.
    pub(crate) fn any(&self, name: &str) -> Option<&PublishedTool> {
        self.by_name
            .get(name)
            .and_then(|index| self.tools.get(*index))
    }

    /// Группа опубликована.
    pub(crate) fn has_group(&self, group: &str) -> bool {
        self.groups.iter().any(|known| known == group)
    }

    /// Опубликованные группы.
    pub(crate) fn groups(&self) -> &[String] {
        &self.groups
    }

    /// Число опубликованных инструментов.
    pub(crate) fn len(&self) -> usize {
        self.tools.len()
    }

    /// Разметка моделей из каталога.
    pub(crate) fn formats(&self) -> &Formats {
        &self.formats
    }
}

/// Правило публикации: read-only всегда, изменяющие — при принудительной аутентификации
/// поверхности MCP либо по явной настройке.
fn published(tool: &PublishedTool, config: &McpConfig, enforced: bool) -> bool {
    tool.read_only || enforced || config.allow_mutations()
}

/// Опубликованный инструмент: протокольное описание, типы и метрики.
pub(crate) struct PublishedTool {
    /// Имя инструмента.
    pub(crate) name: String,
    /// Группа.
    pub(crate) group: String,
    /// Полный путь метода gRPC.
    pub(crate) method: String,
    /// Тип запроса proto.
    pub(crate) request_type: String,
    /// Запрос раскладывается на поля.
    pub(crate) flattened: bool,
    /// Параметры манифеста.
    pub(crate) params: &'static [ToolParam],
    /// Тип запроса.
    pub(crate) request: MessageDescriptor,
    /// Тип ответа.
    pub(crate) response: MessageDescriptor,
    /// Описание инструмента для протокола.
    pub(crate) protocol: rmcp::model::Tool,
    /// Инструмент не меняет состояние.
    pub(crate) read_only: bool,
    /// Метрики вызова.
    pub(crate) metrics: ToolMetrics,
}

impl PublishedTool {
    /// Проверяет метод и собирает протокольное описание.
    fn build(
        tool: &ManifestTool,
        group: &str,
        binder: &Binder,
        pool: &DescriptorPool,
        formats: &Formats,
        metrics: &Metrics,
    ) -> Result<Self, McpError> {
        let info = binder.method(tool.method).ok_or_else(|| {
            McpError::new(format!(
                "The MCP tool '{}' refers to the unbound method '{}'.",
                tool.name, tool.method
            ))
        })?;
        if info.kind != CallKind::Unary {
            return Err(McpError::new(format!(
                "The MCP tool '{}' refers to a non-unary method '{}'.",
                tool.name, tool.method
            )));
        }
        let path = tool.method.strip_prefix('/').ok_or_else(|| {
            McpError::new(format!("The method path '{}' is invalid.", tool.method))
        })?;
        let (service, method) = path.split_once('/').ok_or_else(|| {
            McpError::new(format!("The method path '{}' is invalid.", tool.method))
        })?;
        let service = pool.get_service_by_name(service).ok_or_else(|| {
            McpError::new(format!(
                "The gRPC service '{}' is not found in the descriptor set.",
                service
            ))
        })?;
        let method = service
            .methods()
            .find(|known| known.name() == method)
            .ok_or_else(|| {
                McpError::new(format!(
                    "The gRPC method '{}' is not found in the descriptor set.",
                    tool.method
                ))
            })?;
        let request = method.input();
        let response = method.output();
        if format!(".{}", request.full_name()) != tool.request {
            return Err(McpError::new(format!(
                "The MCP tool '{}' expects the request '{}', but the method takes '{}'.",
                tool.name,
                tool.request,
                request.full_name()
            )));
        }
        if format!(".{}", response.full_name()) != tool.response {
            return Err(McpError::new(format!(
                "The MCP tool '{}' expects the response '{}', but the method returns '{}'.",
                tool.name,
                tool.response,
                response.full_name()
            )));
        }
        let schema =
            crate::schema::tool_schema(tool, &request, pool, formats).map_err(McpError::new)?;
        let read_only = tool.idempotency == Idempotency::NoSideEffects;
        let idempotent = tool.idempotency == Idempotency::Idempotent;
        let annotations = rmcp::model::ToolAnnotations::new()
            .read_only(read_only)
            .idempotent(idempotent)
            .destructive(!read_only);
        let protocol = rmcp::model::Tool::new(tool.name, tool.description, Arc::new(schema))
            .with_annotations(annotations);
        Ok(Self {
            name: tool.name.to_owned(),
            group: group.to_owned(),
            method: tool.method.to_owned(),
            request_type: tool.request.to_owned(),
            flattened: tool.flattened,
            params: tool.params,
            request,
            response,
            protocol,
            read_only,
            metrics: metrics
                .bind(tool.name, group)
                .map_err(|error| McpError::new(error.to_string()))?,
        })
    }
}

/// Пул дескрипторов из наборов привязанных служб.
fn descriptor_pool(binder: &Binder) -> Result<DescriptorPool, McpError> {
    let mut set = FileDescriptorSet::default();
    let mut names = std::collections::HashSet::new();
    for bytes in binder.descriptors() {
        let part = FileDescriptorSet::decode(bytes.as_slice())
            .map_err(|error| McpError::new(format!("The descriptor set is not read: {error}")))?;
        for file in part.file {
            // Общие импорты (`google/api`, `google/protobuf`) приходят в каждом наборе;
            // пул дескрипторов принимает файл с одним именем только один раз.
            let known = file
                .name
                .as_deref()
                .map(|name| names.insert(name.to_owned()));
            if known != Some(false) {
                set.file.push(file);
            }
        }
    }
    DescriptorPool::decode(set.encode_to_vec().as_slice())
        .map_err(|error| McpError::new(format!("The descriptor pool is not built: {error}")))
}

/// Значение схемы по умолчанию для проверок.
#[cfg(test)]
impl Published {
    /// Пустой набор инструментов с разметкой.
    pub(crate) fn empty(formats: Formats) -> Self {
        Self {
            tools: Vec::new(),
            by_name: HashMap::new(),
            groups: Vec::new(),
            formats,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Published;
    use crate::formats::Formats;

    #[test]
    fn an_empty_set_has_no_tools_or_groups() {
        let published = Published::empty(Formats::default());
        assert_eq!(published.len(), 0);
        assert!(published.groups().is_empty());
        assert!(published.visible(None).is_empty());
        assert!(published.find(None, "echo").is_none());
    }
}
