//! Private reports shared by adapters that retain the native streams.
use crate::contracts::captured::MAX_CAPTURE_BYTES;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) struct ReportFile(PathBuf);

impl ReportFile {
    pub(crate) fn new(name: &str) -> Option<Self> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("shk-report-{}-{nonce}", std::process::id()));
        if !dir.is_absolute() {
            return None;
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir).ok()?;
        Some(Self(dir.join(name)))
    }

    pub(crate) fn path(&self) -> Option<&str> {
        self.0.to_str()
    }

    pub(crate) fn read(&self) -> Option<String> {
        read_regular_file_bounded(&self.0, MAX_CAPTURE_BYTES)
    }
}

impl Drop for ReportFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> Option<String> {
    let link_meta = std::fs::symlink_metadata(path).ok()?;
    if !link_meta.file_type().is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes as u64 {
        return None;
    }
    let mut buf = Vec::new();
    file.take(max_bytes as u64 + 1).read_to_end(&mut buf).ok()?;
    if buf.len() > max_bytes {
        return None;
    }
    String::from_utf8(buf).ok()
}

/// Track the test XML files present before a Maven or Gradle invocation.
pub(crate) struct Snapshot {
    dir: &'static str,
    files: BTreeMap<PathBuf, SystemTime>,
}

impl Snapshot {
    pub fn take(dir: &'static str) -> Option<Self> {
        let mut files = BTreeMap::new();
        let mut path = PathBuf::new();
        for part in Path::new(dir).components() {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Some(Self { dir, files });
                }
                _ => return None,
            }
        }
        let mut budget = MAX_CAPTURE_BYTES as u64;
        for entry in fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.starts_with("TEST-") || !name.ends_with(".xml") {
                continue;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            budget = budget.checked_sub(meta.len())?;
            files.insert(entry.path(), meta.modified().ok()?);
        }
        Some(Self { dir, files })
    }

    /// Discard the whole batch if any report is stale, unreadable or changes during capture.
    pub fn reports(&self) -> Option<Vec<String>> {
        let current = Self::take(self.dir)?;
        let mut reports = Vec::with_capacity(current.files.len());
        let mut remaining = MAX_CAPTURE_BYTES;
        for (path, time) in &current.files {
            if self.files.get(path).is_some_and(|before| time <= before) {
                return None;
            }
            let xml = read_regular_file_bounded(path, remaining)?;
            remaining = remaining.checked_sub(xml.len())?;
            reports.push(xml);
        }
        if reports.is_empty() || Self::take(self.dir)?.files != current.files {
            return None;
        }
        Some(reports)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_limit_is_inclusive_and_never_returns_a_partial_record() {
        let file = ReportFile::new("report.json").unwrap();
        let path = file.0.clone();
        fs::write(&path, "1234").unwrap();
        assert_eq!(read_regular_file_bounded(&path, 4).as_deref(), Some("1234"));
        assert!(read_regular_file_bounded(&path, 3).is_none());
        drop(file);
        assert!(!path.parent().unwrap().exists());
    }

    #[cfg(unix)]
    #[test]
    fn bounded_file_reader_rejects_non_regular_files() {
        assert!(read_regular_file_bounded(Path::new("/dev/zero"), 1024).is_none());
    }
}
