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
