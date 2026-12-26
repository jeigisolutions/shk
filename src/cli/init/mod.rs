pub(crate) mod patchers;

use serde::Deserialize;
use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use crate::contracts::schema::{AgentSpec, InitPlan};

#[derive(Deserialize)]
struct AgentsRegistry {
    instructions_dest: String,
    agents: Vec<AgentSpec>,
}

#[derive(Default)]
struct InitOptions {
    with_hygiene: bool,
    dry_run: bool,
    uninstall: bool,
    selected: HashSet<String>,
}

const AGENTS_JSON: &str = include_str!("../../../integrations/agents.json");
const SHK_MD_CONTENT: &str = include_str!("../../../integrations/SHK.md");
const CLI_HYGIENE_MD_CONTENT: &str = include_str!("../../../integrations/CLI_HYGIENE.md");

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

fn plan_init<'a>(
    registry: &'a AgentsRegistry,
    home: &'a Path,
    shk_bin: &str,
    opts: &InitOptions,
) -> Option<InitPlan<'a>> {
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
        return None;
    }

    let hook_cmd = format!("{shk_bin} hook");
    let shk_md_path = home.join(&registry.instructions_dest);

    let desired_md = if opts.with_hygiene {
        format!("{}\n{}", SHK_MD_CONTENT.trim_end(), CLI_HYGIENE_MD_CONTENT)
    } else {
        SHK_MD_CONTENT.to_string()
    };

    Some(InitPlan {
        home,
        agents: active,
        hook_cmd,
        instructions_path: shk_md_path,
        instructions: desired_md,
        dry_run: opts.dry_run,
        uninstall: opts.uninstall,
    })
}

pub fn run_init(args: &[String], apply: impl FnOnce(InitPlan<'_>) -> Result<(), String>) -> i32 {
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

    if let Some(plan) = plan_init(&registry, &home, &shk_bin, &opts)
        && let Err(err) = apply(plan)
    {
        eprintln!("shk init: {err}");
        return 1;
    }
    0
}
