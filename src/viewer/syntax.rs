//! 줄 단위로 키워드, 문자열, 숫자, 주석을 구분한다.
use crate::ui::theme::Theme;
use ratatui::style::Style;
use std::ops::Range;

pub fn spans(name: &str, line: &str, t: &Theme) -> Vec<(Range<usize>, Style)> {
    let comment = match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" | "js" | "jsx" | "ts" | "tsx" | "java" | "c" | "h" | "cpp" | "go" => "//",
        "py" | "sh" | "bash" | "toml" | "yaml" | "yml" | "rb" => "#",
        "json" => "",
        _ => return vec![],
    };
    let mut result = vec![];
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !comment.is_empty() && line[i..].starts_with(comment) {
            result.push((i..line.len(), t.link));
            break;
        }
        let style = if matches!(c, '\'' | '"' | '`') {
            while let Some((_, ch)) = chars.next() {
                if ch == c {
                    break;
                }
                if ch == '\\' {
                    chars.next();
                }
            }
            t.exec
        } else if c.is_alphanumeric() || c == '_' {
            while chars
                .next_if(|(_, v)| v.is_alphanumeric() || *v == '_')
                .is_some()
            {}
            let end = chars.peek().map_or(line.len(), |p| p.0);
            if c.is_ascii_digit() {
                t.dir
            } else if matches!(
                &line[i..end],
                "fn" | "let"
                    | "pub"
                    | "mut"
                    | "impl"
                    | "use"
                    | "mod"
                    | "enum"
                    | "struct"
                    | "match"
                    | "if"
                    | "else"
                    | "elif"
                    | "for"
                    | "in"
                    | "while"
                    | "loop"
                    | "break"
                    | "continue"
                    | "return"
                    | "def"
                    | "class"
                    | "const"
                    | "var"
                    | "import"
                    | "from"
                    | "export"
                    | "function"
                    | "async"
                    | "await"
                    | "true"
                    | "false"
                    | "null"
                    | "None"
                    | "True"
                    | "False"
                    | "type"
                    | "func"
                    | "int"
                    | "void"
                    | "static"
                    | "new"
                    | "try"
                    | "except"
                    | "switch"
                    | "case"
            ) {
                t.mark
            } else {
                continue;
            }
        } else {
            continue;
        };
        result.push((i..chars.peek().map_or(line.len(), |p| p.0), style))
    }
    result
}
