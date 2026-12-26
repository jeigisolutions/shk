//! Ordered registry shared by the shell hook and the CLI.

use crate::commands::adapter::{Adapter, Handler, Invocation};
use crate::commands::arguments::{is_python_bin, program_basename};
use serde::Deserialize;
use std::sync::OnceLock;

const TOOLS_JSON: &str = include_str!("../../integrations/tools.json");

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

type Route<H> = fn(Invocation<'_>, &H) -> Option<<H as Handler>::Output>;

fn register<A: Adapter, H: Handler>(id: &'static str) -> (&'static str, Route<H>) {
    (id, |input, handler| {
        A::recognize(input).map(|adapter| handler.handle(input, adapter))
    })
}

/// Each tool id binds to one adapter. The manifest determines precedence for shared runners.
fn routes<H: Handler>() -> impl Iterator<Item = (&'static str, Route<H>)> {
    [
        register::<crate::tools::gradle::command::Gradle, H>("gradle"),
        register::<crate::tools::maven::command::Maven, H>("mvn"),
        register::<crate::tools::npm::command::Npm, H>("npm"),
        register::<crate::tools::cmake::command::Build, H>("cmake"),
        register::<crate::tools::cmake::command::Ctest, H>("ctest"),
        register::<crate::tools::cargo::command::Cargo, H>("cargo"),
        register::<crate::tools::go::command::Go, H>("go"),
        register::<crate::tools::go::command::Golangci, H>("golangci-lint"),
        register::<crate::tools::git::command::Git, H>("git"),
        register::<crate::tools::python::command::Pytest, H>("pytest"),
        register::<crate::tools::python::command::Pylint, H>("pylint"),
        register::<crate::tools::python::command::Python, H>("python"),
        register::<crate::tools::js::command::Js, H>("js"),
        register::<crate::tools::xcode::command::Xcode, H>("xcodebuild"),
        register::<crate::tools::xcode::command::Xcode, H>("swift"),
        register::<crate::tools::docker::command::Docker, H>("docker"),
        register::<crate::tools::terraform::command::Terraform, H>("terraform"),
        register::<crate::tools::ansible::command::Ansible, H>("ansible"),
        register::<crate::tools::kubectl::command::Kubectl, H>("kubectl"),
        register::<crate::tools::gh::command::Gh, H>("gh"),
    ]
    .into_iter()
}

pub fn resolve<H: Handler>(
    program: &str,
    args: &[String],
    vars: &[(String, String)],
    handler: &H,
) -> Option<H::Output> {
    let base = program_basename(program);
    registry()
        .tools
        .iter()
        .filter(|spec| spec_matches_program(spec, base))
        .find_map(|spec| {
            let (id, route) = routes::<H>().find(|(id, _)| *id == spec.id)?;
            route(
                Invocation {
                    id,
                    program,
                    args,
                    vars,
                    configs: &spec.config_files,
                },
                handler,
            )
        })
}

struct Probe;

impl Handler for Probe {
    type Output = ();
    fn handle<A: Adapter>(&self, _input: Invocation<'_>, _adapter: A) {}
}

pub fn is_supported(program: &str, args: &[String], env_vars: &[(String, String)]) -> bool {
    resolve(program, args, env_vars, &Probe).is_some()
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
    use crate::commands::arguments::str_vec;

    #[test]
    fn tools_json_registry_is_valid_and_all_ids_are_wired() {
        let reg = registry();
        let mut ids: Vec<_> = routes::<Probe>().map(|(id, _)| id).collect();
        ids.sort_unstable();
        let mut declared: Vec<_> = reg.tools.iter().map(|s| s.id.as_str()).collect();
        declared.sort_unstable();
        assert_eq!(ids, declared);
        assert!(
            ids.windows(2).all(|p| p[0] != p[1]),
            "duplicate tool registration"
        );
        let help = format_supported_tools();
        for tool in &reg.tools {
            assert!(help.contains(&tool.label), "missing label {}", tool.label);
        }
    }

    struct Inspect;
    impl Handler for Inspect {
        type Output = (&'static str, bool, Option<Vec<String>>);
        fn handle<A: Adapter>(&self, input: Invocation<'_>, adapter: A) -> Self::Output {
            let plan = input.plan(adapter);
            (
                input.id,
                plan.retry_if.is_some(),
                (plan.build_args)(Some("private report")),
            )
        }
    }

    #[test]
    fn legacy_build_flag_retry_is_never_enabled_for_go_test() {
        let vars = [("GOFLAGS".into(), String::new())];
        for (subcommand, retry) in [("test", false), ("build", true)] {
            let args = str_vec(&[subcommand, "./..."]);
            let (id, can_retry, child) = resolve("go", &args, &vars, &Inspect).unwrap();
            assert_eq!(id, "go");
            assert_eq!(can_retry, retry);
            assert_eq!(child.unwrap(), [subcommand, "-json", "./..."]);
        }
    }

    #[test]
    fn shared_runners_select_the_same_adapter_for_hook_and_cli() {
        for (program, words, id, flag) in [
            ("uv", "run python -m pytest tests", "pytest", "--tb=short"),
            ("uv", "run ruff check src", "python", "--output-format=json"),
            (
                "uv",
                "run pylint src",
                "pylint",
                "--output-format=text,json2:private report",
            ),
            ("npx", "pyright src", "python", "--outputjson"),
            ("npx", "vitest run src", "js", "--outputFile=private report"),
        ] {
            let args = str_vec(&words.split_whitespace().collect::<Vec<_>>());
            assert!(is_supported(program, &args, &[]), "{words}");
            let (matched, _, child) = resolve(program, &args, &[], &Inspect).unwrap();
            assert_eq!(matched, id, "{words}");
            assert!(child.unwrap().iter().any(|arg| arg == flag), "{words}");
        }
    }

    #[test]
    fn rejected_invocations_never_reach_the_handler() {
        struct Reject;
        impl Handler for Reject {
            type Output = ();
            fn handle<A: Adapter>(&self, _: Invocation<'_>, _: A) {
                panic!("rejected command was handled")
            }
        }
        for (program, words) in [
            ("uv", "run python -m pytest --collect-only"),
            ("npx", "vitest --watch"),
            ("cargo", "check --message-format=json"),
            ("xcrun", "--find swift"),
        ] {
            let args = str_vec(&words.split_whitespace().collect::<Vec<_>>());
            assert!(!is_supported(program, &args, &[]));
            assert!(resolve(program, &args, &[], &Reject).is_none());
        }
    }

    #[test]
    fn xcrun_is_only_unwrapped_for_recognition() {
        for tool in ["swift", "xcodebuild"] {
            let args = str_vec(&["--sdk", "macosx", tool, "build"]);
            let (id, _, child) = resolve("xcrun", &args, &[], &Inspect).unwrap();
            assert_eq!(id, tool);
            assert_eq!(child.unwrap(), args);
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
