//! One execution, with the original streams available for a conservative fallback.
mod ctest;
mod java;
mod maven;
use crate::report::{ReportFile, worthwhile};
use crate::util::{CapturedOutput, passthrough, spawn_captured};
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};

pub enum Runner {
    Ctest,
    Maven,
}

impl Runner {
    pub fn detect(id: &str, args: &[String]) -> Option<Self> {
        match id {
            "mvn" if maven::supported(args) => Some(Self::Maven),
            "ctest" if ctest::supported(args) => Some(Self::Ctest),
            _ => None,
        }
    }

    pub fn run(
        self,
        program: &str,
        vars: &[(String, String)],
        args: &[String],
        pretty: bool,
    ) -> i32 {
        match self {
            Self::Maven => run_java(
                "target/surefire-reports",
                program,
                vars,
                args,
                pretty,
                maven::extract,
            ),
            Self::Ctest => {
                let Some(file) = ReportFile::new("junit.xml").filter(|f| f.0.is_absolute()) else {
                    return passthrough(program, vars, args);
                };
                let Some(path) = file.0.to_str() else {
                    return passthrough(program, vars, args);
                };
                let mut cmd = args.to_vec();
                cmd.extend(["--output-junit".to_string(), path.to_string()]);
                execute(program, vars, &cmd, pretty, |out| {
                    ctest::extract(&file.read()?, out)
                })
            }
        }
    }
}

fn run_java(
    dir: &'static str,
    program: &str,
    vars: &[(String, String)],
    args: &[String],
    pretty: bool,
    extract: fn(Tests, &CapturedOutput) -> Option<Value>,
) -> i32 {
    let Some(snapshot) = java::Snapshot::take(dir) else {
        return passthrough(program, vars, args);
    };
    execute(program, vars, args, pretty, |out| {
        extract(snapshot.reports()?, out)
    })
}

fn execute(
    program: &str,
    vars: &[(String, String)],
    args: &[String],
    pretty: bool,
    extract: impl FnOnce(&CapturedOutput) -> Option<Value>,
) -> i32 {
    let out = match spawn_captured(program, vars, args) {
        Ok(out) => out,
        Err(err) => {
            eprintln!("shk: {err}");
            return 127;
        }
    };
    let text = extract(&out).map(|v| crate::schema::to_json(&v, pretty));
    let err = out.stderr.len();
    if let Some(text) = text.filter(|s| worthwhile(out.stdout.len() + err, s.len() + 1 + err)) {
        println!("{text}");
    } else {
        print!("{}", out.stdout);
    }
    eprint!("{}", out.stderr);
    out.exit_code
}

fn document(xml: &str) -> Option<Document<'_>> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 1_000_000,
        },
    )
    .ok()?;
    doc.root_element().has_tag_name("testsuite").then_some(doc)
}

fn count(suite: Node<'_, '_>, key: &str) -> Option<usize> {
    suite.attribute(key)?.parse().ok()
}

#[derive(Default)]
struct Tests {
    total: usize,
    skipped: usize,
    errors: usize,
    traces: Vec<String>,
    failures: Vec<Value>,
}
impl Tests {
    fn summary(self, code: i32) -> Option<Value> {
        if self.total == 0 || (code == 0) != self.failures.is_empty() {
            return None;
        }
        let passed = self.total.checked_sub(self.skipped + self.failures.len())?;
        let mut value = json!({"passed":passed});
        if self.skipped != 0 {
            value["skipped"] = self.skipped.into();
        }
        if !self.failures.is_empty() {
            value["failed"] = self.failures.len().into();
            value["failures"] = self.failures.into();
        }
        Some(value)
    }
}
