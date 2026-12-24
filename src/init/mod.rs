mod patchers;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::init::patchers::{
    AgentSpec, AgentsRegistry, InitOptions, apply_hook, apply_instructions, log_action,
    write_text_file,
};

const AGENTS_JSON: &str = include_str!("../../integrations/agents.json");
const SHK_MD_CONTENT: &str = include_str!("../../integrations/SHK.md");
const CLI_HYGIENE_MD_CONTENT: &str = include_str!("../../integrations/CLI_HYGIENE.md");

fn load_registry() -> Result<AgentsRegistry, String> {
    serde_json::from_str(AGENTS_JSON).map_err(|e| format!("invalid embedded agents.json: {e}"))
}

fn print_init_help(registry: &AgentsRegistry) {
    let flags: String = registry
        .agents
        .iter()
        .map(|a| {
            format!(
                "  --{:<26} Configure {} (~/{})\n",
                a.id, a.label, a.detect_dir
            )
        })
        .collect();
    println!(
        "\
USAGE:
  shk init [OPTIONS]

Wire Shrink (shk) hooks and core SHK.md instructions into detected coding agents (defined in integrations/agents.json).
By default, installs hooks/plugins + core SHK.md only (without optional CLI token hygiene rules for untouched tools).

OPTIONS:
  --all, --with-hygiene        Also include optional CLI_HYGIENE.md rules for untouched tools (ps, rg, tail, ls, gh api)
{flags}  --dry-run                    Print planned actions without modifying any files
  --uninstall                  Remove shk hooks, plugins, and SHK.md references
  -h, --help                   Show this help"
    );
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn apply_init(
    registry: &AgentsRegistry,
    home: &Path,
    shk_bin: &str,
    opts: &InitOptions,
) -> Result<(), String> {
    let active: Vec<&AgentSpec> = registry
        .agents
        .iter()
        .filter(|a| {
            if opts.selected.is_empty() {
                home.join(&a.detect_dir).is_dir()
            } else {
                opts.selected.contains(&a.id)
            }
        })
        .collect();

    if active.is_empty() {
        println!(
            "No supported coding agent config directories detected under {}.",
            home.display()
        );
        println!("Run `shk init --help` to target a specific agent.");
        return Ok(());
    }

    let hook_cmd = format!("{shk_bin} hook");
    let shk_md_path = home.join(&registry.instructions_dest);
    let shk_md_str = shk_md_path.to_string_lossy().into_owned();

    let desired_md = if opts.with_hygiene {
        format!("{}\n{}", SHK_MD_CONTENT.trim_end(), CLI_HYGIENE_MD_CONTENT)
    } else {
        SHK_MD_CONTENT.to_string()
    };

    if !opts.uninstall && fs::read_to_string(&shk_md_path).ok().as_deref() != Some(&desired_md) {
        log_action(
            opts.dry_run,
            &format!("Instructions: write {}", shk_md_path.display()),
        );
        write_text_file(&shk_md_path, &desired_md, opts.dry_run)?;
    }

    for agent in active {
        apply_hook(
            home,
            &agent.label,
            &agent.hook,
            &hook_cmd,
            &shk_md_str,
            opts,
        )?;
        apply_instructions(
            home,
            &agent.label,
            &agent.instructions,
            &hook_cmd,
            &shk_md_str,
            opts,
        )?;
    }

    if opts.uninstall && shk_md_path.exists() {
        log_action(
            opts.dry_run,
            &format!("Instructions: remove {}", shk_md_path.display()),
        );
        if !opts.dry_run {
            let _ = fs::remove_file(&shk_md_path);
        }
    }

    Ok(())
}

pub fn run_init(args: &[String]) -> i32 {
    let registry = match load_registry() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("shk init: {err}");
            return 1;
        }
    };

    let known_ids: HashSet<&str> = registry.agents.iter().map(|a| a.id.as_str()).collect();
    let mut opts = InitOptions::default();

    for arg in args {
        match arg.as_str() {
            "--all" | "--with-hygiene" | "--with-instructions" => opts.with_hygiene = true,
            "--dry-run" => opts.dry_run = true,
            "--uninstall" => opts.uninstall = true,
            "-h" | "--help" => {
                print_init_help(&registry);
                return 0;
            }
            other => {
                if let Some(id) = other.strip_prefix("--")
                    && known_ids.contains(id)
                {
                    opts.selected.insert(id.to_string());
                } else {
                    eprintln!("shk init: unknown option `{other}` (run `shk init --help`)");
                    return 2;
                }
            }
        }
    }

    let Some(home) = home_dir() else {
        eprintln!("shk init: could not determine home directory");
        return 1;
    };
    let shk_bin = env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_string))
        .unwrap_or_else(|| "shk".to_string());

    if let Err(err) = apply_init(&registry, &home, &shk_bin, &opts) {
        eprintln!("shk init: {err}");
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_home(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("shk-init-test-{tag}-{nanos}"));
        fs::create_dir_all(dir.join(".claude")).unwrap();
        fs::create_dir_all(dir.join(".gemini").join("config")).unwrap();
        fs::create_dir_all(dir.join(".hermes")).unwrap();
        fs::create_dir_all(dir.join(".vibe")).unwrap();
        dir
    }

    #[test]
    fn default_init_wires_hooks_and_core_shk_md_without_hygiene() {
        let registry = load_registry().unwrap();
        let home = temp_home("core-only");
        let opts = InitOptions::default();
        apply_init(&registry, &home, "/bin/shk", &opts).unwrap();

        let claude = fs::read_to_string(home.join(".claude/settings.json")).unwrap();
        assert!(claude.contains("/bin/shk hook"));
        let claude_md = fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap();
        assert_eq!(claude_md.matches("SHK.md").count(), 1);
        let shk_md = fs::read_to_string(home.join(".config/shk/SHK.md")).unwrap();
        assert!(shk_md.contains("shk cargo check"));
        assert!(!shk_md.contains("CLI Token Hygiene"));

        let gemini = fs::read_to_string(home.join(".gemini/config/hooks.json")).unwrap();
        assert!(gemini.contains("/bin/shk hook"));

        assert!(home.join(".hermes/plugins/shk/plugin.yaml").exists());
        assert!(home.join(".hermes/plugins/shk/__init__.py").exists());

        let vibe = fs::read_to_string(home.join(".vibe/hooks.toml")).unwrap();
        assert!(vibe.contains("type = \"pre_tool\""));
        assert!(vibe.contains("/bin/shk hook"));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn init_all_adds_hygiene_rules_and_uninstall_removes_everything() {
        let registry = load_registry().unwrap();
        let home = temp_home("all");
        let opts = InitOptions {
            with_hygiene: true,
            ..InitOptions::default()
        };
        apply_init(&registry, &home, "/bin/shk", &opts).unwrap();
        apply_init(&registry, &home, "/bin/shk", &opts).unwrap();

        let claude_md = fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap();
        assert_eq!(claude_md.matches("SHK.md").count(), 1);
        let shk_md = fs::read_to_string(home.join(".config/shk/SHK.md")).unwrap();
        assert!(shk_md.contains("shk cargo check"));
        assert!(shk_md.contains("CLI Token Hygiene"));

        let uninstall = InitOptions {
            uninstall: true,
            ..InitOptions::default()
        };
        apply_init(&registry, &home, "/bin/shk", &uninstall).unwrap();

        let claude_json = fs::read_to_string(home.join(".claude/settings.json")).unwrap();
        assert!(!claude_json.contains("/bin/shk hook"));
        assert!(!home.join(".hermes/plugins/shk").exists());
        let vibe_after = fs::read_to_string(home.join(".vibe/hooks.toml")).unwrap();
        assert!(!vibe_after.contains("name = \"shk\""));
        assert!(!home.join(".config/shk/SHK.md").exists());

        let _ = fs::remove_dir_all(&home);
    }
}
