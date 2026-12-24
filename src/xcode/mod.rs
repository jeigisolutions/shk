pub mod parser;

use std::env;

use crate::schema::CheckReport;
use crate::util::{emit_json, has_help_or_version, spawn_or_emit_fail};
use crate::xcode::parser::{XcodeTestOutcome, parse_xcode_build, parse_xcode_test};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XcodeMode {
    Build,
    Test,
}

/// Detects `swift build` and `swift test` invocations while skipping info/query flags.
pub fn detect_swift_mode(args: &[String]) -> Option<XcodeMode> {
    let sub = args.first()?.as_str();
    if has_help_or_version(args)
        || args
            .iter()
            .any(|a| matches!(a.as_str(), "--show-bin-path" | "--list-tests" | "list"))
    {
        return None;
    }
    match sub {
        "build" => Some(XcodeMode::Build),
        "test" => Some(XcodeMode::Test),
        _ => None,
    }
}

/// Detects `xcodebuild` build/test actions while passing through info/query flags
/// (`-version`, `-list`, `-showBuildSettings`, `-showdestinations`, `-showsdks`, `-help`, `clean`).
pub fn detect_xcode_mode(args: &[String]) -> Option<XcodeMode> {
    if args.is_empty() {
        return None;
    }

    for a in args {
        if matches!(
            a.as_str(),
            "-h" | "-help"
                | "--help"
                | "-version"
                | "-list"
                | "-showBuildSettings"
                | "-showBuildSettingsForIndex"
                | "-showdestinations"
                | "-showsdks"
                | "-showTestPlans"
                | "-usage"
                | "-license"
                | "-checkFirstLaunchStatus"
                | "-runFirstLaunch"
                | "-exportArchive"
                | "-exportNotarizedApp"
        ) {
            return None;
        }
    }

    let mut has_build = false;
    let mut has_test = false;
    let mut has_project_or_scheme = false;

    for a in args {
        match a.as_str() {
            "test" | "test-without-building" => has_test = true,
            "build" | "build-for-testing" | "analyze" | "archive" => has_build = true,
            "-project" | "-workspace" | "-scheme" | "-target" => has_project_or_scheme = true,
            _ => {}
        }
    }

    if has_test {
        Some(XcodeMode::Test)
    } else if has_build {
        Some(XcodeMode::Build)
    } else if has_project_or_scheme && !args.iter().any(|a| a == "clean") {
        // Default `xcodebuild -scheme Foo` action is `build`.
        Some(XcodeMode::Build)
    } else {
        None
    }
}

pub fn run_xcodebuild(
    xcode_bin: &str,
    env_vars: &[(String, String)],
    args: &[String],
    mode: XcodeMode,
    pretty: bool,
) -> i32 {
    let Ok(captured) = spawn_or_emit_fail(xcode_bin, env_vars, args, pretty, |msg| {
        CheckReport::fail_single(msg, 0.0)
    }) else {
        return 127;
    };

    let cwd = env::current_dir().ok();
    match mode {
        XcodeMode::Build => {
            let report = parse_xcode_build(
                &captured.stdout,
                &captured.stderr,
                captured.exit_code,
                captured.duration_s,
                cwd.as_deref(),
            );
            emit_json(&report, pretty);
        }
        XcodeMode::Test => match parse_xcode_test(
            &captured.stdout,
            &captured.stderr,
            captured.exit_code,
            captured.duration_s,
            cwd.as_deref(),
        ) {
            XcodeTestOutcome::CompileFailure(r) => emit_json(&r, pretty),
            XcodeTestOutcome::TestResult(r) => emit_json(&r, pretty),
        },
    }

    captured.exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn detects_build_and_test_actions_and_skips_info_flags() {
        assert_eq!(
            detect_xcode_mode(&s(&[
                "-project",
                "App.xcodeproj",
                "-scheme",
                "App",
                "build"
            ])),
            Some(XcodeMode::Build)
        );
        assert_eq!(
            detect_xcode_mode(&s(&[
                "-workspace",
                "App.xcworkspace",
                "-scheme",
                "App",
                "test"
            ])),
            Some(XcodeMode::Test)
        );
        assert_eq!(
            detect_xcode_mode(&s(&["-scheme", "App"])),
            Some(XcodeMode::Build)
        );
        assert!(detect_xcode_mode(&s(&["-version"])).is_none());
        assert!(detect_xcode_mode(&s(&["-list", "-project", "App.xcodeproj"])).is_none());
        assert!(detect_xcode_mode(&s(&["-showBuildSettings", "-scheme", "App"])).is_none());
        assert!(detect_xcode_mode(&s(&["-scheme", "App", "clean"])).is_none());
    }

    #[test]
    fn detects_swift_build_and_test() {
        assert_eq!(
            detect_swift_mode(&s(&["build", "-c", "release"])),
            Some(XcodeMode::Build)
        );
        assert_eq!(detect_swift_mode(&s(&["test"])), Some(XcodeMode::Test));
        assert!(detect_swift_mode(&s(&["build", "--show-bin-path"])).is_none());
        assert!(detect_swift_mode(&s(&["test", "--list-tests"])).is_none());
        assert!(detect_swift_mode(&s(&["package", "resolve"])).is_none());
    }
}
