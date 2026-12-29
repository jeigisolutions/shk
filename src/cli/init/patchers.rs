use crate::contracts::schema::{
    ExistingInstructions, HookSpec, InitPlan, InstructionsSpec, UpdateInstallPlan,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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

pub(crate) fn inspect_instructions(path: &Path) -> ExistingInstructions {
    match fs::read_to_string(path) {
        Ok(text) if text.contains("## CLI Token Hygiene") => ExistingInstructions::WithHygiene,
        Ok(_) => ExistingInstructions::CoreOnly,
        Err(_) => ExistingInstructions::Missing,
    }
}

fn validate_release_base_url(base_url: &str) -> Result<&str, String> {
    let base = base_url.trim_end_matches('/');
    if base.starts_with("https://") || base.starts_with("file://") {
        Ok(base)
    } else {
        Err("release base URL must use https://".to_string())
    }
}

pub(crate) fn resolve_latest_tag(base_url: &str) -> Result<String, String> {
    let base = validate_release_base_url(base_url)?;
    let latest_url = format!("{base}/latest");
    if base.starts_with("file://") {
        let out = Command::new("curl")
            .args(["-fsSL", "--max-time", "30", &latest_url])
            .output()
            .map_err(|e| format!("failed to invoke `curl`: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "failed to fetch {latest_url}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }

    let sink = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new("curl")
        .args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSLI",
            "--retry",
            "2",
            "--max-time",
            "30",
            "-o",
            sink,
            "-w",
            "%{url_effective}",
            &latest_url,
        ])
        .output()
        .map_err(|e| format!("failed to invoke `curl`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "failed to query latest release from GitHub: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let effective = String::from_utf8_lossy(&out.stdout);
    let effective = effective.trim().trim_end_matches('/');
    let (_, tag) = effective
        .rsplit_once("/tag/")
        .ok_or_else(|| format!("unexpected release redirect URL: {effective}"))?;
    Ok(tag.to_string())
}

fn curl_fetch_file(url: &str, dest: &Path) -> Result<(), String> {
    let dest_str = dest
        .to_str()
        .ok_or_else(|| format!("non-UTF-8 destination path {}", dest.display()))?;
    let mut cmd = Command::new("curl");
    if url.starts_with("https://") {
        cmd.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    let out = cmd
        .args([
            "-fsSL",
            "--retry",
            "2",
            "--max-time",
            "120",
            "-o",
            dest_str,
            url,
        ])
        .output()
        .map_err(|e| format!("failed to invoke `curl`: {e}"))?;
    if !out.status.success() {
        let detail = String::from_utf8_lossy(&out.stderr);
        let suffix = if detail.trim().is_empty() {
            String::new()
        } else {
            format!(" ({})", detail.trim())
        };
        return Err(format!("download failed for {url}{suffix}"));
    }
    Ok(())
}

pub(crate) fn parse_expected_sha256(
    checksums_text: &str,
    artifact: &str,
) -> Result<String, String> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(hash), Some(raw_name), None) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let name = raw_name.strip_prefix('*').unwrap_or(raw_name);
        if name == artifact {
            if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Ok(hash.to_ascii_lowercase());
            }
            return Err(format!(
                "malformed SHA-256 entry for {artifact} in SHA256SUMS.txt"
            ));
        }
    }
    Err(format!(
        "missing SHA-256 entry for {artifact} in SHA256SUMS.txt"
    ))
}

pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        for (slot, delta) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = String::with_capacity(64);
    for word in state {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

struct TempWorkDir(PathBuf);

impl TempWorkDir {
    fn create() -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("system clock error: {e}"))?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("shk-upd-{}-{stamp}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).map_err(|e| {
            format!(
                "failed to create temporary directory {}: {e}",
                dir.display()
            )
        })?;
        Ok(Self(dir))
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn extract_archive(archive: &Path, ext: &str, extract_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(extract_dir)
        .map_err(|e| format!("failed to create {}: {e}", extract_dir.display()))?;
    let flag = if ext == "tar.gz" { "-xzf" } else { "-xf" };
    let status = Command::new("tar")
        .arg(flag)
        .arg(archive)
        .arg("-C")
        .arg(extract_dir)
        .status();
    if status.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    #[cfg(windows)]
    if ext == "zip" {
        let ps = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                archive.display().to_string().replace('\'', "''"),
                extract_dir.display().to_string().replace('\'', "''")
            ))
            .status()
            .map_err(|e| format!("failed to extract zip archive: {e}"))?;
        if ps.success() {
            return Ok(());
        }
    }
    Err(format!(
        "failed to extract release archive {}",
        archive.display()
    ))
}

fn replace_executable(extracted: &Path, dest: &Path) -> Result<(), String> {
    let parent = dest
        .parent()
        .ok_or_else(|| format!("invalid executable path {}", dest.display()))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staged = parent.join(format!(".shk-staged-{}-{stamp}", std::process::id()));
    fs::copy(extracted, &staged)
        .map_err(|e| format!("cannot stage new binary in {} ({e})", parent.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&staged);
            return Err(format!("failed to set executable permissions: {e}"));
        }
        if let Err(e) = fs::rename(&staged, dest) {
            let _ = fs::remove_file(&staged);
            return Err(format!("failed to replace {}: {e}", dest.display()));
        }
    }

    #[cfg(windows)]
    {
        let backup = dest.with_extension("exe.old");
        let _ = fs::remove_file(&backup);
        if dest.exists()
            && let Err(e) = fs::rename(dest, &backup)
        {
            let _ = fs::remove_file(&staged);
            return Err(format!(
                "failed to move running executable {}: {e}",
                dest.display()
            ));
        }
        if let Err(e) = fs::rename(&staged, dest) {
            let _ = fs::rename(&backup, dest);
            let _ = fs::remove_file(&staged);
            return Err(format!("failed to install {}: {e}", dest.display()));
        }
        let _ = fs::remove_file(&backup);
    }

    Ok(())
}

pub(crate) fn install_release(plan: &UpdateInstallPlan) -> Result<(), String> {
    let base = validate_release_base_url(&plan.base_url)?;
    let dest = fs::canonicalize(&plan.target_exe).unwrap_or_else(|_| plan.target_exe.clone());
    let work = TempWorkDir::create()?;

    let checksums_url = format!("{base}/download/{}/SHA256SUMS.txt", plan.tag);
    let checksums_path = work.0.join("SHA256SUMS.txt");
    curl_fetch_file(&checksums_url, &checksums_path)?;
    let checksums_text = fs::read_to_string(&checksums_path)
        .map_err(|e| format!("failed to read downloaded SHA256SUMS.txt: {e}"))?;
    let expected_sha = parse_expected_sha256(&checksums_text, &plan.artifact)?;

    let archive_url = format!("{base}/download/{}/{}", plan.tag, plan.artifact);
    let archive_path = work.0.join(&plan.artifact);
    curl_fetch_file(&archive_url, &archive_path)?;
    let archive_bytes = fs::read(&archive_path)
        .map_err(|e| format!("failed to read downloaded {}: {e}", plan.artifact))?;
    let actual_sha = sha256_hex(&archive_bytes);
    if actual_sha != expected_sha {
        return Err(format!(
            "SHA-256 checksum mismatch for {} (expected {expected_sha}, got {actual_sha})",
            plan.artifact
        ));
    }

    let extract_dir = work.0.join("extract");
    extract_archive(&archive_path, plan.ext, &extract_dir)?;
    let bin_name = if cfg!(windows) { "shk.exe" } else { "shk" };
    let extracted = extract_dir.join(bin_name);
    let meta = fs::symlink_metadata(&extracted)
        .map_err(|e| format!("archive did not contain `{bin_name}`: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("archive entry `{bin_name}` is not a regular file"));
    }

    replace_executable(&extracted, &dest)?;

    if let Some(with_hygiene) = plan.refresh_init {
        let mut cmd = Command::new(&plan.target_exe);
        cmd.arg("init");
        if with_hygiene {
            cmd.arg("--all");
        }
        let status = cmd
            .status()
            .map_err(|e| format!("binary updated, but failed to invoke `shk init`: {e}"))?;
        if !status.success() {
            return Err("binary updated, but `shk init` exited with an error".to_string());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parses_checksums_file_and_rejects_missing_or_invalid_hashes() {
        let digest = "3d3160d50aa030a14b8d09c51b16f3edf2915694a490db4112c47af46154aec7";
        let upper = digest.to_ascii_uppercase();
        let text = format!(
            "{upper}  shk-aarch64-apple-darwin.tar.gz\n{digest} *shk-x86_64-pc-windows-msvc.zip\n"
        );
        assert_eq!(
            parse_expected_sha256(&text, "shk-aarch64-apple-darwin.tar.gz").unwrap(),
            digest
        );
        assert_eq!(
            parse_expected_sha256(&text, "shk-x86_64-pc-windows-msvc.zip").unwrap(),
            digest
        );
        assert!(parse_expected_sha256(&text, "shk-other.tar.gz").is_err());
        assert!(
            parse_expected_sha256("not-a-sha  shk-other.tar.gz\n", "shk-other.tar.gz").is_err()
        );
    }

    #[test]
    fn rejects_insecure_http_release_base_urls() {
        assert!(
            validate_release_base_url("https://github.com/jeigisolutions/shk/releases").is_ok()
        );
        assert!(validate_release_base_url("file:///tmp/shk-releases").is_ok());
        assert!(validate_release_base_url("http://example.com/releases").is_err());
    }
}
