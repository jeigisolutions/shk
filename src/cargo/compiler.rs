use std::collections::HashSet;

use serde::Deserialize;

use crate::schema::{Diagnostic, WarningGroup};
use crate::util::{MAX_FALLBACK_CHARS, group_warnings, truncate_chars};

#[derive(Debug, Default)]
pub struct CompilerDiagnostics {
    pub errors: Vec<Diagnostic>,
    pub warnings: Vec<Diagnostic>,
    seen: HashSet<Diagnostic>,
}

impl CompilerDiagnostics {
    /// Groups warnings by `(code, msg)` sorted by frequency descending, keeping
    /// up to `MAX_LOCATIONS_PER_GROUP` sample `file:line` locations per group
    /// and capping at `MAX_WARNING_GROUPS` groups.
    pub fn grouped_warnings(&self) -> Vec<WarningGroup> {
        let items = self
            .warnings
            .iter()
            .map(|w| {
                (
                    w.code.clone(),
                    w.msg.clone(),
                    w.file.clone().unwrap_or_default(),
                    w.line,
                )
            })
            .collect();
        group_warnings(items)
    }
    /// Attempts to parse a single stdout line as a Cargo JSON message.
    /// Returns `true` if the line was a Cargo JSON message (consumed),
    /// or `false` if it was not Cargo JSON (e.g. `libtest` output).
    pub fn ingest_json_line(&mut self, line: &str) -> bool {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            return false;
        }
        let Ok(envelope) = serde_json::from_str::<CargoEnvelope>(trimmed) else {
            return false;
        };
        if envelope.reason.is_none() {
            return false;
        }
        if envelope.reason.as_deref() != Some("compiler-message") {
            return true;
        }
        let Some(msg) = envelope.message else {
            return true;
        };

        let is_error = msg.level == "error" || msg.level.starts_with("error:");
        let is_warning = msg.level == "warning";
        if !is_error && !is_warning {
            return true;
        }
        if is_summary_noise(&msg) {
            return true;
        }

        let diag = reduce_message(&msg);
        if self.seen.insert(diag.clone()) {
            if is_error {
                self.errors.push(diag);
            } else {
                self.warnings.push(diag);
            }
        }
        true
    }
}

#[derive(Deserialize)]
struct CargoEnvelope {
    reason: Option<String>,
    message: Option<RustcMessage>,
}

#[derive(Deserialize)]
struct RustcMessage {
    message: String,
    code: Option<RustcCode>,
    level: String,
    #[serde(default)]
    spans: Vec<RustcSpan>,
    #[serde(default)]
    children: Vec<RustcChild>,
}

#[derive(Deserialize)]
struct RustcCode {
    code: String,
}

#[derive(Deserialize)]
struct RustcSpan {
    file_name: String,
    line_start: u32,
    #[serde(default)]
    is_primary: bool,
    label: Option<String>,
    suggested_replacement: Option<String>,
}

#[derive(Deserialize)]
struct RustcChild {
    message: String,
    level: String,
    #[serde(default)]
    spans: Vec<RustcChildSpan>,
}

#[derive(Deserialize)]
struct RustcChildSpan {
    suggested_replacement: Option<String>,
}

fn is_summary_noise(msg: &RustcMessage) -> bool {
    if !msg.spans.is_empty() || msg.code.is_some() {
        return false;
    }
    let m = msg.message.as_str();
    m.starts_with("aborting due to ")
        || m.ends_with(" warning emitted")
        || m.ends_with(" warnings emitted")
        || m.starts_with("For more information about this error")
        || m.starts_with("Some errors have detailed explanations")
}

fn reduce_message(msg: &RustcMessage) -> Diagnostic {
    let primary = msg
        .spans
        .iter()
        .find(|s| s.is_primary)
        .or_else(|| msg.spans.first());

    let file = primary.map(|s| s.file_name.clone());
    let line = primary.map(|s| s.line_start);
    let label = primary
        .and_then(|s| s.label.as_ref())
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && *l != msg.message.trim())
        .map(str::to_string);

    let mut suggestion = primary
        .and_then(|s| s.suggested_replacement.as_ref())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut help = None;
    for child in &msg.children {
        if child.level != "help" {
            continue;
        }
        let text = child.message.trim();
        if text.is_empty()
            || text.starts_with("for further information visit ")
            || text.starts_with("For more information about this error")
        {
            continue;
        }
        if help.is_none() {
            help = Some(text.to_string());
        }
        if suggestion.is_none() {
            suggestion = child
                .spans
                .iter()
                .find_map(|s| s.suggested_replacement.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        if help.is_some() && suggestion.is_some() {
            break;
        }
    }

    Diagnostic {
        code: msg.code.as_ref().map(|c| c.code.clone()),
        file,
        line,
        msg: msg.message.trim().to_string(),
        label,
        help,
        suggestion,
    }
}

/// Extracts concise error lines from Cargo's stderr when Cargo fails without
/// producing rustc JSON diagnostics (e.g., manifest errors, bad flags, missing target).
pub fn extract_stderr_error(stderr: &str) -> Option<String> {
    let mut error_lines = Vec::new();
    let mut capturing = false;

    for raw in stderr.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            capturing = false;
            continue;
        }
        if is_cargo_progress_line(trimmed) {
            capturing = false;
            continue;
        }
        if trimmed.starts_with("error:") || trimmed.starts_with("error[") {
            capturing = true;
            error_lines.push(trimmed.to_string());
        } else if capturing && (trimmed.starts_with("Caused by:") || raw.starts_with(' ')) {
            error_lines.push(trimmed.to_string());
        }
    }

    if error_lines.is_empty() {
        let fallback: Vec<&str> = stderr
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.trim().is_empty() && !is_cargo_progress_line(l.trim()))
            .collect();
        if fallback.is_empty() {
            None
        } else {
            Some(truncate_chars(&fallback.join("\n"), MAX_FALLBACK_CHARS))
        }
    } else {
        Some(truncate_chars(&error_lines.join("\n"), MAX_FALLBACK_CHARS))
    }
}

fn is_cargo_progress_line(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "Compiling ",
        "Checking ",
        "Finished ",
        "Running ",
        "Doc-tests ",
        "Blocking ",
        "Updating ",
        "Downloading ",
        "Downloaded ",
        "Fresh ",
        "Locking ",
        "Adding ",
    ];
    PREFIXES.iter().any(|p| trimmed.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_artifacts_and_parses_error_with_help_and_suggestion() {
        let mut parser = CompilerDiagnostics::default();

        let artifact =
            r#"{"reason":"compiler-artifact","package_id":"foo 0.1.0","target":{"name":"foo"}}"#;
        assert!(parser.ingest_json_line(artifact));
        assert!(parser.errors.is_empty());

        let err = r#"{
            "reason":"compiler-message",
            "message":{
                "message":"mismatched types",
                "code":{"code":"E0308"},
                "level":"error",
                "spans":[{
                    "file_name":"src/main.rs",
                    "line_start":14,
                    "is_primary":true,
                    "label":"expected `u32`, found `&str`"
                }],
                "children":[{
                    "message":"try parsing the string",
                    "level":"help",
                    "spans":[{"suggested_replacement":"42"}]
                }]
            }
        }"#;
        assert!(parser.ingest_json_line(err));
        // Duplicate should be ignored
        assert!(parser.ingest_json_line(err));

        // Summary noise should be ignored
        let summary = r#"{"reason":"compiler-message","message":{"message":"aborting due to 1 previous error","code":null,"level":"error","spans":[],"children":[]}}"#;
        assert!(parser.ingest_json_line(summary));

        assert_eq!(parser.errors.len(), 1);
        let d = &parser.errors[0];
        assert_eq!(d.code.as_deref(), Some("E0308"));
        assert_eq!(d.file.as_deref(), Some("src/main.rs"));
        assert_eq!(d.line, Some(14));
        assert_eq!(d.msg, "mismatched types");
        assert_eq!(d.label.as_deref(), Some("expected `u32`, found `&str`"));
        assert_eq!(d.help.as_deref(), Some("try parsing the string"));
        assert_eq!(d.suggestion.as_deref(), Some("42"));
    }

    #[test]
    fn non_cargo_lines_return_false() {
        let mut parser = CompilerDiagnostics::default();
        assert!(!parser.ingest_json_line("running 3 tests"));
        assert!(!parser.ingest_json_line("{\"unrelated\": 1}"));
    }

    #[test]
    fn extracts_manifest_error_from_stderr() {
        let stderr = "Updating crates.io index\nerror: failed to parse manifest at `/tmp/Cargo.toml`\n\nCaused by:\n  missing field `name`\n";
        let msg = extract_stderr_error(stderr).unwrap();
        assert!(msg.contains("failed to parse manifest"));
    }
}
