//! Общие части страниц: оболочка документа, таблицы, списки, абзацы.

use super::escape::escape_text;

/// Встроенная таблица стилей: без внешних ресурсов и сценариев.
const STYLE: &str = "\
body { font-family: system-ui, sans-serif; margin: 1rem; }
h1 { font-size: 1.4rem; }
h2 { font-size: 1.1rem; margin-top: 1.5rem; }
table { border-collapse: collapse; margin: 0.5rem 0; }
th, td { border: 1px solid #999; padding: 0.2rem 0.5rem; text-align: left; vertical-align: top; }
th { background: #f2f2f2; }
ul { margin: 0.5rem 0; }
pre { background: #f7f7f7; border: 1px solid #ccc; margin: 0.5rem 0; padding: 0.5rem; overflow-x: auto; }
footer { margin-top: 2rem; color: #666; font-size: 0.85rem; }
";

/// Прочерк вместо отсутствующего значения.
pub(super) const PLACEHOLDER: &str = "—";

/// Собирает полный HTML-документ.
///
/// `heading` — заголовок страницы (он же элемент `title`); `body` — готовое
/// содержимое; `back_link` — добавить ли ссылку назад на `/info`.
pub(super) fn document(
    heading: &str,
    body: &str,
    back_link: bool,
    platform_version: &str,
) -> String {
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"ru\">\n<head>\n<meta charset=\"utf-8\">\n<title>");
    html.push_str(&escape_text(heading));
    html.push_str("</title>\n<style>\n");
    html.push_str(STYLE);
    html.push_str("</style>\n</head>\n<body>\n<h1>");
    html.push_str(&escape_text(heading));
    html.push_str("</h1>\n");
    html.push_str(body);
    if back_link {
        html.push_str("<p><a href=\"/info\">К сведениям службы</a></p>\n");
    }
    html.push_str("<footer>redup-bootstrap ");
    html.push_str(&escape_text(platform_version));
    html.push_str("</footer>\n</body>\n</html>\n");
    html
}

/// Собирает таблицу: заголовки колонок экранируются, строки — готовый HTML.
pub(super) fn table(headers: &[&str], rows: &[String]) -> String {
    let mut html = String::from("<table>\n<tr>");
    for header in headers {
        html.push_str("<th>");
        html.push_str(&escape_text(header));
        html.push_str("</th>");
    }
    html.push_str("</tr>\n");
    for row in rows {
        html.push_str(row);
    }
    html.push_str("</table>\n");
    html
}

/// Склеивает готовые ячейки в строку таблицы.
pub(super) fn row(cells: &[String]) -> String {
    let mut html = String::from("<tr>");
    for cell in cells {
        html.push_str(cell);
    }
    html.push_str("</tr>\n");
    html
}

/// Ячейка с текстом: содержимое экранируется.
pub(super) fn text_cell(content: &str) -> String {
    format!("<td>{}</td>", escape_text(content))
}

/// Ячейка со ссылкой: адрес подставляется как есть, текст экранируется.
pub(super) fn link_cell(href: &str, text: &str) -> String {
    format!("<td>{}</td>", link(href, text))
}

/// Собирает ссылку: адрес подставляется как есть (сегменты кодируются заранее),
/// текст экранируется.
pub(super) fn link(href: &str, text: &str) -> String {
    format!("<a href=\"{href}\">{}</a>", escape_text(text))
}

/// Собирает маркированный список; элементы — готовый HTML, текст внутри
/// нужно экранировать заранее.
pub(super) fn list(items: &[String]) -> String {
    let mut html = String::from("<ul>\n");
    for item in items {
        html.push_str("<li>");
        html.push_str(item);
        html.push_str("</li>\n");
    }
    html.push_str("</ul>\n");
    html
}

/// Раздел страницы: заголовок второго уровня и готовое содержимое.
pub(super) fn section(title: &str, content: &str) -> String {
    format!("<h2>{}</h2>\n{content}", escape_text(title))
}

/// Абзац текста: содержимое экранируется.
pub(super) fn paragraph(text: &str) -> String {
    format!("<p>{}</p>\n", escape_text(text))
}
