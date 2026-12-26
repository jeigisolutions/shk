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

#[test]
fn missing_and_invalid_cache_leave_the_build_native() {
    for cache in [
        None,
        Some(&b"CMAKE_GENERATOR:INTERNAL=Unix Makefiles\n\xff"[..]),
    ] {
        let out = prepared(
            "cmake",
            &["--build", "build"],
            "test \"$#\" = 2",
            STEPS,
            "",
            0,
            |root| {
                let dir = root.join("build");
                fs::create_dir(&dir).unwrap();
                if let Some(data) = cache {
                    fs::write(dir.join("CMakeCache.txt"), data).unwrap();
                }
            },
        );
        assert_eq!(out.stdout, STEPS.as_bytes());
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn only_the_requested_build_directory_can_authorize_capture() {
    for (selected, decoy, reduce) in [
        ("Unix Makefiles", "Ninja", true),
        ("Ninja", "Unix Makefiles", false),
        ("Unix Makefiles Extra", "Unix Makefiles", false),
    ] {
        let out = prepared(
            "cmake",
            &["--build", "sub dir", "--target", "app"],
            r#"test "$#" = 4 && test "$2" = "sub dir" && test "$4" = app"#,
            STEPS,
            "",
            0,
            |root| {
                let build = root.join("sub dir");
                fs::create_dir(&build).unwrap();
                for (dir, generator) in [(root, decoy), (build.as_path(), selected)] {
                    fs::write(
                        dir.join("CMakeCache.txt"),
                        format!("// generator\r\nCMAKE_GENERATOR:INTERNAL={generator}\r\n"),
                    )
                    .unwrap();
                }
            },
        );
        if reduce {
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
                json!({"compiled":1,"linked":1,"targets":["app"]})
            );
        } else {
            assert_eq!(out.stdout, STEPS.as_bytes());
        }
    }
}

#[test]
fn a_directory_in_place_of_the_cache_preserves_native_output_and_exit() {
    let out = prepared(
        "cmake",
        &["--build", "build"],
        r#"test "$#" = 2 && test "$2" = build
echo "bad cache" >&2"#,
        STEPS,
        "",
        23,
        |root| {
            fs::create_dir_all(root.join("build/CMakeCache.txt")).unwrap();
        },
    );
    assert_eq!(out.stdout, STEPS.as_bytes());
    assert_eq!(out.stderr, b"bad cache\n");
}
