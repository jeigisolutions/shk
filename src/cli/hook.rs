use std::io::{self, Read};

use serde_json::{Value, json};

use crate::cli::dispatch;
use crate::commands::arguments::{program_basename, unwrap_env_prefix};

pub fn run_hook() -> i32 {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() || input.trim().is_empty() {
        return 0;
    }

    let Ok(payload) = serde_json::from_str::<Value>(&input) else {
        return 0;
    };

    let shk_bin = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_string))
        .unwrap_or_else(|| "shk".to_string());

    if let Some(response) = handle_hook_payload(&payload, &shk_bin) {
        println!("{response}");
    }
    0
}

/// Handles `PreToolUse` / pre-tool hook payloads for:
/// - Claude Code & Codex (`tool_input.command` -> `hookSpecificOutput.updatedInput`)
/// - Hermes Agent (`hook_event_name == "pre_tool_call"` -> `{"action":"modify","args":...}`)
/// - Mistral Vibe (`hook_event_name == "pre_tool"` -> `{"hook_specific_output":{"tool_input":...}}`)
/// - GitHub Copilot CLI (`toolArgs` string/object -> `hookSpecificOutput.updatedInput`)
/// - Antigravity (`toolCall.args.CommandLine` -> `{"overwrite":{"CommandLine":"..."}}`)
pub fn handle_hook_payload(payload: &Value, shk_bin: &str) -> Option<Value> {
    let event_name = payload
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or("");

    // 1. Hermes Agent (`hook_event_name == "pre_tool_call"`) & Mistral Vibe (`hook_event_name == "pre_tool"`)
    //    & Claude Code / Codex (`tool_input.command`)
    if let Some(tool_input) = payload.get("tool_input").and_then(Value::as_object)
        && let Some(cmd) = tool_input.get("command").and_then(Value::as_str)
    {
        let rewritten = rewrite_command(cmd, shk_bin)?;
        let mut updated_input = tool_input.clone();
        updated_input.insert("command".to_string(), Value::String(rewritten));
        if event_name == "pre_tool_call" {
            return Some(json!({
                "action": "modify",
                "args": updated_input,
            }));
        }
        if event_name == "pre_tool" {
            return Some(json!({
                "hook_specific_output": {
                    "tool_input": updated_input,
                }
            }));
        }
        return Some(json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "updatedInput": updated_input,
            }
        }));
    }

    // 2. GitHub Copilot CLI (`toolArgs` JSON string or object)
    if let Some(raw_args) = payload.get("toolArgs") {
        let parsed_owned = match raw_args {
            Value::String(s) => serde_json::from_str::<Value>(s).ok(),
            Value::Object(_) => Some(raw_args.clone()),
            _ => None,
        };
        if let Some(Value::Object(mut args_obj)) = parsed_owned
            && let Some(cmd) = args_obj.get("command").and_then(Value::as_str)
        {
            let rewritten = rewrite_command(cmd, shk_bin)?;
            args_obj.insert("command".to_string(), Value::String(rewritten));
            return Some(json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "updatedInput": args_obj,
                }
            }));
        }
    }

    // 3. Antigravity protocol (`toolCall.args.CommandLine`)
    if let Some(tool_call) = payload.get("toolCall").and_then(Value::as_object)
        && let Some(args) = tool_call.get("args").and_then(Value::as_object)
        && let Some(cmd) = args.get("CommandLine").and_then(Value::as_str)
    {
        if let Some(rewritten) = rewrite_command(cmd, shk_bin) {
            return Some(json!({
                "overwrite": {
                    "CommandLine": rewritten,
                }
            }));
        }
        return Some(json!({}));
    }

    None
}

// Read shell words only for matching. Insert into the original text so the
// shell still handles quoting, variable expansion and leading assignments.
fn command_words(cmd: &str) -> Option<(Vec<String>, Vec<usize>)> {
    let mut words = Vec::new();
    let mut offsets = Vec::new();
    let mut chars = cmd.char_indices().peekable();
    let mut quote = None;
    let mut in_word = false;
    let mut after_cd = false;

    while let Some((i, c)) = chars.next() {
        if quote.is_none() {
            if matches!(c, ' ' | '\t') {
                in_word = false;
                continue;
            }
            if c == '&' {
                if after_cd
                    || chars.next()?.1 != '&'
                    || words.first().map(String::as_str) != Some("cd")
                    || !(words.len() == 2 || (words.len() == 3 && words[1] == "--"))
                {
                    return None;
                }
                after_cd = true;
                words.clear();
                offsets.clear();
                in_word = false;
                continue;
            }
            if matches!(c, ';' | '|' | '<' | '>' | '(' | ')') || (c == '#' && !in_word) {
                return None;
            }
        }
        if !in_word {
            words.push(String::new());
            offsets.push(i);
            in_word = true;
        }
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if quote != Some('\'') && c == '\\' {
            let next = chars.next()?.1;
            if quote == Some('"') && !matches!(next, '"' | '$' | '\\' | '\x60') {
                words.last_mut()?.push('\\');
            }
            words.last_mut()?.push(next);
        } else if quote != Some('\'')
            && (c == '\x60' || (c == '$' && chars.peek().is_some_and(|(_, next)| *next == '(')))
        {
            return None;
        } else {
            words.last_mut()?.push(c);
        }
    }
    quote.is_none().then_some((words, offsets))
}

pub fn rewrite_command(cmd: &str, shk_bin: &str) -> Option<String> {
    let cmd = cmd.trim();
    if cmd.contains(['\n', '\r']) {
        return None;
    }
    let (words, offsets) = command_words(cmd)?;
    let mut first = 0;
    while let Some(&offset) = offsets.get(first) {
        if !crate::commands::arguments::is_assignment(&cmd[offset..]) {
            break;
        }
        first += 1;
    }
    if words.get(first)?.as_str() == "command" {
        first += 1;
    }
    let offset = *offsets.get(first)?;
    let (mut env, command) = unwrap_env_prefix(&words[first..]);
    env.extend(
        words[..first]
            .iter()
            .filter_map(|s| s.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    let (program, args) = command.split_first()?;
    if program_basename(program) == "shk" {
        if program == "shk" && shk_bin != "shk" {
            let index = words.len() - command.len();
            let start = offsets[index];
            let end = offsets
                .get(index + 1)
                .map(|&next| cmd[..next].trim_end_matches([' ', '\t']).len())
                .unwrap_or(cmd.len());
            let bin = quote_shk_bin(shk_bin);
            return Some(format!("{}{bin}{}", &cmd[..start], &cmd[end..]));
        }
        return None;
    }
    if !dispatch::is_supported(program, args, &env) {
        return None;
    }
    let bin = quote_shk_bin(shk_bin);
    Some(format!("{}{bin} {}", &cmd[..offset], &cmd[offset..]))
}

fn quote_shk_bin(shk_bin: &str) -> String {
    if shk_bin
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-:".contains(&b))
    {
        shk_bin.to_owned()
    } else {
        format!("'{}'", shk_bin.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Invocations {
        commands: Vec<String>,
        prefixes: Vec<String>,
        runners: Vec<String>,
        insertions: Vec<(String, String)>,
        passthrough: Vec<String>,
    }

    #[test]
    fn invocation_compatibility_matrix() {
        let cases: Invocations =
            serde_json::from_str(include_str!("../../tests/compat/invocations.json")).unwrap();
        let check = |cmd: &str, expected: &str| {
            assert_eq!(
                rewrite_command(cmd, "shk").as_deref(),
                Some(expected),
                "{cmd}"
            );
            assert!(
                rewrite_command(expected, "shk").is_none(),
                "double wrap: {expected}"
            );
        };
        let commands = cases.prefixes.iter().flat_map(|prefix| {
            cases
                .commands
                .iter()
                .map(move |cmd| format!("{prefix}{cmd}"))
        });
        for cmd in commands.chain(cases.runners) {
            let offset = cmd
                .find(" && ")
                .filter(|_| cmd.starts_with("cd "))
                .map_or(0, |i| i + 4);
            check(&cmd, &format!("{}shk {}", &cmd[..offset], &cmd[offset..]));
        }
        for (cmd, expected) in &cases.insertions {
            check(cmd, expected);
        }
        for cmd in &cases.passthrough {
            assert!(
                rewrite_command(cmd, "shk").is_none(),
                "unexpected rewrite: {cmd}"
            );
        }
    }

    #[test]
    fn protects_shell_quoting_and_preserves_original_command_text() {
        let cmd = r#"cd "one && two" && CI='a b' "/my tools/cargo" test 'x | y'"#;
        assert_eq!(
            rewrite_command(cmd, "/tool's dir/shk").unwrap(),
            r#"cd "one && two" && CI='a b' '/tool'\''s dir/shk' "/my tools/cargo" test 'x | y'"#
        );
    }

    #[test]
    fn rewrites_plain_and_env_cargo_commands() {
        assert_eq!(
            rewrite_command("cargo test --offline", "shk").as_deref(),
            Some("shk cargo test --offline")
        );
        assert_eq!(
            rewrite_command(
                "env CARGO_TARGET_DIR=/tmp/t /Users/j/.cargo/bin/cargo check --offline",
                "shk"
            )
            .as_deref(),
            Some("shk env CARGO_TARGET_DIR=/tmp/t /Users/j/.cargo/bin/cargo check --offline")
        );
        assert_eq!(
            rewrite_command("cd /repo && cargo clippy --all-targets", "shk").as_deref(),
            Some("cd /repo && shk cargo clippy --all-targets")
        );
        assert_eq!(
            rewrite_command("git -C /repo status", "shk").as_deref(),
            Some("shk git -C /repo status")
        );
        assert_eq!(
            rewrite_command("git log -n 10", "shk").as_deref(),
            Some("shk git log -n 10")
        );
        assert_eq!(
            rewrite_command("uv run --no-project pytest tests/", "shk").as_deref(),
            Some("shk uv run --no-project pytest tests/")
        );
        assert_eq!(
            rewrite_command("python3 -m pytest -k foo", "shk").as_deref(),
            Some("shk python3 -m pytest -k foo")
        );
        assert_eq!(
            rewrite_command("uv run ruff check src/", "shk").as_deref(),
            Some("shk uv run ruff check src/")
        );
        assert_eq!(
            rewrite_command("pyright src/", "shk").as_deref(),
            Some("shk pyright src/")
        );
        assert_eq!(
            rewrite_command("npx vitest run tests/", "shk").as_deref(),
            Some("shk npx vitest run tests/")
        );
        assert_eq!(
            rewrite_command("node --test tests/a.test.mjs", "shk").as_deref(),
            Some("shk node --test tests/a.test.mjs")
        );
        assert_eq!(
            rewrite_command("xcodebuild -scheme App build", "shk").as_deref(),
            Some("shk xcodebuild -scheme App build")
        );
        assert_eq!(
            rewrite_command("swift test", "shk").as_deref(),
            Some("shk swift test")
        );
        assert_eq!(
            rewrite_command("cargo fmt --check", "shk").as_deref(),
            Some("shk cargo fmt --check")
        );
        assert_eq!(
            rewrite_command("cargo deny --offline check", "shk").as_deref(),
            Some("shk cargo deny --offline check")
        );
        assert_eq!(
            rewrite_command("cargo nextest run", "shk").as_deref(),
            Some("shk cargo nextest run")
        );
        assert_eq!(
            rewrite_command("cargo doc --no-deps", "shk").as_deref(),
            Some("shk cargo doc --no-deps")
        );
        assert_eq!(
            rewrite_command("docker build -t app .", "shk").as_deref(),
            Some("shk docker build -t app .")
        );
        assert_eq!(
            rewrite_command("terraform plan", "shk").as_deref(),
            Some("shk terraform plan")
        );
        assert_eq!(
            rewrite_command("tofu apply -auto-approve", "shk").as_deref(),
            Some("shk tofu apply -auto-approve")
        );
        assert_eq!(
            rewrite_command("ansible-playbook site.yml", "shk").as_deref(),
            Some("shk ansible-playbook site.yml")
        );
        assert_eq!(
            rewrite_command("kubectl get pods -A", "shk").as_deref(),
            Some("shk kubectl get pods -A")
        );
        assert_eq!(
            rewrite_command("gh pr checks 42", "shk").as_deref(),
            Some("shk gh pr checks 42")
        );
    }

    #[test]
    fn leaves_pull_request_and_issue_lists_and_views_alone() {
        for command in [
            "gh pr list -L 10",
            "gh issue list --state open",
            "gh issue view 42",
            "gh pr view 7",
            "env GH_HOST=example.org /usr/bin/gh pr list",
        ] {
            assert!(rewrite_command(command, "shk").is_none(), "{command}");
        }
    }

    #[test]
    fn wraps_typescript_checks_but_leaves_builds_and_workflow_lists_alone() {
        for command in [
            "pnpm exec tsc",
            "env CI=true ./node_modules/.bin/tsc --build",
            "gh run list",
            "env GH_HOST=example.org /usr/bin/gh run list -L 10",
        ] {
            assert!(rewrite_command(command, "shk").is_none(), "{command}");
        }
        for command in [
            "tsc --noEmit",
            "npx tsc --noEmit",
            "npx eslint src",
            "gh run view 42",
        ] {
            assert_eq!(
                rewrite_command(command, "shk"),
                Some(format!("shk {command}"))
            );
        }
    }

    #[test]
    fn skips_non_cargo_pipes_and_already_wrapped() {
        assert!(rewrite_command("git diff main -- src/", "shk").is_none());
        assert!(rewrite_command("git show HEAD", "shk").is_none());
        assert!(rewrite_command("git commit -m 'hi'", "shk").is_none());
        assert!(rewrite_command("cargo fmt", "shk").is_none());
        assert!(rewrite_command("cargo test | head -n 20", "shk").is_none());
        assert!(rewrite_command("shk cargo test", "shk").is_none());
        assert!(rewrite_command("/Users/j/.cargo/bin/shk cargo test", "shk").is_none());
        assert!(
            rewrite_command(
                "/Users/j/.cargo/bin/shk cargo test",
                "/Users/j/.cargo/bin/shk"
            )
            .is_none()
        );
    }

    #[test]
    fn resolves_bare_shk_to_absolute_binary_path() {
        assert_eq!(
            rewrite_command("shk cargo test --lib --offline", "/Users/j/.cargo/bin/shk").as_deref(),
            Some("/Users/j/.cargo/bin/shk cargo test --lib --offline")
        );
        assert_eq!(
            rewrite_command("cd /repo && CI=1 shk git status", "/Users/j/.cargo/bin/shk")
                .as_deref(),
            Some("cd /repo && CI=1 /Users/j/.cargo/bin/shk git status")
        );
        assert_eq!(
            rewrite_command("shk --pretty cargo check", "/tool's dir/shk").as_deref(),
            Some("'/tool'\\''s dir/shk' --pretty cargo check")
        );
        assert!(
            rewrite_command(
                "/Users/j/.cargo/bin/shk cargo test --lib --offline",
                "/Users/j/.cargo/bin/shk"
            )
            .is_none()
        );
    }

    #[test]
    fn resolves_shk_after_env_and_shell_quoting() {
        let bin = "/tools/shk";
        for (command, expected) in [
            ("env CI=1 shk cargo test", "env CI=1 /tools/shk cargo test"),
            (
                "env -- CI=1 'shk'  cargo test",
                "env -- CI=1 /tools/shk  cargo test",
            ),
            (
                "CI=1 /usr/bin/env X='a b' \"shk\" --version",
                "CI=1 /usr/bin/env X='a b' /tools/shk --version",
            ),
            (
                "command \"shk\"\t--version",
                "command /tools/shk\t--version",
            ),
            (
                "cd 'my repo' && env CI=1 sh\\k git status",
                "cd 'my repo' && env CI=1 /tools/shk git status",
            ),
            ("'shk'", "/tools/shk"),
        ] {
            let rewritten = rewrite_command(command, bin).unwrap();
            assert_eq!(rewritten, expected, "{command}");
            assert!(rewrite_command(&rewritten, bin).is_none(), "{rewritten}");
        }
        for command in [
            "env CI=1 '/other path/shk' cargo test",
            "env -i shk cargo test",
            "env CI=1 shk cargo test | head",
            "env CI=1 shk cargo test > result",
            "shk cargo test; git status",
        ] {
            assert!(rewrite_command(command, bin).is_none(), "{command}");
        }
    }

    #[test]
    fn handles_antigravity_pretooluse_payload() {
        let payload = json!({
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "t1",
                "name": "run_command",
                "args": { "CommandLine": "cargo test --offline" }
            }
        });
        let resp = handle_hook_payload(&payload, "/bin/shk").unwrap();
        assert!(resp.get("decision").is_none());
        assert_eq!(
            resp["overwrite"]["CommandLine"],
            "/bin/shk cargo test --offline"
        );

        let passthrough_payload = json!({
            "hookEventName": "PreToolUse",
            "toolCall": {
                "id": "t2",
                "name": "run_command",
                "args": { "CommandLine": "ls -la" }
            }
        });
        assert_eq!(
            handle_hook_payload(&passthrough_payload, "/bin/shk"),
            Some(json!({}))
        );
    }

    #[test]
    fn handles_hermes_vibe_and_copilot_payloads() {
        let hermes = json!({
            "hook_event_name": "pre_tool_call",
            "tool_name": "terminal",
            "tool_input": { "command": "cargo test --offline" }
        });
        let h_resp = handle_hook_payload(&hermes, "/bin/shk").unwrap();
        assert_eq!(h_resp["action"], "modify");
        assert_eq!(h_resp["args"]["command"], "/bin/shk cargo test --offline");

        let vibe = json!({
            "hook_event_name": "pre_tool",
            "tool_name": "bash",
            "tool_input": { "command": "uv run pytest" }
        });
        let v_resp = handle_hook_payload(&vibe, "/bin/shk").unwrap();
        assert_eq!(
            v_resp["hook_specific_output"]["tool_input"]["command"],
            "/bin/shk uv run pytest"
        );

        let copilot = json!({
            "toolName": "bash",
            "toolArgs": "{\"command\":\"git status\"}"
        });
        let c_resp = handle_hook_payload(&copilot, "/bin/shk").unwrap();
        assert!(
            c_resp["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none()
        );
        assert_eq!(
            c_resp["hookSpecificOutput"]["updatedInput"]["command"],
            "/bin/shk git status"
        );

        let claude = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "terraform apply -auto-approve" }
        });
        let cl_resp = handle_hook_payload(&claude, "/bin/shk").unwrap();
        assert!(
            cl_resp["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none()
        );
        assert_eq!(
            cl_resp["hookSpecificOutput"]["updatedInput"]["command"],
            "/bin/shk terraform apply -auto-approve"
        );
    }
}
