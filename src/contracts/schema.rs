use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Diagnostic {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WarningGroup {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub msg: String,
    #[serde(skip_serializing_if = "is_one")]
    pub count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<String>,
}

fn is_one(n: &usize) -> bool {
    *n == 1
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckTotals {
    pub errors: usize,
    pub warnings: usize,
    pub duration_s: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckReport {
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<&'static str>,
    pub totals: CheckTotals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<WarningGroup>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct TestTotals {
    pub tests: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub errors: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub ignored: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub todo: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub xfailed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub xpassed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub warnings: usize,
    pub duration_s: f64,
}

pub fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestFailure {
    pub test: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assertion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestReport {
    pub status: Status,
    pub totals: TestTotals,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<TestFailure>,
}

pub fn round_duration_s(secs: f64) -> f64 {
    (secs * 100.0).round() / 100.0
}

impl CheckReport {
    pub fn pass_empty(duration_s: f64) -> Self {
        Self {
            status: Status::Pass,
            phase: None,
            totals: CheckTotals {
                errors: 0,
                warnings: 0,
                duration_s,
            },
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn fail_single(msg: String, duration_s: f64) -> Self {
        Self {
            status: Status::Fail,
            phase: None,
            totals: CheckTotals {
                errors: 1,
                warnings: 0,
                duration_s,
            },
            errors: vec![Diagnostic {
                code: None,
                file: None,
                line: None,
                msg,
                label: None,
                help: None,
                suggestion: None,
            }],
            warnings: Vec::new(),
        }
    }
}

impl TestReport {
    pub fn fail_single(test: &str, msg: String, duration_s: f64) -> Self {
        Self {
            status: Status::Fail,
            totals: TestTotals {
                errors: 1,
                duration_s,
                ..TestTotals::default()
            },
            failures: vec![TestFailure {
                test: test.to_string(),
                file: None,
                line: None,
                assertion: None,
                actual: None,
                expected: None,
                message: Some(msg),
                output: None,
            }],
        }
    }
}

/// Checks with tool-specific diagnostics may also produce standard check results.
pub enum CheckOutcome<T> {
    Findings(T),
    Check(CheckReport),
    Unrecognized,
}

/// The extractor supplies facts. The renderer owns the representation and size policy.
/// T keeps tool-specific records typed until the final serialization.
pub enum Outcome<T> {
    Native,
    Check(CheckReport),
    Tests(TestReport),
    TestsWithFallback {
        report: TestReport,
        fallback_stdout: String,
    },
    Pytest(TestReport),
    CleanBuild,
    CleanLint,
    CleanFormat(T),
    Report(T),
    Candidate {
        report: T,
        includes_stderr: bool,
    },
    CommandError(String),
    SpawnError(String),
}

// Shared input to the agent configuration provider.
pub(crate) struct InitPlan<'a> {
    pub home: &'a Path,
    pub agents: Vec<&'a AgentSpec>,
    pub hook_cmd: String,
    pub instructions_path: PathBuf,
    pub instructions: String,
    pub dry_run: bool,
    pub uninstall: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExistingInstructions {
    Missing,
    CoreOnly,
    WithHygiene,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateInstallPlan {
    pub base_url: String,
    pub tag: String,
    pub artifact: String,
    pub ext: &'static str,
    pub target_exe: PathBuf,
    pub refresh_init: Option<bool>,
}

#[derive(Deserialize)]
pub(crate) struct AgentSpec {
    pub id: String,
    pub label: String,
    pub detect_dir: String,
    pub hook: HookSpec,
    pub instructions: InstructionsSpec,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum HookSpec {
    PretooluseArray {
        path: String,
        matcher: String,
        entry: Value,
    },
    NamedSection {
        path: String,
        section: String,
        value: Value,
    },
    JsonFile {
        path: String,
        value: Value,
    },
    TomlBlock {
        path: String,
        marker: String,
        block: String,
    },
    PluginFile {
        asset: String,
        path: String,
    },
    PluginBundle {
        asset: String,
        dir: String,
    },
    None,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum InstructionsSpec {
    MarkdownLine {
        path: String,
        line: String,
    },
    JsonArray {
        path: String,
        key: String,
        value: String,
    },
    None,
}
