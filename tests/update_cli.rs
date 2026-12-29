//! End-to-end CLI tests for `shk update` using local offline `file://` release fixtures.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_sandbox(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("shk-update-test-{tag}-{nanos}"));
    fs::create_dir_all(dir.join("home/.claude")).unwrap();
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("releases")).unwrap();
    dir
}

fn file_url(path: &Path) -> String {
    let raw = path.display().to_string().replace('\\', "/");
    if raw.starts_with('/') {
        format!("file://{raw}")
    } else {
        format!("file:///{raw}")
    }
}

fn run_update(bin: &Path, home: &Path, releases: &Path, args: &[&str]) -> Output {
    Command::new(bin)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("SHK_RELEASE_BASE_URL", file_url(releases))
        .arg("update")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn check_mode_and_argument_validation_never_modify_binary() {
    let root = temp_sandbox("check");
    let exe_name = format!("shk{}", std::env::consts::EXE_SUFFIX);
    let bin = root.join("bin").join(&exe_name);
    fs::copy(env!("CARGO_BIN_EXE_shk"), &bin).unwrap();
    let original_bytes = fs::read(&bin).unwrap();

    let current_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    fs::write(root.join("releases/latest"), format!("{current_tag}\n")).unwrap();

    let up_to_date = run_update(
        &bin,
        &root.join("home"),
        &root.join("releases"),
        &["--check"],
    );
    assert!(up_to_date.status.success(), "{up_to_date:?}");
    let text = String::from_utf8_lossy(&up_to_date.stdout);
    assert!(text.contains("is up to date"), "{text}");

    let noop = run_update(&bin, &root.join("home"), &root.join("releases"), &[]);
    assert!(noop.status.success(), "{noop:?}");
    assert!(String::from_utf8_lossy(&noop.stdout).contains("already up to date"));

    fs::write(root.join("releases/latest"), "v99.1.0\n").unwrap();
    let avail = run_update(
        &bin,
        &root.join("home"),
        &root.join("releases"),
        &["--check"],
    );
    assert!(avail.status.success(), "{avail:?}");
    assert!(String::from_utf8_lossy(&avail.stdout).contains("Update available:"));

    for bad_args in [
        &["--unknown"][..],
        &["--version"][..],
        &["--version", "../bad"][..],
        &["--version=1.2"][..],
    ] {
        let bad = run_update(&bin, &root.join("home"), &root.join("releases"), bad_args);
        assert_eq!(bad.status.code(), Some(2), "{bad_args:?} -> {bad:?}");
    }

    assert_eq!(fs::read(&bin).unwrap(), original_bytes);
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
mod unix_install {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn current_artifact() -> Option<&'static str> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Some("shk-aarch64-apple-darwin.tar.gz"),
            ("macos", "x86_64") => Some("shk-x86_64-apple-darwin.tar.gz"),
            ("linux", "x86_64") => Some("shk-x86_64-unknown-linux-gnu.tar.gz"),
            ("linux", "aarch64") => Some("shk-aarch64-unknown-linux-gnu.tar.gz"),
            _ => None,
        }
    }

    fn stage_mock_release(root: &Path, tag: &str, artifact: &str, corrupt_hash: bool) {
        let payload_dir = root.join("payload");
        fs::create_dir_all(&payload_dir).unwrap();
        let mock_bin = payload_dir.join("shk");
        let log_file = root.join("invoked_init_args.txt");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  printf 'shk %s\\n' '{}'\n  exit 0\nfi\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            tag.trim_start_matches('v'),
            log_file.display()
        );
        fs::write(&mock_bin, script).unwrap();
        fs::set_permissions(&mock_bin, fs::Permissions::from_mode(0o755)).unwrap();

        let dl_dir = root.join("releases/download").join(tag);
        fs::create_dir_all(&dl_dir).unwrap();
        let archive_path = dl_dir.join(artifact);
        let status = Command::new("tar")
            .args(["-czf"])
            .arg(&archive_path)
            .arg("-C")
            .arg(&payload_dir)
            .arg("shk")
            .status()
            .unwrap();
        assert!(status.success());

        let sha_hex = if corrupt_hash {
            "0".repeat(64)
        } else {
            let shasum = Command::new("shasum")
                .args(["-a", "256"])
                .arg(&archive_path)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .or_else(|| {
                    Command::new("sha256sum")
                        .arg(&archive_path)
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                })
                .expect("either shasum or sha256sum must exist on Unix");
            String::from_utf8(shasum.stdout)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .to_string()
        };

        fs::write(
            dl_dir.join("SHA256SUMS.txt"),
            format!("{sha_hex}  {artifact}\n"),
        )
        .unwrap();
        fs::write(root.join("releases/latest"), format!("{tag}\n")).unwrap();
    }

    #[test]
    fn checksum_mismatch_aborts_without_modifying_installed_binary() {
        let Some(artifact) = current_artifact() else {
            return;
        };
        let root = temp_sandbox("corrupt");
        let bin = root.join("bin/shk");
        fs::copy(env!("CARGO_BIN_EXE_shk"), &bin).unwrap();
        let before = fs::read(&bin).unwrap();

        stage_mock_release(&root, "v99.0.0", artifact, true);
        let out = run_update(&bin, &root.join("home"), &root.join("releases"), &[]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("SHA-256 checksum mismatch"),
            "{out:?}"
        );
        assert_eq!(fs::read(&bin).unwrap(), before);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn updates_through_symlink_and_preserves_init_all_or_no_init_preferences() {
        let Some(artifact) = current_artifact() else {
            return;
        };

        // Case 1: Previously configured with `shk init --all`, invoked via symlink.
        let root = temp_sandbox("upgrade-all");
        let real_bin = root.join("bin/shk");
        fs::copy(env!("CARGO_BIN_EXE_shk"), &real_bin).unwrap();
        fs::create_dir_all(root.join("link")).unwrap();
        let linked_bin = root.join("link/shk");
        symlink(&real_bin, &linked_bin).unwrap();

        let init_out = Command::new(&linked_bin)
            .env("HOME", root.join("home"))
            .args(["init", "--claude", "--all"])
            .output()
            .unwrap();
        assert!(init_out.status.success(), "{init_out:?}");

        stage_mock_release(&root, "v99.2.0", artifact, false);
        let upd = run_update(&linked_bin, &root.join("home"), &root.join("releases"), &[]);
        assert!(upd.status.success(), "{upd:?}");
        assert!(
            fs::symlink_metadata(&linked_bin)
                .unwrap()
                .file_type()
                .is_symlink(),
            "symlink must remain intact while target binary is updated"
        );
        let ver = Command::new(&linked_bin).arg("--version").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&ver.stdout).trim(), "shk 99.2.0");
        assert_eq!(
            fs::read_to_string(root.join("invoked_init_args.txt"))
                .unwrap()
                .trim(),
            "init --all"
        );
        let _ = fs::remove_dir_all(&root);

        // Case 2: Core-only `shk init` refreshes plain `init`, while `--no-init` skips it.
        for (no_init, expected_log) in [(false, Some("init")), (true, None)] {
            let case_root = temp_sandbox(if no_init { "no-init" } else { "core-init" });
            let bin = case_root.join("bin/shk");
            fs::copy(env!("CARGO_BIN_EXE_shk"), &bin).unwrap();
            let init_out = Command::new(&bin)
                .env("HOME", case_root.join("home"))
                .args(["init", "--claude"])
                .output()
                .unwrap();
            assert!(init_out.status.success());

            stage_mock_release(&case_root, "v99.3.0", artifact, false);
            let args: &[&str] = if no_init {
                &["--version", "99.3.0", "--no-init"]
            } else {
                &["--version=v99.3.0"]
            };
            let out = run_update(
                &bin,
                &case_root.join("home"),
                &case_root.join("releases"),
                args,
            );
            assert!(out.status.success(), "{out:?}");
            let log_path = case_root.join("invoked_init_args.txt");
            match expected_log {
                Some(exp) => assert_eq!(fs::read_to_string(log_path).unwrap().trim(), exp),
                None => assert!(!log_path.exists()),
            }
            let _ = fs::remove_dir_all(&case_root);
        }
    }
}
