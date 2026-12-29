pub(crate) mod patchers;

use serde::Deserialize;
use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use crate::contracts::schema::{AgentSpec, ExistingInstructions, InitPlan, UpdateInstallPlan};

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

    let base_md = if Path::new(shk_bin).is_absolute() {
        format!(
            "{}\n\n- Binary path: `{shk_bin}` (use this if bare `shk` is not on a non-interactive shell `PATH`).\n",
            SHK_MD_CONTENT.trim_end()
        )
    } else {
        SHK_MD_CONTENT.to_string()
    };

    let desired_md = if opts.with_hygiene {
        format!("{}\n{}", base_md.trim_end(), CLI_HYGIENE_MD_CONTENT)
    } else {
        base_md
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

    if let Some(plan) = plan_init(&registry, &home, &shk_bin, &opts) {
        let warn_path = !plan.uninstall;
        if let Err(err) = apply(plan) {
            eprintln!("shk init: {err}");
            return 1;
        }
        if warn_path {
            warn_if_not_on_login_path(&shk_bin);
        }
    }
    0
}

#[cfg(unix)]
fn warn_if_not_on_login_path(shk_bin: &str) {
    let shell = env::var("SHELL")
        .ok()
        .filter(|s| s.ends_with("/zsh") || s.ends_with("/bash"))
        .unwrap_or_else(|| "/bin/sh".to_string());
    // A terminal's custom PATH must not mask missing agent-shell setup.
    let reachable = std::process::Command::new(&shell)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .args([
            "-lc",
            "resolved=$(command -v shk) && [ \"$resolved\" -ef \"$1\" ]",
            "shk-path-check",
            shk_bin,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if reachable {
        return;
    }
    let profile = if shell.ends_with("/zsh") {
        "~/.zprofile"
    } else if shell.ends_with("/bash") {
        "~/.bash_profile"
    } else {
        "~/.profile"
    };
    let bin_dir = Path::new(shk_bin)
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "$HOME/.local/bin".to_string());
    eprintln!(
        "\nWarning: this SHK installation is not reachable as `shk` from a clean non-interactive login shell PATH ({shell} -lc)."
    );
    eprintln!(
        "Hook-rewritten commands use `{shk_bin}` automatically, but manual `shk ...` calls in compound scripts will fail unless you symlink it into a default PATH dir (e.g. `ln -sf \"{shk_bin}\" /opt/homebrew/bin/shk`) or add `export PATH=\"{bin_dir}:$PATH\"` to {profile}."
    );
}

#[cfg(not(unix))]
fn warn_if_not_on_login_path(_shk_bin: &str) {}

const DEFAULT_RELEASE_BASE_URL: &str = "https://github.com/jeigisolutions/shk/releases";

#[derive(Default)]
struct UpdateOptions {
    check: bool,
    no_init: bool,
    requested_version: Option<String>,
}

fn print_update_help() {
    println!(
        "\
USAGE:
  shk update [OPTIONS]

Download, verify (SHA-256), and install a Shrink (shk) release binary in place.
If `shk init` was previously run, automatically refreshes ~/.config/shk/SHK.md and agent hooks (preserving `--all` hygiene rules if present).

OPTIONS:
  --check                      Check for a newer release without downloading or modifying files
  --version <vX.Y.Z>           Install (or check) a specific release version
  --no-init                    Update the binary only; skip refreshing agent instructions and hooks
  -h, --help                   Show this help"
    );
}

pub(crate) fn normalize_release_version(raw: &str) -> Result<(String, (u32, u32, u32)), String> {
    let trimmed = raw.trim();
    let numeric = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let mut parts = numeric.split('.');
    let (Some(maj_s), Some(min_s), Some(pat_s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(format!(
            "invalid release version `{raw}` (expected `vX.Y.Z` or `X.Y.Z`)"
        ));
    };
    let parse_part = |s: &str| -> Result<u32, String> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!(
                "invalid release version `{raw}` (expected `vX.Y.Z` or `X.Y.Z`)"
            ));
        }
        s.parse::<u32>()
            .map_err(|_| format!("version component out of range in `{raw}`"))
    };
    let tuple = (parse_part(maj_s)?, parse_part(min_s)?, parse_part(pat_s)?);
    Ok((format!("v{}.{}.{}", tuple.0, tuple.1, tuple.2), tuple))
}

pub(crate) fn release_target_for(
    os: &str,
    arch: &str,
) -> Result<(&'static str, &'static str), String> {
    match (os, arch) {
        ("macos", "aarch64") => Ok(("aarch64-apple-darwin", "tar.gz")),
        ("macos", "x86_64") => Ok(("x86_64-apple-darwin", "tar.gz")),
        ("linux", "x86_64") => Ok(("x86_64-unknown-linux-gnu", "tar.gz")),
        ("linux", "aarch64") => Ok(("aarch64-unknown-linux-gnu", "tar.gz")),
        ("windows", "x86_64") => Ok(("x86_64-pc-windows-msvc", "zip")),
        _ => Err(format!(
            "no pre-built release binary for {os}/{arch}; build from source with `cargo install --git https://github.com/jeigisolutions/shk.git`"
        )),
    }
}

pub fn run_update(
    args: &[String],
    inspect_instructions: impl FnOnce(&Path) -> ExistingInstructions,
    resolve_latest_tag: impl FnOnce(&str) -> Result<String, String>,
    install_release: impl FnOnce(&UpdateInstallPlan) -> Result<(), String>,
) -> i32 {
    let mut opts = UpdateOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => opts.check = true,
            "--no-init" => opts.no_init = true,
            "-h" | "--help" => {
                print_update_help();
                return 0;
            }
            "--version" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("shk update: `--version` requires a value (e.g. `v0.2.0`)");
                    return 2;
                };
                opts.requested_version = Some(val.clone());
                i += 1;
            }
            other => {
                if let Some(val) = other.strip_prefix("--version=") {
                    opts.requested_version = Some(val.to_string());
                } else {
                    eprintln!("shk update: unknown option `{other}` (run `shk update --help`)");
                    return 2;
                }
            }
        }
        i += 1;
    }

    let current_ver = env!("CARGO_PKG_VERSION");
    let Ok((_, current_semver)) = normalize_release_version(current_ver) else {
        eprintln!("shk update: invalid compiled package version `{current_ver}`");
        return 1;
    };

    let explicit_target = match &opts.requested_version {
        Some(raw) => match normalize_release_version(raw) {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                eprintln!("shk update: {err}");
                return 2;
            }
        },
        None => None,
    };

    let (triple, ext) = match release_target_for(env::consts::OS, env::consts::ARCH) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("shk update: {err}");
            return 1;
        }
    };

    let base_url = env::var("SHK_RELEASE_BASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_RELEASE_BASE_URL.to_string())
        .trim_end_matches('/')
        .to_string();

    let (target_tag, target_semver, is_explicit) = match explicit_target {
        Some((tag, semver)) => (tag, semver, true),
        None => {
            let raw_tag = match resolve_latest_tag(&base_url) {
                Ok(t) => t,
                Err(err) => {
                    eprintln!("shk update: {err}");
                    return 1;
                }
            };
            match normalize_release_version(&raw_tag) {
                Ok((tag, semver)) => (tag, semver, false),
                Err(err) => {
                    eprintln!("shk update: invalid upstream release tag `{raw_tag}`: {err}");
                    return 1;
                }
            }
        }
    };

    if opts.check {
        if is_explicit {
            if target_semver == current_semver {
                println!("shk v{current_ver} is already at {target_tag}.");
            } else {
                println!(
                    "Target release: v{current_ver} -> {target_tag} (run `shk update --version {target_tag}` to install)."
                );
            }
        } else if target_semver <= current_semver {
            println!("shk v{current_ver} is up to date (latest: {target_tag}).");
        } else {
            println!(
                "Update available: v{current_ver} -> {target_tag} (run `shk update` to install)."
            );
        }
        return 0;
    }

    if is_explicit {
        if target_semver == current_semver {
            println!("shk v{current_ver} is already at {target_tag}.");
            return 0;
        }
    } else if target_semver <= current_semver {
        println!("shk v{current_ver} is already up to date.");
        return 0;
    }

    let target_exe = match env::current_exe() {
        Ok(path) => path,
        Err(err) => {
            eprintln!("shk update: could not determine current executable path: {err}");
            return 1;
        }
    };

    let refresh_init = if opts.no_init {
        None
    } else if let (Some(home), Ok(registry)) = (home_dir(), load_registry()) {
        match inspect_instructions(&home.join(&registry.instructions_dest)) {
            ExistingInstructions::Missing => None,
            ExistingInstructions::CoreOnly => Some(false),
            ExistingInstructions::WithHygiene => Some(true),
        }
    } else {
        None
    };

    let artifact = format!("shk-{triple}.{ext}");
    println!("Updating shk v{current_ver} -> {target_tag} ({artifact})...");
    let plan = UpdateInstallPlan {
        base_url,
        tag: target_tag.clone(),
        artifact,
        ext,
        target_exe,
        refresh_init,
    };
    if let Err(err) = install_release(&plan) {
        eprintln!("shk update: {err}");
        return 1;
    }
    println!("Updated shk to {target_tag}.");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_semver_tags_and_rejects_malformed_inputs() {
        assert_eq!(
            normalize_release_version("0.2.0").unwrap(),
            ("v0.2.0".to_string(), (0, 2, 0))
        );
        assert_eq!(
            normalize_release_version("  v1.14.3 ").unwrap(),
            ("v1.14.3".to_string(), (1, 14, 3))
        );
        for bad in [
            "",
            "v",
            "0.2",
            "0.2.0.1",
            "v0.2.0-rc1",
            "../0.2.0",
            "v0.2.x",
            "0.-1.0",
        ] {
            assert!(normalize_release_version(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn resolves_all_five_supported_release_targets() {
        assert_eq!(
            release_target_for("macos", "aarch64").unwrap(),
            ("aarch64-apple-darwin", "tar.gz")
        );
        assert_eq!(
            release_target_for("macos", "x86_64").unwrap(),
            ("x86_64-apple-darwin", "tar.gz")
        );
        assert_eq!(
            release_target_for("linux", "x86_64").unwrap(),
            ("x86_64-unknown-linux-gnu", "tar.gz")
        );
        assert_eq!(
            release_target_for("linux", "aarch64").unwrap(),
            ("aarch64-unknown-linux-gnu", "tar.gz")
        );
        assert_eq!(
            release_target_for("windows", "x86_64").unwrap(),
            ("x86_64-pc-windows-msvc", "zip")
        );
        assert!(release_target_for("freebsd", "x86_64").is_err());
    }
}
