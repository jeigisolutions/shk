//! Unix Makefiles emit one progress record per build step and completed target.
use crate::util::{CapturedOutput, passthrough};
use serde_json::{Value, json};
use std::path::Path;

pub fn supported(args: &[String]) -> bool {
    let [build, dir, rest @ ..] = args else {
        return false;
    };
    if build != "--build" || dir.is_empty() || dir.starts_with('-') {
        return false;
    }
    let mut flags = rest.iter().peekable();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--target" | "-t" | "--config" => {
                if flags
                    .next()
                    .is_none_or(|v| v.is_empty() || v.starts_with('-'))
                {
                    return false;
                }
            }
            "--parallel" | "-j" => {
                flags.next_if(|v| v.parse::<usize>().is_ok());
            }
            s if s
                .strip_prefix("-j")
                .is_some_and(|v| v.parse::<usize>().is_ok()) => {}
            _ => return false,
        }
    }
    true
}

pub fn run(program: &str, vars: &[(String, String)], args: &[String], pretty: bool) -> i32 {
    // Resolve the directory at execution time, after any leading shell cd.
    let cache = Path::new(&args[1]).join("CMakeCache.txt");
    if !cache.is_file()
        || !std::fs::read_to_string(cache).is_ok_and(|s| {
            s.lines()
                .any(|line| line == "CMAKE_GENERATOR:INTERNAL=Unix Makefiles")
        })
    {
        return passthrough(program, vars, args);
    }
    crate::execution::execute(program, vars, args, pretty, |out| {
        Some((extract(out)?, false))
    })
}

fn extract(out: &CapturedOutput) -> Option<Value> {
    if out.exit_code != 0 || !out.stderr.is_empty() || !out.stdout.ends_with('\n') {
        return None;
    }
    let mut targets = Vec::new();
    let (mut compiled, mut linked) = (0, 0);
    for line in out.stdout.lines() {
        let (percent, step) = line.strip_prefix('[')?.split_once("%] ")?;
        if percent.len() != 3 || percent.trim_start().parse::<u8>().ok()? > 100 {
            return None;
        }
        let (kind, name) = step.rsplit_once(' ')?;
        if name.is_empty() || name.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return None;
        }
        match kind {
            "Built target" => targets.push(name),
            "Building C object" | "Building CXX object"
                if name.contains("CMakeFiles/")
                    && name.contains(".dir/")
                    && name.ends_with(".o") =>
            {
                compiled += 1
            }
            "Linking C executable"
            | "Linking CXX executable"
            | "Linking C static library"
            | "Linking CXX static library"
            | "Linking C shared library"
            | "Linking CXX shared library" => linked += 1,
            _ => return None,
        }
    }
    if targets.is_empty()
        || linked > targets.len()
        || !out.stdout.lines().next_back()?.contains("] Built target ")
    {
        return None;
    }
    Some(json!({"compiled":compiled,"linked":linked,"targets":targets}))
}
