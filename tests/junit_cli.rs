//! CLI boundaries for test reporters. Tools execute once and keep their original exit codes.
#![cfg(unix)]
use serde_json::{Value, json};
use std::fs;
use std::process::Output;
#[path = "common/captured.rs"]
mod captured;
use captured::prepared;

fn invoke(tool: &str, args: &[&str], script: &str, stdout: &str, xml: &str, code: i32) -> Output {
    prepared(tool, args, script, stdout, xml, code, |_| {})
}
const WRITE: &str = r#"test "$1" = --output-junit
printf '%s' "$XML" > "$2"
echo diagnostic >&2"#;
const NATIVE: &str = "Test project build\nStart 1: sample\n1/1 Test  #1: sample .......... Passed 0.01 sec\n100% tests passed, 0 tests failed out of 1\nTotal Test time (real) = 0.01 sec\n";
const REPORT: &str = r#"<testsuite tests="1" failures="0" disabled="0" skipped="0"><testcase name="sample" status="run"/></testsuite>"#;

#[test]
fn ctest_private_report_and_padded_test_numbers() {
    let out = invoke("ctest", &[], WRITE, NATIVE, REPORT, 0);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":1})
    );
    assert_eq!(out.stderr, b"diagnostic\n");
}
#[test]
fn ctest_retains_failure_output_and_entities() {
    let xml = r#"<testsuite tests="1" failures="1" skipped="0" disabled="0"><testcase name="sample" status="fail"><failure message="Failed"/><system-out>expected &lt;42&gt;
got 41</system-out></testcase></testsuite>"#;
    let native = NATIVE.replace("Passed", "***Failed").replace(
        "100% tests passed, 0",
        "expected <42>\ngot 41\n0% tests passed, 1",
    );
    let out = invoke("ctest", &[], WRITE, &native, xml, 8);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["failures"][0]["output"], "expected <42>\ngot 41");
    assert_eq!(report["failed"], 1);
}
#[test]
fn ctest_preserves_untrusted_inconsistent_or_expensive_reports() {
    for (native, data, exit) in [
        (NATIVE, "", 0),
        (NATIVE, "<invalid", 0),
        (NATIVE, REPORT, 8),
        (NATIVE, &REPORT.replace("tests=\"1", "tests=\"2"), 0),
        (&format!("{NATIVE}unrecognized warning\n"), REPORT, 0),
    ] {
        let out = invoke("ctest", &[], WRITE, native, data, exit);
        assert_eq!(out.stdout, native.as_bytes());
    }
    let xml = REPORT.replace("failures=\"0", "failures=\"1").replace(
        "status=\"run\"/>",
        &format!(
            "status=\"fail\"><failure message=\"Failed\"/><system-out>{}</system-out></testcase>",
            "x".repeat(900)
        ),
    );
    let native = NATIVE
        .replace("0 tests failed", "1 tests failed")
        .replace("Passed", "***Failed");
    assert_eq!(
        invoke("ctest", &[], WRITE, &native, &xml, 8).stdout,
        native.as_bytes()
    );
}
#[test]
fn ctest_respects_explicit_report_paths() {
    let out = invoke(
        "ctest",
        &["--output-junit", "mine.xml"],
        "test \"$#\" = 2 && test \"$2\" = mine.xml",
        "already reporting",
        "",
        0,
    );
    assert_eq!(out.stdout, b"already reporting");
}

const JAVA_PASS: &str = r#"<testsuite tests="2" failures="0" errors="0" skipped="1"><testcase classname="Price" name="price"/><testcase classname="Price" name="old"><skipped/></testcase></testsuite>"#;
const JAVA_FAIL: &str = r#"<testsuite tests="1" failures="1" errors="0" skipped="0"><testcase classname="Price" name="price"><failure type="AssertionError" message="expected &lt;42&gt; but was &lt;41&gt;"><![CDATA[AssertionError: expected <42> but was <41>
    at Price.price(Price.java:7)
    at org.junit.Assert.fail(Assert.java:4)
    at jdk.proxy1/jdk.proxy1.$Proxy4.processTestClass(Unknown Source)
    at worker.org.gradle.process.internal.worker.GradleWorkerMain.run(GradleWorkerMain.java:69)
Caused by: wrong price]]></failure></testcase></testsuite>"#;
const MVN_WRITE: &str = r#"mkdir -p target/surefire-reports
printf '%s' "$XML" >target/surefire-reports/TEST-Price.xml"#;
const MVN_PASS: &str =
    "[INFO] Tests run: 2, Failures: 0, Errors: 0, Skipped: 1\n[INFO] BUILD SUCCESS\n";
const MVN_FAIL: &str = "[ERROR] Tests run: 1, Failures: 1, Errors: 0, Skipped: 0\n[INFO] BUILD FAILURE\n[ERROR] Failed to execute goal org.apache.maven.plugins:maven-surefire-plugin:3:test (default-test) on project shop: There are test failures.\n";

fn java_failure(out: Output) {
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let f = &v["failures"][0];
    assert_eq!(f["test"], "Price#price");
    assert_eq!(f["message"], "expected <42> but was <41>");
    assert_eq!(
        f["detail"],
        "    at Price.price(Price.java:7)\nCaused by: wrong price"
    );
    assert_eq!(v["failed"], 1);
    assert_eq!(v["passed"], 0);
}

#[test]
fn maven_summary_corroborates_xml_and_keeps_warnings() {
    let log = format!(
        "{}[WARNING] review compilation\n{MVN_PASS}",
        "[INFO] Running Price\n".repeat(12)
    );
    let out = invoke("mvnw", &["-B", "test"], MVN_WRITE, &log, JAVA_PASS, 0);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["skipped"], 1);
    assert_eq!(v["passed"], 1);
    assert_eq!(v["output"], "[WARNING] review compilation");
}

#[test]
fn maven_comparison_keeps_user_frames_and_nested_causes() {
    let log = format!("{}{MVN_FAIL}", "[INFO] Running Price\n".repeat(30));
    java_failure(invoke("mvn", &["test"], MVN_WRITE, &log, JAVA_FAIL, 1));
}
#[test]
fn maven_preserves_other_build_failures_and_bad_or_missing_reports() {
    let compile = MVN_FAIL.replace("surefire", "compiler");
    for (log, xml, rc) in [
        (MVN_PASS, JAVA_FAIL, 0),
        (MVN_PASS, "<testsuite/>", 0),
        (MVN_PASS, "", 0),
        (MVN_FAIL, JAVA_PASS, 1),
        (&compile, JAVA_FAIL, 1),
        (MVN_PASS, &JAVA_PASS.replace("tests=\"2", "tests=\"1"), 0),
    ] {
        let log = format!("{}{log}", "[INFO] Compiling sources\n".repeat(24));
        assert_eq!(
            invoke("mvn", &["test"], MVN_WRITE, &log, xml, rc).stdout,
            log.as_bytes()
        );
    }
}

#[test]
fn maven_ignores_stale_xml_even_when_totals_match() {
    let log = format!("{}{MVN_PASS}", "[INFO] Running Price\n".repeat(12));
    let out = prepared("mvn", &["test"], ":", &log, "", 0, |dir| {
        let reports = dir.join("target/surefire-reports");
        fs::create_dir_all(&reports).unwrap();
        fs::write(reports.join("TEST-Price.xml"), JAVA_PASS).unwrap();
    });
    assert_eq!(out.stdout, log.as_bytes());
}
#[test]
fn maven_plugin_warnings_keep_selected_and_rejected_versions() {
    let log = format!(
        "[WARNING] Ignoring incompatible plugin version 4:\nThe plugin tool:compiler:4 has unmet prerequisites:\n Required Maven version 4 is not met by current version 3\n[INFO] Selected plugin tool:compiler:3\n{MVN_PASS}"
    );
    let out = invoke("mvn", &["test"], MVN_WRITE, &log, JAVA_PASS, 0);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        v["incompatiblePlugins"]["tool:compiler"],
        json!({"requires":{"4":"4"},"running":"3","selected":"3"})
    );
}

const GRADLE_WRITE: &str = r#"mkdir -p build/test-results/test
printf '%s' "$XML" >build/test-results/test/TEST-Price.xml"#;
const GRADLE_FAIL: &str =
    "> Task :test FAILED\nPrice > price FAILED\n    AssertionError at Price.java:7\n";
const GRADLE_ERR: &str = "1 test completed, 1 failed\nFAILURE: Build failed with an exception.\n* What went wrong:\nExecution failed for task ':test'.\n> There were failing tests. See the report at: file:///project/build/reports/tests/test/index.html\n* Try:\n> Run with --scan to get full insights.\nBUILD FAILED in 1s\n";
fn gradle_failure(stderr: &str) -> Output {
    let script = format!("{GRADLE_WRITE}\ncat >&2 <<'END'\n{stderr}END");
    invoke(
        "gradlew",
        &["clean", "test"],
        &script,
        GRADLE_FAIL,
        JAVA_FAIL,
        1,
    )
}
#[test]
fn gradle_extracts_comparison_missing_from_console() {
    let out = gradle_failure(GRADLE_ERR);
    assert!(out.stderr.is_empty());
    java_failure(out);
}
#[test]
fn gradle_other_errors_and_inconsistent_totals_preserve_both_streams() {
    for err in [
        format!("IMPORTANT\n{GRADLE_ERR}"),
        GRADLE_ERR.replace("1 test completed", "3 tests completed"),
        GRADLE_ERR.replace(":test", ":compileJava"),
    ] {
        let out = gradle_failure(&err);
        assert_eq!(out.stderr, err.as_bytes());
        assert_eq!(out.stdout, GRADLE_FAIL.as_bytes());
    }
}
#[test]
fn gradle_cached_or_unrelated_tasks_never_report_success_from_xml() {
    for task in [
        ":test UP-TO-DATE",
        ":test NO-SOURCE",
        ":test FROM-CACHE",
        ":other:test",
        ":test SKIPPED",
        ":test\n> Task :child:test",
    ] {
        let log = format!("> Task :compileJava\n> Task {task}\nBUILD SUCCESSFUL in 1s\n");
        let out = invoke("gradle", &["test"], GRADLE_WRITE, &log, JAVA_PASS, 0);
        assert_eq!(out.stdout, log.as_bytes());
    }
}
#[test]
fn gradle_success_keeps_warnings_and_skips() {
    let log = "> Task :compileJava\n> Task :test\nDeprecated Gradle features\nBUILD SUCCESSFUL in 499ms\n3 actionable tasks: 3 executed\n";
    let out = invoke(
        "gradle",
        &["test", "--tests", "Price"],
        GRADLE_WRITE,
        log,
        JAVA_PASS,
        0,
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":1,"skipped":1,"output":"Deprecated Gradle features"})
    );
    let old = prepared("gradle", &["test"], ":", log, "", 0, |dir| {
        let reports = dir.join("build/test-results/test");
        fs::create_dir_all(&reports).unwrap();
        fs::write(reports.join("TEST-Price.xml"), JAVA_PASS).unwrap();
    });
    assert_eq!(old.stdout, log.as_bytes());
}

#[test]
fn ctest_accepts_short_success_summary_only_with_matching_xml() {
    let short = NATIVE.replace("passed, 0 tests failed", "passed");
    let out = invoke("ctest", &[], WRITE, &short, REPORT, 0);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":1})
    );
    let mismatch = short.replace("out of 1", "out of 2");
    assert_eq!(
        invoke("ctest", &[], WRITE, &mismatch, REPORT, 0).stdout,
        mismatch.as_bytes()
    );
}

#[test]
fn maven_310_error_level_still_requires_a_surefire_failure() {
    let fail = MVN_FAIL.replace("[INFO] BUILD FAILURE", "[ERROR] BUILD FAILURE");
    let log = format!("{}{fail}", "[INFO] Running Price\n".repeat(30));
    java_failure(invoke("mvn", &["test"], MVN_WRITE, &log, JAVA_FAIL, 1));
    let compiler = log.replace("surefire", "compiler");
    assert_eq!(
        invoke("mvn", &["test"], MVN_WRITE, &compiler, JAVA_FAIL, 1).stdout,
        compiler.as_bytes()
    );
}

#[test]
fn maven_aggregates_fresh_reports_but_rejects_a_mixed_snapshot() {
    let log = format!(
        "{}[INFO] Tests run: 4, Failures: 0, Errors: 0, Skipped: 2\n[INFO] BUILD SUCCESS\n",
        "[INFO] Running Price\n".repeat(12)
    );
    let both = format!(
        "{MVN_WRITE}\ncp target/surefire-reports/TEST-Price.xml target/surefire-reports/TEST-Other.xml"
    );
    let out = invoke("mvn", &["test"], &both, &log, JAVA_PASS, 0);
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"passed":2,"skipped":2})
    );

    let stale = prepared("mvn", &["test"], MVN_WRITE, &log, JAVA_PASS, 0, |dir| {
        let reports = dir.join("target/surefire-reports");
        fs::create_dir_all(&reports).unwrap();
        fs::write(reports.join("TEST-Other.xml"), JAVA_PASS).unwrap();
    });
    assert_eq!(stale.stdout, log.as_bytes());
}

#[test]
fn gradle_keeps_the_native_output_if_any_report_is_a_symlink() {
    let log = "> Task :compileJava\n> Task :test\nBUILD SUCCESSFUL in 1s\n3 actionable tasks: 3 executed\n";
    let out = invoke(
        "gradle",
        &["test"],
        "mkdir -p build/test-results/test\nprintf '%s' \"$XML\" > actual.xml\nln -s \"$PWD/actual.xml\" build/test-results/test/TEST-Price.xml",
        log,
        JAVA_PASS,
        0,
    );
    assert_eq!(out.stdout, log.as_bytes());
}

#[test]
fn build_tools_ignore_fresh_xml_from_the_other_build_directory() {
    let gradle_log = "> Task :compileJava\n> Task :test\nBUILD SUCCESSFUL in 1s\n3 actionable tasks: 3 executed\n";
    for (tool, write_other, log) in [
        ("gradle", MVN_WRITE, gradle_log),
        ("mvn", GRADLE_WRITE, MVN_PASS),
    ] {
        let out = invoke(tool, &["test"], write_other, log, JAVA_PASS, 0);
        assert_eq!(out.stdout, log.as_bytes(), "{tool}");
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn ctest_requires_its_own_test_status_even_when_java_totals_match() {
    let xml = r#"<testsuite tests="1" failures="0" errors="0" skipped="0" disabled="0"><testcase classname="Price" name="sample"/></testsuite>"#;
    let out = invoke("ctest", &[], WRITE, NATIVE, xml, 0);
    assert_eq!(out.stdout, NATIVE.as_bytes());
    assert_eq!(out.stderr, b"diagnostic\n");
}
