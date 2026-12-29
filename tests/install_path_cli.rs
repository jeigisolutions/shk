//! Check onboarding against a login-shell environment distinct from the caller.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn executable(path: &Path, content: &str) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn init_and_installer_ignore_parent_path_and_verify_the_resolved_binary() {
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("shk-login-path-{id}"));
    for dir in [
        "home",
        "parent bin",
        "profile",
        "wrong",
        "shell",
        "archive",
        "install",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    let parent = root.join("parent bin");
    let binary = parent.join("shk");
    fs::copy(env!("CARGO_BIN_EXE_shk"), &binary).unwrap();
    let shell = root.join("shell/bash");
    // Execute the real probe, with a controlled stand-in for login startup files.
    executable(
        &shell,
        "#!/bin/sh\n[ \"$1\" = -lc ] || exit 99\nshift\nif [ -n \"$PROFILE_BIN\" ]; then PATH=\"$PROFILE_BIN:$PATH\"; export PATH; fi\nexec /bin/sh -c \"$@\"\n",
    );
    executable(&root.join("wrong/shk"), "#!/bin/sh\nexit 0\n");
    executable(
        &root.join("archive/shk"),
        "#!/bin/sh\nprintf 'shk test\\n'\n",
    );
    let archive = root.join("release.tar.gz");
    assert!(
        Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(root.join("archive"))
            .arg("shk")
            .status()
            .unwrap()
            .success()
    );
    // Supply a local release archive; no network or system install directories are used.
    executable(
        &parent.join("curl"),
        "#!/bin/sh\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = -o ]; then /bin/cp \"$FIXTURE_ARCHIVE\" \"$2\"; exit; fi\n  shift\ndone\nexit 2\n",
    );
    let mut failures = Vec::new();
    for installer in [false, true] {
        let expected = if installer {
            root.join("install/shk")
        } else {
            binary.clone()
        };
        let link = root.join("profile/shk");
        if link.symlink_metadata().is_ok() {
            fs::remove_file(&link).unwrap();
        }
        symlink(&expected, &link).unwrap();
        for (profile, should_warn) in [("", true), ("wrong", true), ("profile", false)] {
            let mut command = if installer {
                let mut c = Command::new("/bin/sh");
                c.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"));
                c
            } else {
                let mut c = Command::new(&binary);
                c.args(["init", "--codex", "--dry-run"]);
                c
            };
            let out = command
                .env("HOME", root.join("home"))
                .env("SHELL", &shell)
                .env("PATH", format!("{}:/usr/bin:/bin", parent.display()))
                .env(
                    "PROFILE_BIN",
                    if profile.is_empty() {
                        String::new()
                    } else {
                        root.join(profile).display().to_string()
                    },
                )
                .env("SHK_INSTALL_DIR", root.join("install"))
                .env("FIXTURE_ARCHIVE", &archive)
                .output()
                .unwrap();
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if !out.status.success() || text.contains("Warning:") != should_warn {
                failures.push(format!("installer={installer}, profile={profile:?}, expected warning={should_warn}: {text}"));
            }
        }
    }
    fs::remove_dir_all(&root).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
