//! Exercise onboarding through the binary with an isolated home.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const HOOK: &str = if cfg!(windows) {
    "shk.exe hook"
} else {
    "shk hook"
};

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_shk"))
        .env("HOME", home)
        .env("USERPROFILE", home)
        .arg("init")
        .args(args)
        .output()
        .unwrap()
}

fn install(home: &Path, args: &[&str]) {
    let out = run(home, args);
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn dry_run_and_unknown_options_do_not_write_to_the_home_directory() {
    let home = temp_home("dry");
    let out = run(&home, &["--claude", "--dry-run"]);
    assert!(out.status.success());
    let actions = String::from_utf8(out.stdout).unwrap();
    assert!(actions.contains("[dry-run]") && actions.contains("settings.json"));
    assert!(!actions.contains("hooks.toml"));
    assert_eq!(run(&home, &["--unknown"]).status.code(), Some(2));
    assert!(!home.join(".config").exists());
    assert_eq!(fs::read_dir(home.join(".claude")).unwrap().count(), 0);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn selected_agent_errors_propagate_without_overwriting_invalid_settings() {
    let home = temp_home("error");
    let settings = home.join(".claude/settings.json");
    fs::write(&settings, "{bad json").unwrap();
    let out = run(&home, &["--claude"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid JSON"));
    assert_eq!(fs::read_to_string(settings).unwrap(), "{bad json");
    assert!(!home.join(".vibe/hooks.toml").exists());
    fs::remove_dir_all(home).unwrap();
}

fn temp_home(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("shk-init-test-{tag}-{nanos}"));
    fs::create_dir_all(dir.join(".claude")).unwrap();
    fs::create_dir_all(dir.join(".gemini").join("config")).unwrap();
    fs::create_dir_all(dir.join(".hermes")).unwrap();
    fs::create_dir_all(dir.join(".vibe")).unwrap();
    dir
}

#[test]
fn default_init_wires_hooks_and_core_shk_md_without_hygiene() {
    let home = temp_home("core-only");
    install(&home, &[]);

    let claude = fs::read_to_string(home.join(".claude/settings.json")).unwrap();
    assert!(claude.contains(HOOK));
    let claude_md = fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap();
    assert_eq!(claude_md.matches("SHK.md").count(), 1);
    let shk_md = fs::read_to_string(home.join(".config/shk/SHK.md")).unwrap();
    assert!(shk_md.contains("shk cargo check"));
    assert!(shk_md.contains("Binary path:"));
    assert!(!shk_md.contains("CLI Token Hygiene"));

    let gemini = fs::read_to_string(home.join(".gemini/config/hooks.json")).unwrap();
    assert!(gemini.contains(HOOK));

    assert!(home.join(".hermes/plugins/shk/plugin.yaml").exists());
    assert!(home.join(".hermes/plugins/shk/__init__.py").exists());

    let vibe = fs::read_to_string(home.join(".vibe/hooks.toml")).unwrap();
    assert!(vibe.contains("type = \"pre_tool\""));
    assert!(vibe.contains(HOOK));

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn init_all_adds_hygiene_rules_and_uninstall_removes_everything() {
    let home = temp_home("all");

    install(&home, &["--all"]);
    install(&home, &["--all"]);

    let claude_md = fs::read_to_string(home.join(".claude/CLAUDE.md")).unwrap();
    assert_eq!(claude_md.matches("SHK.md").count(), 1);
    let shk_md = fs::read_to_string(home.join(".config/shk/SHK.md")).unwrap();
    assert!(shk_md.contains("shk cargo check"));
    assert!(shk_md.contains("CLI Token Hygiene"));

    install(&home, &["--uninstall"]);

    let claude_json = fs::read_to_string(home.join(".claude/settings.json")).unwrap();
    assert!(!claude_json.contains(HOOK));
    assert!(!home.join(".hermes/plugins/shk").exists());
    let vibe_after = fs::read_to_string(home.join(".vibe/hooks.toml")).unwrap();
    assert!(!vibe_after.contains("name = \"shk\""));
    assert!(!home.join(".config/shk/SHK.md").exists());

    let _ = fs::remove_dir_all(&home);
}

#[test]
fn explicit_selection_and_uninstall_preserve_other_settings() {
    let home = temp_home("selected");
    let settings = home.join(".claude/settings.json");
    fs::write(
        &settings,
        r#"{"model":"local","hooks":{"Stop":[{"custom":true}]}}"#,
    )
    .unwrap();
    install(&home, &["--claude"]);
    assert!(!home.join(".vibe/hooks.toml").exists());
    assert!(fs::read_to_string(&settings).unwrap().contains(HOOK));
    install(&home, &["--claude", "--uninstall"]);
    let after: serde_json::Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    assert_eq!(after["model"], "local");
    assert_eq!(after["hooks"]["Stop"][0]["custom"], true);
    assert!(!after.to_string().contains(HOOK));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn custom_binary_recognizes_its_own_hook_and_preserves_similarly_named_hooks() {
    let home = temp_home("custom");
    let bin = home.join(format!("shk-custom{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_shk"), &bin).unwrap();
    let settings = home.join(".claude/settings.json");
    fs::write(
        &settings,
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"command":"other-shk hook"}]}]}}"#,
    )
    .unwrap();
    for uninstall in [false, false, true] {
        let mut cmd = Command::new(&bin);
        cmd.env("HOME", &home)
            .env("USERPROFILE", &home)
            .args(["init", "--claude"]);
        if uninstall {
            cmd.arg("--uninstall");
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let contents = fs::read_to_string(&settings).unwrap();
        assert_eq!(
            contents.matches("shk-custom").count(),
            usize::from(!uninstall)
        );
        assert_eq!(contents.matches("other-shk hook").count(), 1);
    }
    fs::remove_dir_all(home).unwrap();
}
