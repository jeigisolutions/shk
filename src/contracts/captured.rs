//! Shared execution contracts for dispatch, runtime and tool adapters.
use std::borrow::Cow;
use std::path::PathBuf;

/// Maximum bytes captured per child output stream (`stdout` or `stderr`).
pub const MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub struct CapturedOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_s: f64,
}

/// A tool's existing output configuration takes priority over an injected reporter.
pub struct OutputGuard {
    pub env: Option<&'static str>,
    pub marker: &'static str,
}

/// Runtime supplies the file contents. The adapter decides whether they allow capture.
pub enum Prerequisite {
    Always,
    File {
        path: PathBuf,
        accepts: fn(&str) -> bool,
    },
    Unconfigured {
        files: &'static [String],
        guard: OutputGuard,
    },
}

/// Data the runtime must collect alongside the child's stdout and stderr.
pub enum ReportSource {
    Streams,
    Private(&'static str),
    Directory(&'static str),
}

/// Keep the original invocation intact for native execution. Argument construction
/// is deferred until the runtime has allocated any private report path.
pub struct ExecutionPlan<'a, A> {
    pub program: &'a str,
    pub original_args: &'a [String],
    pub original_env: &'a [(String, String)],
    pub child_env: Cow<'a, [(String, String)]>,
    pub prerequisite: Prerequisite,
    pub report: ReportSource,
    pub build_args: A,
    pub retry_if: Option<fn(&CapturedOutput) -> bool>,
}

pub enum ExecutionResult {
    Native(i32),
    SpawnError(String),
    Captured {
        output: CapturedOutput,
        args: Vec<String>,
        report: Option<String>,
        reports: Vec<String>,
    },
}
