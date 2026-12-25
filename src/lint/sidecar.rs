//! Private reports and detection of existing user output settings.
use crate::util::MAX_CAPTURE_BYTES;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct ReportFile(pub(super) PathBuf);

impl ReportFile {
    pub(super) fn new() -> Option<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("shk-lint-{}-{nonce}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).ok()?;
        Some(Self(dir.join("report.json")))
    }

    pub(super) fn read(&self) -> Option<String> {
        let meta = fs::symlink_metadata(&self.0).ok()?;
        if !meta.is_file() || meta.len() > MAX_CAPTURE_BYTES as u64 {
            return None;
        }
        fs::read_to_string(&self.0).ok()
    }
}

impl Drop for ReportFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

// Avoid replacing a configured reporter. A false positive just leaves output native.
pub(super) fn configured_output(files: &[String], marker: &str, vars: &[(String, String)]) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return true;
    };
    let home = vars
        .iter()
        .rev()
        .find(|(k, _)| k == "HOME")
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    cwd.ancestors().chain(home.as_deref()).any(|dir| {
        files.iter().any(|name| {
            let path = dir.join(name);
            path.is_file() && fs::read_to_string(path).map_or(true, |text| text.contains(marker))
        })
    })
}

pub(super) fn has_pylint_config(files: &[String], vars: &[(String, String)]) -> bool {
    vars.iter().any(|(key, _)| key == "PYLINTRC")
        || std::env::var_os("PYLINTRC").is_some()
        || configured_output(files, "output-format", vars)
}
