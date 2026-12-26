#![cfg(unix)]
#[path = "common/captured.rs"]
mod captured;
use captured::prepared;
use serde_json::json;
use std::fs;

const STEPS: &str = "[ 33%] Building CXX object src/CMakeFiles/app.dir/main.cpp.o\n[ 66%] Linking CXX executable bin/app\n[100%] Built target app\n";

fn build(output: &str, code: i32, generator: &str, extra: &str) -> std::process::Output {
    prepared(
        "cmake",
        &["--build", "build dir", "-j", "3"],
        extra,
        output,
        "",
        code,
        |root| {
            let dir = root.join("build dir");
            fs::create_dir(&dir).unwrap();
            fs::write(
                dir.join("CMakeCache.txt"),
                format!("CMAKE_GENERATOR:INTERNAL={generator}\n"),
            )
            .unwrap();
        },
    )
}

#[test]
fn distinguishes_completed_targets_from_compiler_and_linker_work() {
    for (steps, count) in [(STEPS, 1), ("[100%] Built target app\n", 0)] {
        let text = format!("[ 12%] Built target core\n[ 22%] Built target lib\n{steps}");
        let out = build(
            &text,
            0,
            "Unix Makefiles",
            r#"test "$#" = 4 && test "$2" = "build dir""#,
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
            json!({"compiled":count,"linked":count,"targets":["core","lib","app"]})
        );
    }
}

#[test]
fn preserves_failures_warnings_unfamiliar_generators_and_short_or_mixed_output() {
    for (text, code, generator, warning) in [
        (STEPS, 2, "Unix Makefiles", false),
        (STEPS, 0, "Ninja", false),
        (STEPS, 0, "Unix Makefiles", true),
        ("", 0, "Unix Makefiles", false),
        ("[100%] Built target app\n", 0, "Unix Makefiles", false),
        (
            &format!("warning: custom step\n{STEPS}"),
            0,
            "Unix Makefiles",
            false,
        ),
        (
            &format!("[ 80%] Generating assets\n{STEPS}"),
            0,
            "Unix Makefiles",
            false,
        ),
        (
            &format!("{STEPS}[100%] Built target"),
            0,
            "Unix Makefiles",
            false,
        ),
    ] {
        let out = build(
            text,
            code,
            generator,
            if warning { "echo warning >&2" } else { "" },
        );
        assert_eq!(out.stdout, text.as_bytes());
        assert_eq!(
            out.stderr,
            if warning { "warning\n" } else { "" }.as_bytes()
        );
    }
}
