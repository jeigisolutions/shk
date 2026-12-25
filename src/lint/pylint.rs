use super::groups::Groups;
use crate::util::{has_help_or_version, unwrap_python_runner};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn detect(program: &str, args: &[String]) -> Option<usize> {
    let (_, start) = unwrap_python_runner(program, args, &["pylint"])?;
    let tool = &args[start..];
    if tool.is_empty()
        || has_help_or_version(tool)
        || tool.iter().any(|arg| {
            let key = arg.split('=').next().unwrap_or_default();
            key.starts_with("-f")
                || key.starts_with("-o")
                || key.starts_with("-r")
                || key.starts_with("--output")
                || key.starts_with("--list-")
                || key.starts_with("--generate-")
                || matches!(
                    key,
                    "--" | "--rcfile"
                        | "--msg-template"
                        | "--reports"
                        | "--exit-zero"
                        | "--from-stdin"
                        | "--help-msg"
                        | "--help"
                        | "--version"
                        | "--verbose"
                        | "-v"
                        | "--watch"
                        | "--json"
                        | "--format"
                        | "--full-documentation"
                        | "--long-help"
                        | "--init-hook"
                        | "--load-plugins"
                )
        })
    {
        return None;
    }
    Some(start)
}

#[derive(Deserialize)]
struct Report {
    messages: Vec<Message>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    path: String,
    module: String,
    message_id: String,
    symbol: String,
    #[serde(rename = "type")]
    category: String,
    message: String,
    line: u64,
    column: u64,
    end_line: Option<u64>,
    end_column: Option<u64>,
}

pub(super) fn grouped(native: &str, data: &str) -> Option<Value> {
    let report: Report = serde_json::from_str(data).ok()?;
    let mut groups = Groups::default();
    let mut lines = native.lines().peekable();
    for d in report.messages {
        if d.path.is_empty()
            || d.message_id.is_empty()
            || d.symbol.is_empty()
            || d.message.is_empty()
        {
            return None;
        }
        if lines
            .peek()
            .is_some_and(|s| s.starts_with("************* Module "))
            && lines.next()? != format!("************* Module {}", d.module)
        {
            return None;
        }
        let expected = format!(
            "{}:{}:{}: {}: {} ({})",
            d.path, d.line, d.column, d.message_id, d.message, d.symbol
        );
        for line in expected.lines() {
            if lines.next()? != line {
                return None;
            }
        }
        let mut pos = vec![json!(d.line), json!(d.column)];
        if d.end_line.is_some() || d.end_column.is_some() {
            pos.extend([json!(d.end_line), json!(d.end_column)]);
        }
        groups.push(
            vec![d.message_id, d.symbol, d.category, d.message],
            d.path,
            pos,
        );
    }

    let mut result = groups.finish(&["code", "symbol", "type", "message", "locations"])?;
    // JSON2 includes the current score but omits the previous run and fail-under context.
    let mut tail = lines.filter(|s| !s.is_empty());
    if let Some(separator) = tail.next() {
        if !separator.bytes().all(|c| c == b'-') {
            return None;
        }
        let rating = tail.next()?;
        if !rating.starts_with("Your code has been rated at ") || tail.next().is_some() {
            return None;
        }
        result["rating"] = json!(rating);
    }
    Some(result)
}
