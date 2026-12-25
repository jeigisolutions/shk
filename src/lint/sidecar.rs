//! Detect existing user output settings.
use std::fs;
use std::path::PathBuf;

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
