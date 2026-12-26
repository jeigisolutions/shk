use crate::commands::adapter::{Adapter, Capture, Invocation};
use crate::commands::arguments::{has_help_flag, insert_flags_at};
use crate::contracts::schema::Outcome;
use crate::tools::docker::{self, DockerBuildReport};

#[derive(Clone, Copy)]
pub(crate) struct Docker {
    insert: usize,
}

impl Adapter for Docker {
    type Detail<'a> = DockerBuildReport;

    fn recognize(input: Invocation<'_>) -> Option<Self> {
        Some(Self {
            insert: detect_docker_build(input.args)?,
        })
    }

    fn arguments(self, args: &[String], _path: Option<&str>) -> Option<Vec<String>> {
        Some(insert_flags_at(args, self.insert, &["--progress=plain"]))
    }

    fn extract(self, capture: Capture<'_>) -> Outcome<Self::Detail<'_>> {
        Outcome::Report(docker::extract(capture.out))
    }

    fn spawn_error<'a>(self, _program: &str, msg: String) -> Outcome<Self::Detail<'a>> {
        Outcome::Report(DockerBuildReport::fail_single(msg))
    }
}

/// Detects `docker build ...`, `docker buildx build ...`, and `docker compose build ...`.
/// Returns the index in `args` right after `build` where `--progress=plain` can be inserted.
fn detect_docker_build(args: &[String]) -> Option<usize> {
    if has_help_flag(args)
        || args
            .iter()
            .any(|a| matches!(a.as_str(), "-q" | "--quiet") || a.starts_with("--progress"))
    {
        return None;
    }

    match args.first()?.as_str() {
        "build" => Some(1),
        "buildx" | "compose" if args.get(1).map(String::as_str) == Some("build") => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod docker_tests {
    use super::*;
    use crate::commands::arguments::str_vec as s;

    #[test]
    fn detects_docker_build_variants() {
        assert_eq!(detect_docker_build(&s(&["build", "."])), Some(1));
        assert_eq!(detect_docker_build(&s(&["buildx", "build", "."])), Some(2));
        assert_eq!(detect_docker_build(&s(&["compose", "build"])), Some(2));
        assert!(detect_docker_build(&s(&["build", "-q", "."])).is_none());
        assert!(detect_docker_build(&s(&["ps"])).is_none());
    }
}
