//! Go emits one event per test and one per package, interleaved across packages.
use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::schema::{CheckReport, emit_json};
use crate::util::{CapturedOutput, has_help_or_version, insert_flags_at, spawn_or_emit_fail};

#[derive(Clone, Copy)]
pub struct GoCommand {
    test: bool,
    insert: usize,
}

fn after_dir(args: &[String], i: usize) -> Option<usize> {
    match args.get(i).map(String::as_str) {
        Some("-C" | "--C") => args.get(i + 1).map(|_| i + 2),
        Some(s) if s.starts_with("-C=") || s.starts_with("--C=") => Some(i + 1),
        _ => Some(i),
    }
}

pub fn detect(args: &[String], vars: &[(String, String)]) -> Option<GoCommand> {
    let sub = after_dir(args, 0)?;
    let test = match args.get(sub)?.as_str() {
        "test" => true,
        "build" => false,
        _ => return None,
    };
    let insert = after_dir(args, sub + 1)?;
    let flags = vars
        .iter()
        .rev()
        .find(|(k, _)| k == "GOFLAGS")
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var("GOFLAGS").ok())
        .unwrap_or_default();
    if has_help_or_version(args)
        || args[insert..]
            .iter()
            .map(String::as_str)
            .chain(flags.split_whitespace())
            .any(|a| {
                if !a.starts_with('-') {
                    return false;
                }
                let key = a.split('=').next().unwrap().trim_start_matches('-');
                matches!(key, "" | "json" | "x" | "n" | "work" | "help" | "version")
                    || (test
                        && (matches!(
                            key,
                            "args" | "list" | "c" | "bench" | "benchmem" | "trace" | "o" | "exec"
                        ) || key.starts_with("cover")
                            || key.starts_with("fuzz")
                            || key.starts_with("test.")
                            || key.ends_with("profile")))
                    || (!test && a == "-o=-")
            })
        || args.windows(2).any(|p| p[0] == "-o" && p[1] == "-")
    {
        return None;
    }
    Some(GoCommand { test, insert })
}

impl GoCommand {
    pub fn run(
        self,
        program: &str,
        vars: &[(String, String)],
        args: &[String],
        pretty: bool,
    ) -> i32 {
        let flags = insert_flags_at(args, self.insert, &["-json"]);
        let Ok(out) = spawn_or_emit_fail(program, vars, &flags, pretty, |msg| {
            CheckReport::fail_single(msg, 0.0)
        }) else {
            return 127;
        };
        // Older Go releases reject -json before starting the build.
        if !self.test
            && out.exit_code == 2
            && out.stdout.is_empty()
            && out
                .stderr
                .starts_with("flag provided but not defined: -json\n")
        {
            return crate::util::passthrough(program, vars, args);
        }
        match parse(&out, self.test) {
            Some(report) if report.is_null() => {
                if pretty {
                    CheckReport::pass_empty(out.duration_s).emit(true);
                }
            }
            Some(report) => emit_json(&report, pretty),
            None => {
                print!("{}", out.stdout);
                eprint!("{}", out.stderr);
            }
        }
        out.exit_code
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Event {
    action: String,
    #[serde(default)]
    package: String,
    #[serde(default)]
    test: String,
    #[serde(default)]
    import_path: String,
    #[serde(default)]
    output: String,
    failed_build: Option<String>,
}

// Join event fragments before resolving a location. Split from the right for Windows drives.
fn location(text: &str) -> Option<(&str, u32, Option<u32>, &str)> {
    let (loc, msg) = text.split_once(": ")?;
    let (path, last) = loc.rsplit_once(':')?;
    let last = last.parse::<u32>().ok()?;
    let (file, line, col) = if let Some((file, line)) = path.rsplit_once(':')
        && let Ok(line) = line.parse::<u32>()
    {
        (file, line, Some(last))
    } else {
        (path, last, None)
    };
    if file.is_empty() || file.contains('\n') {
        return None;
    }
    let file = file
        .strip_prefix("./")
        .or_else(|| file.strip_prefix(".\\"))
        .unwrap_or(file);
    Some((file, line, col, msg))
}

fn diagnostic(text: &str) -> Value {
    let text = text.trim();
    let Some((file, line, col, msg)) = location(text) else {
        return json!({"msg":text});
    };
    let mut value = json!({"file":file,"line":line,"msg":msg});
    if let Some(col) = col {
        value["column"] = col.into();
    }
    value
}

/// Group repeated messages within a source file. Each position is [line, column?].
fn compiler_messages(body: &str) -> Vec<Value> {
    let mut lines: Vec<String> = Vec::new();
    for line in body.lines().filter(|s| !s.starts_with("# ")) {
        if line.starts_with(char::is_whitespace)
            && let Some(prev) = lines.last_mut()
        {
            prev.push('\n');
            prev.push_str(line);
        } else {
            lines.push(line.to_string());
        }
    }
    let mut groups = BTreeMap::<(&str, &str), Vec<Vec<u32>>>::new();
    for text in &lines {
        if let Some((file, line, column, msg)) = location(text) {
            groups
                .entry((file, msg))
                .or_default()
                .push(std::iter::once(line).chain(column).collect());
        }
    }
    let mut items = Vec::new();
    for text in &lines {
        if let Some((file, _, _, msg)) = location(text) {
            let Some(positions) = groups.remove(&(file, msg)) else {
                continue;
            };
            if positions.len() > 1 {
                items.push(json!({"file":file,"msg":msg,"positions":positions}));
                continue;
            }
        }
        items.push(diagnostic(text));
    }
    items
}

#[derive(Default)]
struct Tests {
    passed: usize,
    skipped: usize,
    failed: usize,
    failures: Vec<Value>,
    output: BTreeMap<(String, String), String>,
    failed_packages: HashSet<String>,
    completed: bool,
}

// A failed package may carry a TestMain panic in addition to the test failures.
fn package_summary(text: &str) -> bool {
    text.lines().all(|l| {
        l == "FAIL"
            || l.starts_with("FAIL\t")
            || l.starts_with("exit status ")
            || l.trim().is_empty()
    })
}

impl Tests {
    fn record(&mut self, e: Event) -> Option<()> {
        let key = (e.package, e.test);
        let package = key.1.is_empty();
        match e.action.as_str() {
            "output" => {
                let marker = e.output.trim_start();
                if ![
                    "=== RUN ",
                    "=== PAUSE ",
                    "=== CONT ",
                    "=== NAME ",
                    "--- PASS: ",
                    "--- FAIL: ",
                    "--- SKIP: ",
                ]
                .iter()
                .any(|prefix| marker.starts_with(prefix))
                {
                    self.output.entry(key).or_default().push_str(&e.output);
                }
            }
            "pass" | "fail" | "skip" => {
                self.completed = true;
                let output = self.output.remove(&key).unwrap_or_default();
                if package {
                    if e.action == "fail"
                        && e.failed_build.is_none()
                        && (!self.failed_packages.contains(&key.0) || !package_summary(&output))
                    {
                        self.failures
                            .push(json!({"package":key.0,"msg":output.trim()}));
                    }
                } else if e.action == "fail" {
                    self.failed += 1;
                    self.failed_packages.insert(key.0.clone());
                    let mut failure = if output.trim().is_empty() {
                        json!({})
                    } else {
                        diagnostic(&output)
                    };
                    failure["package"] = key.0.into();
                    failure["test"] = key.1.into();
                    self.failures.push(failure);
                } else if e.action == "skip" {
                    self.skipped += 1
                } else {
                    self.passed += 1
                }
            }
            "run" | "start" | "pause" | "cont" | "bench" => {}
            _ => return None,
        }
        Some(())
    }
}

fn parse(out: &CapturedOutput, test: bool) -> Option<Value> {
    let mut tests = Tests::default();
    let mut builds = BTreeMap::<String, String>::new();
    let mut failed_builds = HashSet::new();
    for line in out.stdout.lines().filter(|l| !l.trim().is_empty()) {
        let e: Event = serde_json::from_str(line).ok()?;
        match e.action.as_str() {
            "build-output" => builds.entry(e.import_path).or_default().push_str(&e.output),
            "build-fail" => {
                failed_builds.insert(e.import_path.clone());
                builds.entry(e.import_path).or_default();
            }
            _ if test => tests.record(e)?,
            _ => return None,
        }
    }
    let mut result = json!({});
    if test && tests.completed {
        result["passed"] = tests.passed.into();
        if tests.skipped > 0 {
            result["skipped"] = tests.skipped.into();
        }
        if tests.failed > 0 {
            result["failed"] = tests.failed.into();
        }
        if !tests.failures.is_empty() {
            result["failures"] = tests.failures.into();
        }
    }
    for (package, body) in builds {
        let failed = failed_builds.contains(&package);
        let field = if failed { "errors" } else { "diagnostics" };
        let mut items = compiler_messages(&body);
        if failed && items.is_empty() {
            items.push(json!({"msg":"build failed"}));
        }
        if !items.is_empty() {
            result[field][package] = items.into();
        }
    }
    if !out.stderr.trim().is_empty() {
        result["stderr"] = out.stderr.trim().into();
    }
    if out.exit_code != 0 || !failed_builds.is_empty() || result.get("failures").is_some() {
        if result.get("failures").is_none()
            && result.get("errors").is_none()
            && result.get("stderr").is_none()
        {
            return Some(json!({"status":"fail","msg":out.stdout.trim()}));
        }
        result["status"] = "fail".into();
    }
    if result.as_object()?.is_empty() {
        return if test { None } else { Some(Value::Null) };
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_locations_strip_only_current_directory_prefixes() {
        for (path, expected) in [
            (r".\price.go", "price.go"),
            ("./price.go", "price.go"),
            (r".\src\price.go", r"src\price.go"),
            (r"..\price.go", r"..\price.go"),
            (r"C:\src\price.go", r"C:\src\price.go"),
            (r"\\server\src\price.go", r"\\server\src\price.go"),
            (".hidden.go", ".hidden.go"),
        ] {
            let msg = format!("{path}:2:27: bad type");
            assert_eq!(location(&msg), Some((expected, 2, Some(27), "bad type")));
        }
    }
}
