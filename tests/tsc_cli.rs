#![cfg(unix)]
mod common;

use common::{tool_output, tool_stdout};
use serde_json::{Value, json};

fn errors(file: &str, msg: &str, n: usize) -> String {
    (1..=n)
        .map(|i| format!("{file}({i},14): error TS2322: {msg}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn tsc_native_silence_single_unique_and_unrecognized_reports() {
    let cli = &["tsc", "--noEmit"];
    assert!(tool_stdout(cli, "", 0).is_empty());
    let many = errors(
        "src/bad.ts",
        "Type 'string' is not assignable to type 'number'.",
        8,
    );
    for text in [
        errors("src/bad.ts", "type mismatch", 1),
        "a.ts(1,2): error TS2322: first\nb.ts(3,4): error TS2322: second".to_owned(),
        format!("{many}\nerror TS5000: global failure"),
        format!("unknown\n{many}"),
        format!("{many}\nsrc/b.ts(1,4): error TS: malformed"),
        format!("{many}\n\n  new output"),
    ] {
        assert_eq!(
            tool_output(cli, &text, 2).stdout,
            format!("{text}\n").as_bytes()
        );
    }
}

#[test]
fn tsc_groups_complete_messages_and_preserves_every_position() {
    let nested = "Type 'A' is not assignable to type 'B'.\n  Types of property 'price' are incompatible.\n    Type 'string' is not assignable to type 'number'.";
    let input = format!(
        "{}\n{}\n{}",
        errors("dir/foo (1)/a.ts", nested, 40),
        errors("dir/foo (2)/b.ts", nested, 2),
        errors("dir/foo (2)/b.ts", &nested.replace("price", "id"), 1)
    );
    for cmd in [
        &["tsc", "--noEmit"][..],
        &["pnpm", "exec", "tsc", "-p", "tsconfig.json", "--noEmit"],
        &["npx", "tsc", "--noEmit"],
    ] {
        let out = tool_output(cmd, &input, 2);
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["root"], "dir");
        assert_eq!(v["errors"].as_array().unwrap().len(), 2);
        let first = &v["errors"][0];
        assert_eq!(first["code"], "TS2322");
        assert_eq!(first["msg"], nested);
        assert_eq!(first["locations"]["foo (1)/a.ts"][39], json!([40, 14]));
        assert_eq!(
            first["locations"]["foo (2)/b.ts"],
            json!([[1, 14], [2, 14]])
        );
        assert_eq!(v["errors"][1]["msg"], nested.replace("price", "id"));
    }
}

#[test]
fn tsc_preserves_requested_modes_and_does_not_expand_short_failures() {
    let input = errors("src/bad.ts", "unexpected number", 8);
    for flag in [
        "--build",
        "-b",
        "--pretty",
        "--watch",
        "-w",
        "--listFiles",
        "--showConfig",
        "--diagnostics",
        "@options.txt",
    ] {
        assert_eq!(
            tool_output(&["tsc", "--noEmit", flag], &input, 1).stdout,
            format!("{input}\n").as_bytes()
        );
    }
    let tiny = errors("a", "x", 2);
    assert_eq!(
        tool_output(&["tsc", "--noEmit"], &tiny, 1).stdout,
        format!("{tiny}\n").as_bytes()
    );
    let windows = errors(r"C:\project (demo)\a.ts", "incompatible types", 8);
    let v: Value =
        serde_json::from_slice(&tool_output(&["tsc", "--noEmit"], &windows, 2).stdout).unwrap();
    assert_eq!(
        v["errors"][0]["locations"][r"C:\project (demo)\a.ts"][7],
        json!([8, 14])
    );
    assert!(v.get("root").is_none());
}
