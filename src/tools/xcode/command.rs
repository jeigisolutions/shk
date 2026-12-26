use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_or_version, program_basename, runner_flags};
use crate::contracts::schema::Outcome;
use crate::tools::xcode::{self, XcodeMode, XcodeOutcome};

#[derive(Clone, Copy)]
pub(crate) struct Xcode(XcodeMode);

impl Adapter for Xcode {
    type Detail<'a> = ();

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        let Invocation {
            program, args, id, ..
        } = input;
        let args = if program_basename(program) == "xcrun" {
            let tool = runner_flags(args, 0, &["-sdk", "--sdk", "-toolchain", "--toolchain"])?;
            if args.get(tool)? != id
                || args[..tool].iter().any(|a| {
                    a.trim_start_matches('-').starts_with("show-sdk-")
                        || matches!(a.as_str(), "-f" | "--find" | "-h" | "-help" | "-version")
                })
            {
                return None;
            }
            &args[tool + 1..]
        } else {
            args
        };
        match id {
            "swift" => detect_swift_mode(args),
            "xcodebuild" => detect_xcode_mode(args),
            _ => None,
        }
        .map(Self)
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        match xcode::extract(capture.out, self.0) {
            XcodeOutcome::Build(report) => Outcome::Check(report),
            XcodeOutcome::TestResult(report) => Outcome::Tests(report),
        }
    }
}

/// Detects `swift build` and `swift test` invocations while skipping info/query flags.
fn detect_swift_mode(args: &[String]) -> Option<XcodeMode> {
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
fn detect_xcode_mode(args: &[String]) -> Option<XcodeMode> {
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

#[cfg(test)]
mod xcode_tests {
    use super::*;
    use crate::commands::arguments::str_vec as s;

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
