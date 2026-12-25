//! Private reports shared by adapters that retain the native streams.
use crate::util::MAX_CAPTURE_BYTES;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) struct ReportFile(pub(crate) PathBuf);

impl ReportFile {
    pub(crate) fn new(name: &str) -> Option<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("shk-report-{}-{nonce}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).ok()?;
        Some(Self(dir.join(name)))
    }

    pub(crate) fn read(&self) -> Option<String> {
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

// Measure exactly what will be written, including the final newline and pretty printing.
pub(crate) fn worthwhile(native: usize, grouped: usize) -> bool {
    native > 0 && grouped <= native - native.div_ceil(5)
}
