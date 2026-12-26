use std::sync::OnceLock;

use serde::Deserialize;

use crate::ansible::{detect_ansible_playbook, run_ansible_playbook};
use crate::cargo::{CargoMode, detect_cargo_mode, run_cargo};
use crate::docker::{detect_docker_build, run_docker_build};
use crate::gh::{GhMode, detect_gh_mode, run_gh};
use crate::git::{GitMode, detect_git_mode, run_git};
use crate::js::{JsMode, detect_js_mode, run_js};
use crate::kubectl::{KubectlMode, detect_kubectl_mode, run_kubectl};
use crate::python::pytest::{detect_pytest_insert_idx, run_pytest};
use crate::python::{PythonCheckMode, detect_python_check, run_python_check};
use crate::terraform::{TerraformMode, detect_terraform_mode, run_terraform};
use crate::util::{is_python_bin, program_basename, runner_flags};
use crate::xcode::{XcodeMode, detect_swift_mode, detect_xcode_mode, run_xcodebuild};

const TOOLS_JSON: &str = include_str!("../integrations/tools.json");

#[derive(Debug, Deserialize)]
struct ToolsRegistry {
    tools: Vec<ToolSpec>,
}

#[derive(Debug, Deserialize)]
struct ToolSpec {
    id: String,
    label: String,
    summary: String,
    binaries: Vec<String>,
    #[serde(default)]
    runners: Vec<String>,
    #[serde(default)]
    config_files: Vec<String>,
}

fn registry() -> &'static ToolsRegistry {
    static REGISTRY: OnceLock<ToolsRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(TOOLS_JSON).expect("embedded integrations/tools.json must be valid")
    })
}

fn spec_matches_program(spec: &ToolSpec, base: &str) -> bool {
    if spec.binaries.iter().any(|b| b == base) {
        return true;
    }
    if spec.runners.iter().any(|r| r == base) {
        return true;
    }
    is_python_bin(base) && spec.runners.iter().any(|r| r == "python" || r == "python3")
}

pub enum ResolvedCommand {
    Npm,
    Cmake,
    Junit(crate::junit::Runner),
    Lint(crate::lint::Linter, &'static [String]),
    Go(crate::go::GoCommand),
    Cargo {
        mode: CargoMode,
        sub_idx: usize,
    },
    Git {
        mode: GitMode,
        sub_idx: usize,
    },
    Pytest {
        insert_idx: usize,
    },
    Python {
        mode: PythonCheckMode,
        insert_idx: usize,
    },
    Js {
        mode: JsMode,
        insert_idx: usize,
    },
    Xcode {
        mode: XcodeMode,
    },
    Docker {
        insert_idx: usize,
    },
    Terraform {
        mode: TerraformMode,
        insert_idx: usize,
    },
    Ansible,
    Kubectl {
        mode: KubectlMode,
        sub_idx: usize,
    },
    Gh {
        mode: GhMode,
    },
}

impl ResolvedCommand {
    pub fn run(
        self,
        program: &str,
        env_vars: &[(String, String)],
        args: &[String],
        pretty: bool,
    ) -> i32 {
        match self {
            Self::Npm => {
                crate::execution::execute(program, env_vars, args, pretty, crate::npm::extract)
            }
            Self::Cmake => crate::cmake::run(program, env_vars, args, pretty),
            Self::Junit(cmd) => cmd.run(program, env_vars, args, pretty),
            Self::Lint(cmd, configs) => cmd.run(program, env_vars, args, pretty, configs),
            Self::Go(cmd) => cmd.run(program, env_vars, args, pretty),
            Self::Cargo { mode, sub_idx } => {
                run_cargo(program, env_vars, args, mode, sub_idx, pretty)
            }
            Self::Git { mode, sub_idx } => run_git(program, env_vars, args, mode, sub_idx, pretty),
            Self::Pytest { insert_idx } => run_pytest(program, env_vars, args, insert_idx, pretty),
            Self::Python { mode, insert_idx } => {
                run_python_check(program, env_vars, args, mode, insert_idx, pretty)
            }
            Self::Js { mode, insert_idx } => {
                run_js(program, env_vars, args, mode, insert_idx, pretty)
            }
            Self::Xcode { mode } => run_xcodebuild(program, env_vars, args, mode, pretty),
            Self::Docker { insert_idx } => {
                run_docker_build(program, env_vars, args, insert_idx, pretty)
            }
            Self::Terraform { mode, insert_idx } => {
                run_terraform(program, env_vars, args, mode, insert_idx, pretty)
            }
            Self::Ansible => run_ansible_playbook(program, env_vars, args, pretty),
            Self::Kubectl { mode, sub_idx } => {
                run_kubectl(program, env_vars, args, mode, sub_idx, pretty)
            }
            Self::Gh { mode } => run_gh(program, env_vars, args, mode, pretty),
        }
    }
}

fn detect_by_id(
    spec: &'static ToolSpec,
    program: &str,
    args: &[String],
    env_vars: &[(String, String)],
) -> Option<ResolvedCommand> {
    let id = spec.id.as_str();
    let args = if program_basename(program) == "xcrun" {
        let tool = runner_flags(args, 0, &["-sdk", "--sdk", "-toolchain", "--toolchain"])?;
        if args.get(tool)? != id
            || args[..tool].iter().any(|a| {
                a.trim_start_matches('-').starts_with("show-sdk-")
                    || matches!(a.as_str(), "-f" | "--find" | "-h" | "-help" | "-version")
            })
        {
            return None;
        }
        &args[tool + 1..]
    } else {
        args
    };
    match id {
        "npm" if crate::npm::supported(args) => Some(ResolvedCommand::Npm),
        "cmake" if crate::cmake::supported(args) => Some(ResolvedCommand::Cmake),
        "ctest" | "mvn" | "gradle" => {
            crate::junit::Runner::detect(id, args).map(ResolvedCommand::Junit)
        }
        "pylint" => crate::lint::Linter::pylint(program, args)
            .map(|cmd| ResolvedCommand::Lint(cmd, &spec.config_files)),
        "golangci-lint" => crate::lint::Linter::golangci(args)
            .map(|cmd| ResolvedCommand::Lint(cmd, &spec.config_files)),
        "go" => crate::go::detect(args, env_vars).map(ResolvedCommand::Go),
        "cargo" => {
            detect_cargo_mode(args).map(|(mode, sub_idx)| ResolvedCommand::Cargo { mode, sub_idx })
        }
        "git" => {
            detect_git_mode(args).map(|(mode, sub_idx)| ResolvedCommand::Git { mode, sub_idx })
        }
        "pytest" => detect_pytest_insert_idx(program, args)
            .map(|insert_idx| ResolvedCommand::Pytest { insert_idx }),
        "python" => detect_python_check(program, args)
            .map(|(mode, insert_idx)| ResolvedCommand::Python { mode, insert_idx }),
        "js" => detect_js_mode(program, args)
            .map(|(mode, insert_idx)| ResolvedCommand::Js { mode, insert_idx }),
        "xcodebuild" => detect_xcode_mode(args).map(|mode| ResolvedCommand::Xcode { mode }),
        "swift" => detect_swift_mode(args).map(|mode| ResolvedCommand::Xcode { mode }),
        "docker" => {
            detect_docker_build(args).map(|insert_idx| ResolvedCommand::Docker { insert_idx })
        }
        "terraform" => detect_terraform_mode(args)
            .map(|(mode, insert_idx)| ResolvedCommand::Terraform { mode, insert_idx }),
        "ansible" => {
            detect_ansible_playbook(program, args, env_vars).then_some(ResolvedCommand::Ansible)
        }
        "kubectl" => detect_kubectl_mode(args)
            .map(|(mode, sub_idx)| ResolvedCommand::Kubectl { mode, sub_idx }),
        "gh" => detect_gh_mode(args).map(|mode| ResolvedCommand::Gh { mode }),
        _ => None,
    }
}

/// Resolves a CLI invocation against the declarative `integrations/tools.json` registry.
/// Single source of truth used by both `main.rs` execution and `hook.rs` rewriting.
pub fn resolve(
    program: &str,
    args: &[String],
    env_vars: &[(String, String)],
) -> Option<ResolvedCommand> {
    let base = program_basename(program);
    for spec in &registry().tools {
        if spec_matches_program(spec, base)
            && let Some(resolved) = detect_by_id(spec, program, args, env_vars)
        {
            return Some(resolved);
        }
    }
    None
}

pub fn is_supported(program: &str, args: &[String], env_vars: &[(String, String)]) -> bool {
    resolve(program, args, env_vars).is_some()
}

/// Formats the `SUPPORTED` section for `shk --help` directly from `integrations/tools.json`.
pub fn format_supported_tools() -> String {
    let width = registry()
        .tools
        .iter()
        .map(|t| t.label.len())
        .max()
        .unwrap_or(8);
    registry()
        .tools
        .iter()
        .map(|t| format!("  {:<width$}  {}", t.label, t.summary, width = width))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::str_vec;

    #[test]
    fn tools_json_registry_is_valid_and_all_ids_are_wired() {
        let reg = registry();
        assert_eq!(reg.tools.len(), 20);
        let help = format_supported_tools();
        for tool in &reg.tools {
            assert!(help.contains(&tool.label), "missing label {}", tool.label);
            assert!(
                matches!(
                    tool.id.as_str(),
                    "cargo"
                        | "go"
                        | "pylint"
                        | "golangci-lint"
                        | "gradle"
                        | "mvn"
                        | "npm"
                        | "cmake"
                        | "ctest"
                        | "git"
                        | "pytest"
                        | "python"
                        | "js"
                        | "xcodebuild"
                        | "swift"
                        | "docker"
                        | "terraform"
                        | "ansible"
                        | "kubectl"
                        | "gh"
                ),
                "unwired tool id in integrations/tools.json: {}",
                tool.id
            );
        }
    }

    #[test]
    fn resolves_direct_and_runner_wrapped_commands() {
        assert!(is_supported("cargo", &str_vec(&["check"]), &[]));
        assert!(is_supported("uv", &str_vec(&["run", "pytest"]), &[]));
        assert!(is_supported(
            "uv",
            &str_vec(&["run", "ruff", "check", "."]),
            &[]
        ));
        assert!(is_supported(
            "uv",
            &str_vec(&["run", "ansible-playbook", "site.yml"]),
            &[]
        ));
        assert!(is_supported("npx", &str_vec(&["vitest", "run"]), &[]));
        assert!(is_supported("tofu", &str_vec(&["plan"]), &[]));
        assert!(is_supported("kubectl", &str_vec(&["get", "pods"]), &[]));
        assert!(is_supported("gh", &str_vec(&["pr", "checks"]), &[]));
        assert!(!is_supported("cat", &str_vec(&["README.md"]), &[]));
    }
}
