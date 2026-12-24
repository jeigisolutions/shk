use serde::Serialize;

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
    pub fn emit(&self, pretty: bool) {
        let clean = self.status == Status::Pass
            && self.totals.errors == 0
            && self.totals.warnings == 0
            && self.errors.is_empty()
            && self.warnings.is_empty();
        if clean && !pretty {
            println!("OK");
        } else {
            emit_json(self, pretty);
        }
    }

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

/// Counts are disjoint. A warning does not reduce the passed count.
#[derive(Serialize)]
struct PassingTests {
    passed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    ignored: usize,
    #[serde(skip_serializing_if = "is_zero")]
    skipped: usize,
    #[serde(skip_serializing_if = "is_zero")]
    todo: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xfailed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    xpassed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    warnings: usize,
}

impl TestReport {
    pub fn emit(&self, pretty: bool) {
        let t = &self.totals;
        if pretty
            || self.status != Status::Pass
            || !self.failures.is_empty()
            || t.failed != 0
            || t.errors != 0
        {
            emit_json(self, pretty);
            return;
        }
        let passed = [t.ignored, t.skipped, t.todo, t.xfailed, t.xpassed]
            .into_iter()
            .try_fold(t.tests, usize::checked_sub);
        let Some(passed) = passed else {
            // Inconsistent upstream totals cannot establish a passed count.
            emit_json(self, false);
            return;
        };
        emit_json(
            &PassingTests {
                passed,
                ignored: t.ignored,
                skipped: t.skipped,
                todo: t.todo,
                xfailed: t.xfailed,
                xpassed: t.xpassed,
                warnings: t.warnings,
            },
            false,
        );
    }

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

pub fn to_json<T: Serialize>(value: &T, pretty: bool) -> String {
    if pretty {
        serde_json::to_string_pretty(value).expect("serialize report")
    } else {
        serde_json::to_string(value).expect("serialize report")
    }
}

pub fn emit_json<T: Serialize>(value: &T, pretty: bool) {
    println!("{}", to_json(value, pretty));
}
