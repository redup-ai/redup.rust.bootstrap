//! Список конфигураций: `/config`.

use super::Info;
use super::escape::encode_segment;
use super::layout::{document, link, list, paragraph};

/// Собирает страницу списка конфигураций.
pub(super) fn render(info: &Info) -> String {
    let body = if info.configs.is_empty() {
        paragraph("конфигураций нет")
    } else {
        let items: Vec<String> = info
            .configs
            .iter()
            .map(|config| {
                link(
                    &format!("/config/{}", encode_segment(&config.name)),
                    &config.name,
                )
            })
            .collect();
        list(&items)
    };
    document("Конфигурации", &body, true, &info.platform_version)
}
