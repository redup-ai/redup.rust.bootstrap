//! Гигиена комментариев: маркеры убираются из документации сгенерированного кода.

use std::path::Path;

use crate::error::Error;
use crate::markers;

/// Убирает маркеры из документации файлов пакетов.
pub(crate) fn strip_markers(out_dir: &Path, packages: &[String], json: bool) -> Result<(), Error> {
    for package in packages {
        strip_file(&out_dir.join(format!("{package}.rs")))?;
        if json {
            strip_file(&out_dir.join(format!("{package}.serde.rs")))?;
        }
    }
    Ok(())
}

/// Убирает маркеры из документации одного файла.
fn strip_file(path: &Path) -> Result<(), Error> {
    if !path.exists() {
        return Ok(());
    }
    let text = std::fs::read_to_string(path).map_err(|error| {
        Error::with_source(
            format!("the generated file '{}' is not read", path.display()),
            error,
        )
    })?;
    let mut changed = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        let stripped = strip_line(line);
        changed |= stripped != line;
        lines.push(stripped);
    }
    if !changed {
        return Ok(());
    }
    let mut output = lines.join("\n");
    if text.ends_with('\n') {
        output.push('\n');
    }
    std::fs::write(path, output).map_err(|error| {
        Error::with_source(
            format!("the generated file '{}' is not written", path.display()),
            error,
        )
    })
}

/// Убирает известные теги из строки документации.
fn strip_line(line: &str) -> String {
    let trimmed = line.trim_start();
    if !trimmed.starts_with("///") && !trimmed.starts_with("//!") {
        return line.to_owned();
    }
    let indent = &line[..line.len() - trimmed.len()];
    let mut text = String::with_capacity(trimmed.len());
    text.push_str(indent);
    let mut rest = trimmed;
    while let Some(start) = rest.find('[') {
        let (before, after) = rest.split_at(start);
        text.push_str(before);
        let tail = &after[1..];
        match tail.find(']') {
            Some(end) if markers::is_known_tag(&tail[..end]) => {
                rest = &tail[end + 1..];
                match rest.strip_prefix(' ') {
                    Some(tail) => rest = tail,
                    None => {
                        if text.ends_with(' ') {
                            text.pop();
                        }
                    }
                }
            }
            _ => {
                text.push('[');
                rest = tail;
            }
        }
    }
    text.push_str(rest);
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::strip_line;

    #[test]
    fn removes_known_markers_with_one_space() {
        assert_eq!(
            strip_line("    /// [guid] Идентификатор записи."),
            "    /// Идентификатор записи."
        );
        assert_eq!(
            strip_line("/// [mcp:find] Вернуть запись."),
            "/// Вернуть запись."
        );
        assert_eq!(
            strip_line("/// Вернуть запись [dense]."),
            "/// Вернуть запись."
        );
    }

    #[test]
    fn keeps_unknown_brackets_and_code() {
        assert_eq!(
            strip_line("/// Поле [1, 2] в списке."),
            "/// Поле [1, 2] в списке."
        );
        assert_eq!(strip_line("let value = [1];"), "let value = [1];");
    }
}
