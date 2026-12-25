//! Verify argument placement and native passthrough through the actual SHK CLI.
#![cfg(unix)]
mod common;

#[test]
fn explicit_cargo_formats_preserve_both_streams_and_status() {
    let stream = "{\"reason\":\"compiler-artifact\"}\n{\"reason\":\"build-finished\"}";
    for args in [
        &["cargo", "check", "--message-format=json"][..],
        &[
            "cargo",
            "+stable",
            "--offline",
            "test",
            "--message-format",
            "json",
        ],
        &["cargo", "clippy", "--message-format=short"],
        &["cargo", "test", "--", "--format=json"],
    ] {
        for code in [0, 101] {
            let output = common::tool_output(args, stream, code);
            assert_eq!(output.stdout, format!("{stream}\n").as_bytes());
            assert!(output.stderr.is_empty());
        }
    }
}

#[test]
fn malformed_runner_options_do_not_panic_or_claim_an_adapter() {
    for args in [
        &["xcrun", "--sdk"][..],
        &["uv", "run", "--with-editable"],
        &["npm", "exec", "--package"],
        &["pnpm", "--filter"],
        &["python3", "-X"],
    ] {
        assert_eq!(common::tool_stdout(args, "native", 2), b"native\n");
    }
}
