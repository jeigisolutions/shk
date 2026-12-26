use crate::contracts::schema::{HookSpec, InitPlan, InstructionsSpec};
use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

const OPENCODE_PLUGIN_CONTENT: &str = include_str!("../../../integrations/opencode/shk.ts");
const HERMES_PLUGIN_YAML: &str = include_str!("../../../integrations/hermes/plugin.yaml");
const HERMES_PLUGIN_PY: &str = include_str!("../../../integrations/hermes/__init__.py");

pub(crate) fn apply(plan: InitPlan<'_>) -> Result<(), String> {
    let shk_md_path = &plan.instructions_path;
    let shk_md_str = shk_md_path.to_string_lossy();
    if !plan.uninstall
        && fs::read_to_string(shk_md_path).ok().as_deref() != Some(plan.instructions.as_str())
    {
        log_action(
            plan.dry_run,
            &format!("Instructions: write {}", shk_md_path.display()),
        );
        write_text_file(shk_md_path, plan.instructions.as_str(), plan.dry_run)?;
    }

    for agent in &plan.agents {
        apply_hook(&agent.label, &agent.hook, &shk_md_str, &plan)?;
        apply_instructions(&agent.label, &agent.instructions, &shk_md_str, &plan)?;
    }

    if plan.uninstall && shk_md_path.exists() {
        log_action(
            plan.dry_run,
            &format!("Instructions: remove {}", shk_md_path.display()),
        );
        if !plan.dry_run {
            let _ = fs::remove_file(shk_md_path);
        }
    }

    Ok(())
}

fn log_action(dry_run: bool, msg: &str) {
    if dry_run {
        println!("[dry-run] {msg}");
    } else {
        println!("{msg}");
    }
}

fn render_template_str(tpl: &str, hook_cmd: &str, shk_md: &str) -> String {
    tpl.replace("{{HOOK_CMD}}", hook_cmd)
        .replace("{{SHK_MD}}", shk_md)
}

fn render_template_value(val: &Value, hook_cmd: &str, shk_md: &str) -> Value {
    match val {
        Value::String(s) => Value::String(render_template_str(s, hook_cmd, shk_md)),
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| render_template_value(v, hook_cmd, shk_md))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), render_template_value(v, hook_cmd, shk_md)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn read_json_object(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Map::new());
    }
    let val: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid JSON in {}: {e}", path.display()))?;
    val.as_object()
        .cloned()
        .ok_or_else(|| format!("expected top-level JSON object in {}", path.display()))
}

fn write_text_file(path: &Path, content: &str, dry_run: bool) -> Result<(), String> {
    if dry_run {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn write_json_object(path: &Path, obj: &Map<String, Value>, dry_run: bool) -> Result<(), String> {
    let mut out = serde_json::to_string_pretty(&Value::Object(obj.clone()))
        .map_err(|e| format!("failed to serialize JSON: {e}"))?;
    out.push('\n');
    write_text_file(path, &out, dry_run)
}

fn is_shk_hook(val: &Value, hook_cmd: &str) -> bool {
    val.get("command")
        .and_then(Value::as_str)
        .is_some_and(|command| {
            // Recognize this installation even when the binary has a custom name.
            // Also accept a standard SHK binary that moved since the previous install.
            command == hook_cmd
                || command.strip_suffix(" hook").is_some_and(|path| {
                    matches!(path.rsplit(['/', '\\']).next(), Some("shk" | "shk.exe"))
                })
        })
}

fn sync_single_file(
    full: &Path,
    label: &str,
    kind: &str,
    content: &str,
    opts: &InitPlan<'_>,
) -> Result<(), String> {
    if opts.uninstall {
        if full.exists() {
            log_action(opts.dry_run, &format!("{label}: remove {}", full.display()));
            if !opts.dry_run {
                fs::remove_file(full)
                    .map_err(|e| format!("failed to remove {}: {e}", full.display()))?;
            }
        }
        return Ok(());
    }
    if fs::read_to_string(full).ok().as_deref() == Some(content) {
        log_action(
            opts.dry_run,
            &format!("{label}: {kind} {} already up to date (ok)", full.display()),
        );
        return Ok(());
    }
    log_action(
        opts.dry_run,
        &format!("{label}: install {kind} -> {}", full.display()),
    );
    write_text_file(full, content, opts.dry_run)
}

fn plugin_file_asset(asset: &str) -> Result<&'static str, String> {
    match asset {
        "opencode" => Ok(OPENCODE_PLUGIN_CONTENT),
        other => Err(format!("unknown plugin file asset `{other}`")),
    }
}

fn plugin_bundle_assets(asset: &str) -> Result<&'static [(&'static str, &'static str)], String> {
    match asset {
        "hermes" => Ok(&[
            ("plugin.yaml", HERMES_PLUGIN_YAML),
            ("__init__.py", HERMES_PLUGIN_PY),
        ]),
        other => Err(format!("unknown plugin bundle asset `{other}`")),
    }
}

fn strip_marked_block(content: &str, start_tag: &str, end_tag: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in content.lines() {
        if line.trim() == start_tag {
            inside = true;
            continue;
        }
        if inside && line.trim() == end_tag {
            inside = false;
            continue;
        }
        if !inside {
            out.push(line);
        }
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    }
}

fn apply_toml_block(
    full: &Path,
    label: &str,
    marker: &str,
    block: &str,
    opts: &InitPlan<'_>,
) -> Result<(), String> {
    let start_tag = format!("# {marker}:start");
    let end_tag = format!("# {marker}:end");
    let existing = if full.exists() {
        fs::read_to_string(full).map_err(|e| format!("failed to read {}: {e}", full.display()))?
    } else {
        if opts.uninstall {
            return Ok(());
        }
        String::new()
    };

    let stripped = strip_marked_block(&existing, &start_tag, &end_tag);
    if opts.uninstall {
        if stripped != existing {
            log_action(
                opts.dry_run,
                &format!("{label}: remove shk hook from {}", full.display()),
            );
            return write_text_file(full, &stripped, opts.dry_run);
        }
        log_action(
            opts.dry_run,
            &format!("{label}: shk hook not present in {} (ok)", full.display()),
        );
        return Ok(());
    }

    let desired_section = format!("{start_tag}\n{block}\n{end_tag}\n");
    if existing.contains(&desired_section) {
        log_action(
            opts.dry_run,
            &format!(
                "{label}: shk hook already configured in {} (ok)",
                full.display()
            ),
        );
        return Ok(());
    }

    let mut next = stripped;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    if !next.is_empty() {
        next.push('\n');
    }
    next.push_str(&desired_section);
    log_action(
        opts.dry_run,
        &format!("{label}: write shk hook to {}", full.display()),
    );
    write_text_file(full, &next, opts.dry_run)
}

fn apply_hook(
    label: &str,
    spec: &HookSpec,
    shk_md: &str,
    opts: &InitPlan<'_>,
) -> Result<(), String> {
    let hook_cmd = &opts.hook_cmd;
    match spec {
        HookSpec::None => Ok(()),
        HookSpec::PretooluseArray {
            path,
            matcher,
            entry,
        } => {
            let full = opts.home.join(path);
            if opts.uninstall && !full.exists() {
                return Ok(());
            }
            let mut root = read_json_object(&full)?;
            let hooks = root
                .entry("hooks")
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .ok_or_else(|| format!("`hooks` is not an object in {}", full.display()))?;
            let pre = hooks
                .entry("PreToolUse")
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| {
                    format!("`hooks.PreToolUse` is not an array in {}", full.display())
                })?;

            let pos = pre
                .iter()
                .position(|e| e.get("matcher").and_then(Value::as_str) == Some(matcher.as_str()));

            if opts.uninstall {
                if let Some(p) = pos
                    && let Some(list) = pre[p].get_mut("hooks").and_then(Value::as_array_mut)
                {
                    let before = list.len();
                    list.retain(|h| !is_shk_hook(h, hook_cmd));
                    if list.len() != before {
                        log_action(
                            opts.dry_run,
                            &format!("{label}: remove shk hook from {}", full.display()),
                        );
                        return write_json_object(&full, &root, opts.dry_run);
                    }
                }
                log_action(
                    opts.dry_run,
                    &format!("{label}: shk hook not present in {} (ok)", full.display()),
                );
                return Ok(());
            }

            let idx = match pos {
                Some(p) => p,
                None => {
                    pre.insert(0, json!({ "matcher": matcher, "hooks": [] }));
                    0
                }
            };
            let list = pre[idx]
                .as_object_mut()
                .and_then(|o| {
                    o.entry("hooks")
                        .or_insert_with(|| Value::Array(Vec::new()))
                        .as_array_mut()
                })
                .ok_or_else(|| format!("invalid hooks list in {}", full.display()))?;

            if list.iter().any(|h| is_shk_hook(h, hook_cmd)) {
                log_action(
                    opts.dry_run,
                    &format!(
                        "{label}: shk hook already configured in {} (ok)",
                        full.display()
                    ),
                );
                return Ok(());
            }

            list.insert(0, render_template_value(entry, hook_cmd, shk_md));
            log_action(
                opts.dry_run,
                &format!("{label}: add `{hook_cmd}` to {}", full.display()),
            );
            write_json_object(&full, &root, opts.dry_run)
        }
        HookSpec::NamedSection {
            path,
            section,
            value,
        } => {
            let full = opts.home.join(path);
            if opts.uninstall && !full.exists() {
                return Ok(());
            }
            let mut data = read_json_object(&full)?;
            if opts.uninstall {
                if data.remove(section).is_some() {
                    log_action(
                        opts.dry_run,
                        &format!("{label}: remove shk hook from {}", full.display()),
                    );
                    return write_json_object(&full, &data, opts.dry_run);
                }
                log_action(
                    opts.dry_run,
                    &format!("{label}: shk hook not present in {} (ok)", full.display()),
                );
                return Ok(());
            }

            let rendered = render_template_value(value, hook_cmd, shk_md);
            if data.get(section) == Some(&rendered) {
                log_action(
                    opts.dry_run,
                    &format!(
                        "{label}: shk hook already configured in {} (ok)",
                        full.display()
                    ),
                );
                return Ok(());
            }
            data.insert(section.clone(), rendered);
            log_action(
                opts.dry_run,
                &format!("{label}: add `{hook_cmd}` to {}", full.display()),
            );
            write_json_object(&full, &data, opts.dry_run)
        }
        HookSpec::JsonFile { path, value } => {
            let full = opts.home.join(path);
            let rendered = render_template_value(value, hook_cmd, shk_md);
            let mut out = serde_json::to_string_pretty(&rendered)
                .map_err(|e| format!("failed to serialize JSON: {e}"))?;
            out.push('\n');
            sync_single_file(&full, label, "hook", &out, opts)
        }
        HookSpec::TomlBlock {
            path,
            marker,
            block,
        } => {
            let full = opts.home.join(path);
            let rendered = render_template_str(block, hook_cmd, shk_md);
            apply_toml_block(&full, label, marker, &rendered, opts)
        }
        HookSpec::PluginFile { asset, path } => {
            let full = opts.home.join(path);
            let content = plugin_file_asset(asset)?;
            sync_single_file(&full, label, "plugin", content, opts)
        }
        HookSpec::PluginBundle { asset, dir } => {
            let full_dir = opts.home.join(dir);
            let files = plugin_bundle_assets(asset)?;
            if opts.uninstall {
                if full_dir.exists() {
                    log_action(
                        opts.dry_run,
                        &format!("{label}: remove {}", full_dir.display()),
                    );
                    if !opts.dry_run {
                        fs::remove_dir_all(&full_dir)
                            .map_err(|e| format!("failed to remove {}: {e}", full_dir.display()))?;
                    }
                }
                return Ok(());
            }
            let up_to_date = files.iter().all(|(name, content)| {
                fs::read_to_string(full_dir.join(name)).ok().as_deref() == Some(*content)
            });
            if up_to_date {
                log_action(
                    opts.dry_run,
                    &format!(
                        "{label}: plugin {} already up to date (ok)",
                        full_dir.display()
                    ),
                );
                return Ok(());
            }
            log_action(
                opts.dry_run,
                &format!("{label}: install plugin -> {}", full_dir.display()),
            );
            for (name, content) in files {
                write_text_file(&full_dir.join(name), content, opts.dry_run)?;
            }
            Ok(())
        }
    }
}

fn apply_instructions(
    label: &str,
    spec: &InstructionsSpec,
    shk_md: &str,
    opts: &InitPlan<'_>,
) -> Result<(), String> {
    let hook_cmd = &opts.hook_cmd;
    match spec {
        InstructionsSpec::None => Ok(()),
        InstructionsSpec::MarkdownLine { path, line } => {
            let full = opts.home.join(path);
            if opts.uninstall && !full.exists() {
                return Ok(());
            }
            let existing = if full.exists() {
                fs::read_to_string(&full)
                    .map_err(|e| format!("failed to read {}: {e}", full.display()))?
            } else {
                String::new()
            };
            let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
            let rendered = render_template_str(line, hook_cmd, shk_md);

            if opts.uninstall {
                let before = lines.len();
                lines.retain(|l| !l.contains("SHK.md"));
                if lines.len() != before {
                    log_action(
                        opts.dry_run,
                        &format!("{label}: remove SHK.md include from {}", full.display()),
                    );
                    let content = if lines.is_empty() {
                        String::new()
                    } else {
                        format!("{}\n", lines.join("\n"))
                    };
                    return write_text_file(&full, &content, opts.dry_run);
                }
                return Ok(());
            }

            if lines.iter().any(|l| l.trim() == rendered) {
                log_action(
                    opts.dry_run,
                    &format!(
                        "{label}: `{rendered}` already present in {} (ok)",
                        full.display()
                    ),
                );
                return Ok(());
            }
            if !lines.is_empty() && !lines.last().is_some_and(|l| l.is_empty()) {
                lines.push(String::new());
            }
            lines.push(rendered.clone());
            log_action(
                opts.dry_run,
                &format!("{label}: add `{rendered}` to {}", full.display()),
            );
            write_text_file(&full, &format!("{}\n", lines.join("\n")), opts.dry_run)
        }
        InstructionsSpec::JsonArray { path, key, value } => {
            let full = opts.home.join(path);
            if opts.uninstall && !full.exists() {
                return Ok(());
            }
            let mut data = read_json_object(&full)?;
            let rendered = render_template_str(value, hook_cmd, shk_md);

            if opts.uninstall {
                if let Some(list) = data.get_mut(key).and_then(Value::as_array_mut) {
                    let before = list.len();
                    list.retain(|x| !x.as_str().is_some_and(|s| s.ends_with("SHK.md")));
                    if list.len() != before {
                        if list.is_empty() {
                            data.remove(key);
                        }
                        log_action(
                            opts.dry_run,
                            &format!("{label}: remove SHK.md from {}", full.display()),
                        );
                        return write_json_object(&full, &data, opts.dry_run);
                    }
                }
                return Ok(());
            }

            let list = data
                .entry(key.clone())
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| format!("`{key}` is not an array in {}", full.display()))?;
            if list.iter().any(|x| x.as_str() == Some(rendered.as_str())) {
                log_action(
                    opts.dry_run,
                    &format!("{label}: `{rendered}` already in {} (ok)", full.display()),
                );
                return Ok(());
            }
            list.insert(0, Value::String(rendered.clone()));
            log_action(
                opts.dry_run,
                &format!("{label}: add `{rendered}` to {}", full.display()),
            );
            write_json_object(&full, &data, opts.dry_run)
        }
    }
}
