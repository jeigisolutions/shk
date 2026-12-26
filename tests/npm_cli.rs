#![cfg(unix)]
#[path = "common/captured.rs"]
mod captured;
use serde_json::{Value, json};

const TABLE: &str =
    "Package           Current  Wanted  Latest  Location                       Depended by
@scope/redirects   1.15.6  1.16.3  1.16.3  node_modules/@scope/redirects  demo
form-data           4.0.0   4.0.7   4.0.7  node_modules/form-data         demo
proxy-from-env      1.1.0   1.1.0   2.1.0  node_modules/proxy-from-env    demo
";

fn invoke(table: &str, code: i32, script: &str) -> std::process::Output {
    captured::prepared(
        "npm",
        &["outdated", "--omit=dev"],
        script,
        table,
        "",
        code,
        |_| {},
    )
}

#[test]
fn retains_all_columns_and_outdated_exit_without_requerying_the_registry() {
    let output = invoke(
        TABLE,
        1,
        r#"test "$#" = 2 && test "$1" = outdated && test "$2" = --omit=dev"#,
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        parsed["columns"],
        json!(["package", "current", "wanted", "latest"])
    );
    let rows = parsed["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for (row, line) in rows.iter().zip(TABLE.lines().skip(1)) {
        let mut cells: Vec<_> = row
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        let path = parsed["location"]
            .as_str()
            .unwrap()
            .replace("{package}", cells[0]);
        cells.extend([path.as_str(), parsed["dependent"].as_str().unwrap()]);
        assert!(cells.into_iter().eq(line.split_whitespace()));
    }
    assert!(output.stdout.len() * 5 <= TABLE.len() * 4);
}

mod common;

#[test]
fn pretty_output_must_still_earn_the_savings() {
    let out = common::tool_stdout(&["--pretty", "npm", "outdated"], TABLE.trim_end(), 1);
    assert_eq!(out, TABLE.as_bytes());
}

#[test]
fn preserves_ambiguous_or_unprofitable_tables_and_registry_errors() {
    for native in [
        TABLE.replace("form-data         demo", "form-data         workspace"),
        TABLE.replace(
            "node_modules/form-data",
            "node_modules/app/node_modules/form-data",
        ),
        TABLE.replace("proxy-from-env    demo", "proxy-from-env    demo  extra"),
        TABLE.replace("  1.1.0   2.1.0", "  1.1.0   "),
        TABLE.replace("Latest", "Other"),
        TABLE.trim_end().to_owned(),
        TABLE.lines().take(2).map(|s| format!("{s}\n")).collect(),
        format!("{TABLE}npm error invalid response\n"),
    ] {
        assert_eq!(invoke(&native, 1, "").stdout, native.as_bytes());
    }
    for code in [0, 2, 127] {
        assert_eq!(invoke(TABLE, code, "").stdout, TABLE.as_bytes());
    }
    let warn = invoke(TABLE, 1, "echo warning >&2");
    assert_eq!(warn.stderr, b"warning\n");
    assert_eq!(warn.stdout, TABLE.as_bytes());
    let current = invoke("", 0, "");
    assert!(current.stdout.is_empty() && current.stderr.is_empty());
}
