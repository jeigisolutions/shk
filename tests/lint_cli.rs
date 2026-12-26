//! Exercise the real CLI and validate both streams, invocation count and cleanup.
#![cfg(unix)]
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn invoke(args: &[&str], native: &str, data: &str, err: &str, exit: i32) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("shk lint {}-{id}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let (flags, argv) = args.split_at(usize::from(args[0] == "--pretty"));
    let bin = dir.join(argv[0]);
    fs::write(
        &bin,
        r#"#!/bin/sh
echo call >> calls
for arg in "$@"; do
    case "$arg" in
      --output-format=text,json2:*) report="${arg#*:}" ;;
      --output.json.path=*) report="${arg#*=}" ;;
    esac
done
if [ -n "$report" ]; then
    printf '%s' "$REPORT" > "$report"
    printf '%s' "$report" > path
fi
printf '%s' "$NATIVE"
printf '%s' "$ERR" >&2
exit "$STATUS"
"#,
    )
    .unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_shk"))
        .current_dir(&dir)
        .args(flags)
        .arg(bin)
        .args(&argv[1..])
        .env("TMPDIR", &dir)
        .env("HOME", &dir)
        .env("NATIVE", native)
        .env("REPORT", data)
        .env("ERR", err)
        .env("STATUS", exit.to_string())
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(dir.join("calls")).unwrap(), "call\n");
    let path = fs::read_to_string(dir.join("path")).unwrap();
    assert!(!std::path::Path::new(&path).parent().unwrap().exists());
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(result.status.code(), Some(exit));
    assert_eq!(result.stderr, err.as_bytes());
    result
}

fn go_case(n: usize) -> (String, String) {
    let mut text = String::new();
    let mut issues = Vec::new();
    for line in 1..=n {
        let file = if line % 2 == 0 { "a.go" } else { "b.go" };
        text.push_str(&format!(
            "{file}:{line}:2: value is not checked (errcheck)\n call()\n ^\n"
        ));
        issues.push(
            json!({"FromLinter":"errcheck","Text":"value is not checked","SourceLines":[" call()"],
            "Pos":{"Filename":file,"Line":line,"Column":2}}),
        );
    }
    text.push_str(&format!("{n} issues:\n* errcheck: {n}\n"));
    (text, json!({"Issues":issues}).to_string())
}

#[test]
fn golangci_preserves_positions_ranges_fixes_and_custom_exit() {
    let (text, data) = go_case(16);
    let mut report: Value = serde_json::from_str(&data).unwrap();
    let first = &mut report["Issues"][0];
    first["LineRange"] = json!({"From":1,"To":2});
    first["SuggestedFixes"] =
        json!([{"Message":"replace","TextEdits":[{"Pos":3,"End":4,"NewText":"YQ=="}]}]);
    let out = invoke(
        &["golangci-lint", "run", "--issues-exit-code=7", "./..."],
        &text,
        &report.to_string(),
        "",
        7,
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["count"], 16);
    assert_eq!(value["files"], json!(["b.go", "a.go"]));
    let points = value["issues"][0][3].as_array().unwrap();
    assert_eq!(points.len(), 16);
    assert_eq!(points[0][3], json!({"from":1,"to":2}));
    assert_eq!(points[0][4]["fixes"], report["Issues"][0]["SuggestedFixes"]);
    assert_eq!(points[15], json!([1, 16, 2]));
}

#[test]
fn golangci_falls_back_on_small_clean_unknown_or_incomplete_reports() {
    let cmd = &["golangci-lint", "run"];
    let (small, one) = go_case(1);
    let (large, full) = go_case(16);
    for (native, data, err, exit) in [
        ("0 issues.\n", "{\"Issues\":[]}", "", 0),
        (small.as_str(), one.as_str(), "", 1),
        (&large, "{", "", 1),
        (&large, &one, "", 1),
        (&large, &full, "setup warning\n", 1),
        (&large, &full, "", 0),
        (&format!("{large}unknown detail\n"), &full, "", 1),
    ] {
        assert_eq!(
            invoke(cmd, native, data, err, exit).stdout,
            native.as_bytes()
        );
    }
    assert_eq!(
        invoke(&["--pretty", "golangci-lint", "run"], &large, &full, "", 1).stdout,
        large.as_bytes()
    );
}

fn pylint_case(n: usize) -> (String, String) {
    let mut text = "************* Module app\n".to_owned();
    let mut messages = Vec::new();
    for line in 1..=n {
        let msg = "Similar lines in 2 files\n==a:[10:17]\n==b:[2:9]\n    return value";
        text.push_str(&format!("app.py:{line}:0: R0801: {msg} (duplicate-code)\n"));
        messages.push(
            json!({"type":"refactor","module":"app","symbol":"duplicate-code",
            "message":msg,"messageId":"R0801","path":"app.py","line":line,"column":0,
            "endLine":line+7,"endColumn":16}),
        );
    }
    text.push_str("\n--------------------\nYour code has been rated at 5.00/10 (previous run: 6.00/10, -1.00) -- below fail-under threshold (9)\n\n");
    (text, json!({"messages":messages}).to_string())
}

#[test]
fn pylint_keeps_multiline_diagnostics_ranges_rating_and_bitmask() {
    let (native, report) = pylint_case(12);
    for args in [
        &["pylint", "app.py"][..],
        &["python3", "-m", "pylint", "app.py"],
        &[
            "uv",
            "run",
            "--no-project",
            "python",
            "-m",
            "pylint",
            "app.py",
        ],
    ] {
        let out = invoke(args, &native, &report, "", 30);
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["count"], 12);
        assert_eq!(value["issues"][0][0], "R0801");
        assert_eq!(
            value["issues"][0][3],
            "Similar lines in 2 files\n==a:[10:17]\n==b:[2:9]\n    return value"
        );
        assert_eq!(value["issues"][0][4][11], json!([0, 12, 0, 19, 16]));
        assert_eq!(
            value["rating"],
            native
                .lines()
                .find(|line| line.starts_with("Your code"))
                .unwrap()
        );
    }
}

#[test]
fn pylint_preserves_silence_short_results_and_unaccounted_text() {
    let cmd = &["pylint", "app.py"];
    let (short, one) = pylint_case(1);
    let (native, report) = pylint_case(12);
    for (text, data, exit) in [
        ("", "{\"messages\":[]}", 0),
        (short.as_str(), one.as_str(), 8),
        (&native, &one, 8),
        (&native, "not a report", 32),
        (
            &format!("{native}additional plugin information\n"),
            &report,
            8,
        ),
    ] {
        assert_eq!(invoke(cmd, text, data, "", exit).stdout, text.as_bytes());
    }
}

#[test]
fn configured_reporters_keep_the_original_arguments() {
    for (name, file, settings, argument) in [
        (
            "pylint",
            ".pylintrc",
            "[REPORTS]\noutput-format=json\n",
            "app.py",
        ),
        (
            "golangci-lint",
            ".golangci.yml",
            "output:\n  formats:\n    json:\n      path: stdout\n",
            "run",
        ),
    ] {
        let dir = std::env::temp_dir().join(format!("shk-config-{name}-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let tool = dir.join(name);
        fs::write(&tool, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join(file), settings).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_shk"))
            .current_dir(&dir)
            .arg(tool)
            .arg(argument)
            .output()
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(out.stdout, format!("{argument}\n").as_bytes());
    }
}

#[test]
fn lint_guards_respect_process_and_prefixed_environment_and_no_config() {
    let root = std::env::temp_dir().join(format!("shk-lint-guard-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let home = root.join("home");
    let project = root.join("project");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&project).unwrap();
    fs::write(home.join(".pylintrc"), "output-format=json\n").unwrap();
    fs::write(root.join(".golangci.yml"), "output:\n  formats: []\n").unwrap();
    for tool in ["pylint", "golangci-lint"] {
        let bin = root.join(tool);
        fs::write(&bin, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let run = |prefix: &[&str], inherited: bool, tool: &str, args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_shk"));
        cmd.current_dir(&project)
            .env("HOME", &project)
            .env_remove("PYLINTRC");
        if inherited {
            cmd.env("PYLINTRC", "custom");
        }
        let out = cmd
            .args(prefix)
            .arg(root.join(tool))
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let pylint = |prefix: &[&str], inherited| run(prefix, inherited, "pylint", &["app.py"]);
    let custom_home = format!("HOME={}", home.display());
    assert_eq!(pylint(&[], true), "app.py\n");
    assert_eq!(pylint(&["env", "PYLINTRC=custom"], false), "app.py\n");
    assert_eq!(pylint(&["env", &custom_home], false), "app.py\n");
    assert!(pylint(&[], false).contains("--output-format=text,json2:"));
    assert_eq!(run(&[], false, "golangci-lint", &["run"]), "run\n");
    assert!(
        run(&[], false, "golangci-lint", &["run", "--no-config"]).contains("--output.json.path=")
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unrelated_json_report_never_replaces_native_diagnostics() {
    let (python_text, python_json) = pylint_case(12);
    let (go_text, go_json) = go_case(16);
    for (cmd, text, other, code) in [
        (["pylint", "app.py"], python_text, go_json, 30),
        (["golangci-lint", "run"], go_text, python_json, 7),
    ] {
        let out = invoke(&cmd, &text, &other, "", code);
        assert_eq!(out.stdout, text.as_bytes());
    }
}

#[test]
fn golangci_reporter_rejection_does_not_retry_pylint() {
    let err = "Error: unknown flag: --output.json.path\n";
    let out = invoke(&["pylint", "app.py"], "", "", err, 32);
    assert!(out.stdout.is_empty());
}
