//! Exercise the actual CLI and JS runner dispatch against Biome reporter output.
#![cfg(unix)]
mod common;

use common::tool_stdout;
use serde_json::{Value, json};

#[test]
fn biome_runners_preserve_all_ranges_notes_and_severities() {
    let diagnostics=(0..35).map(|n|json!({
        "message":"avoid any", "category":"lint/suspicious/noExplicitAny",
        "severity":if n==0 {"error"}else{"warning"},
        "location":{"path":"a.ts","start":{"line":n+1,"column":3},"end":{"line":n+1,"column":6}},
        "advices":if n==1 {vec![json!({"text":"choose a type"})]}else{vec![]}
    })).collect::<Vec<_>>();
    let data = json!({"summary":{"errors":1,"warnings":34},"diagnostics":diagnostics}).to_string();
    for cmd in [
        &[
            "npx",
            "@biomejs/biome@2",
            "lint",
            "--max-diagnostics=none",
            "src",
        ][..],
        &[
            "pnpm",
            "exec",
            "biome",
            "check",
            "--max-diagnostics=none",
            "src",
        ],
        &["biome", "check", "--max-diagnostics=none"],
    ] {
        let output = tool_stdout(cmd, &data, 1);
        let report: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(report["status"], "fail");
        let groups = report["diagnostics"].as_array().unwrap();
        assert_eq!(groups.len(), 2);
        let warnings = &groups[1]["locations"]["a.ts"];
        assert_eq!(warnings[0]["advice"][0]["text"], "choose a type");
        assert_eq!(warnings[33], json!([35, 3, 35, 6]));
    }
}

#[test]
fn biome_clean_unknown_and_failed_reports_are_distinct() {
    let clean = r#"{"summary":{"errors":0,"warnings":0},"diagnostics":[]}"#;
    assert_eq!(tool_stdout(&["biome", "lint"], clean, 0), b"OK\n");
    let failed = tool_stdout(&["biome", "check"], clean, 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&failed).unwrap()["status"],
        "fail"
    );
    assert_eq!(
        tool_stdout(&["biome", "check"], "config invalid", 1),
        b"config invalid\n"
    );
    let capped =
        r#"{"summary":{"errors":0,"warnings":2,"diagnosticsNotPrinted":2},"diagnostics":[]}"#;
    let v: Value = serde_json::from_slice(&tool_stdout(&["biome", "lint"], capped, 0)).unwrap();
    assert_eq!(v["unreported"], 2);
    assert_eq!(v["warnings"], 2);
}

#[test]
fn explicit_reporters_edits_and_stdin_stay_native() {
    let native = r#"{"summary":{"errors":0,"warnings":0},"diagnostics":[]}"#;
    for flag in [
        "--reporter=json",
        "--reporter-file=log",
        "--write",
        "--unsafe",
        "--stdin-file-path=input.js",
        "--max-diagnostics=10",
        "--verbose",
    ] {
        assert_eq!(
            tool_stdout(&["biome", "check", flag], native, 0),
            format!("{native}\n").as_bytes()
        );
    }
}

#[test]
fn native_limit_and_repeated_diagnostics_survive_grouping() {
    let text = "src/a b.ts:2:7 lint/test  FIXABLE  ━━━\n  ! Change this.\n  i Try this.\nsrc/a b.ts:9:4 lint/test ━━━\n  ! Change this.\n  i Try this.\nDiagnostics not shown: 340.\nChecked 17 files in 10ms. No fixes applied.\nFound 342 warnings.";
    let report: Value = serde_json::from_slice(&tool_stdout(&["biome", "lint"], text, 0)).unwrap();
    assert_eq!(report["warnings"], 342);
    assert_eq!(report["unreported"], 340);
    assert_eq!(
        report["diagnostics"][0]["locations"]["src/a b.ts"],
        json!([[2, 7], [9, 4]])
    );
    assert_eq!(report["diagnostics"][0]["advice"], json!(["Try this."]));
    let incomplete = text.replace("342 warnings", "343 warnings");
    assert_eq!(
        tool_stdout(&["biome", "lint"], &incomplete, 0),
        format!("{incomplete}\n").as_bytes()
    );
}

#[test]
fn native_check_retains_both_patches_and_the_reporters_omission_marker() {
    let text = "a.ts format ━━━\n  × Format this.\n    1 │ - old\n    1 │ + new\n  12 more lines truncated\na.ts:1:1 assist/source/organizeImports  FIXABLE  ━━━\n  × Sort imports.\n    1 │ + import a\nChecked 1 file in 1ms. No fixes applied.\nFound 2 errors.\ncheck ━━━\n  × Some errors were emitted while running checks.";
    let report: Value = serde_json::from_slice(&tool_stdout(&["biome", "check"], text, 1)).unwrap();
    assert_eq!(report["errors"], 2);
    assert_eq!(
        report["patches"][0]["diff"],
        "    1 │ - old\n    1 │ + new\n  12 more lines truncated"
    );
    assert_eq!(
        report["patches"][1]["source"],
        "a.ts:1:1 assist/source/organizeImports"
    );
    assert_eq!(report["patches"][1]["diff"], "    1 │ + import a");
    let clean = "Checked 1 file in 1ms. No fixes applied.";
    assert_eq!(tool_stdout(&["biome", "check"], clean, 0), b"OK\n");
    assert_eq!(
        tool_stdout(&["biome", "check"], clean, 1),
        format!("{clean}\n").as_bytes()
    );
}
