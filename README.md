<div align="center">

<img src="assets/logo.svg" alt="Shrink (shk) logo" width="148" />

# Shrink (`shk`)

**Structured CLI output for coding agents.**

Turn build logs, test failures and repository state into compact JSON.

[![Version](https://img.shields.io/badge/version-v0.1.1-22D3EE?labelColor=0F172A)](#quick-start)
[![License: MIT](https://img.shields.io/badge/license-MIT-34D399?labelColor=0F172A)](Cargo.toml)
[![Harnesses](https://img.shields.io/badge/harnesses-Claude%20%7C%20Codex%20%7C%20Antigravity%20%7C%20OpenCode%20%7C%20Hermes%20%7C%20Vibe-6366F1?labelColor=0F172A)](#agent-setup)

</div>

---

Run `shk` before a supported command. When a build fails, the agent can read the file, line and diagnostic directly. When a test suite passes, it gets the totals without a line for every passing test.

```bash
shk cargo test
shk --pretty uv run pytest
shk xcodebuild -scheme App build
```

For example, a failed macOS build produced 1,795 lines of output. Here is the diagnostic from the [recorded run](docs/BENCHMARKS.md), formatted for readability.

```json
{
  "status": "fail",
  "totals": { "errors": 1, "warnings": 0, "duration_s": 2.5 },
  "errors": [
    {
      "file": "App/Utilities.swift",
      "line": 53,
      "msg": "cannot convert return expression of type 'String' to return type 'Int'"
    }
  ]
}
```

The build exited with code 65 in all three runs. The raw command produced 269,118 bytes. RTK returned 23,096 bytes and `shk` returned 213 bytes.

## Quick Start

### Install `shk`

```bash
# Pre-built binary (macOS, Linux, Windows via Git Bash)
curl -fsSL https://raw.githubusercontent.com/jeigisolutions/shk/main/install.sh | sh

# Or build from source with Cargo
cargo install --git https://github.com/jeigisolutions/shk.git
```

### Try it without hooks

Run `shk git status` in a Git checkout or `shk --pretty cargo test` in a Rust project. The underlying tool must be installed. To use `shk` automatically, see [agent setup](#agent-setup).

## How it works

The command determines which fields appear in the JSON report. For example, `shk` requests Cargo's JSON diagnostics and Git's porcelain status, and parses the text that pytest and Xcode print. Clean `cargo fmt --check` and `eslint` runs stay silent. Other clean diagnostic commands print `OK`. Warnings, errors and test results use compact JSON. Use `shk --pretty` to get indented JSON even for a clean check.

- **Diagnostics.** Where a check groups warnings, each group keeps the count and every distinct reported location. Long values, messages and warning lists can make a report large.
- **Passing tests.** A suite with 100 passes returns `{"passed":100}`. SHK keeps nonzero `ignored`, `skipped`, `xfailed`, `xpassed` and `warnings` counts. Node reports `todo` separately. Jest and Vitest include pending and todo tests in `skipped`. Use `--pretty` for the full summary with duration.
- **Git log.** Read `rows` using the field order in `cols`. A shared author or date appears once at the top level and applies to every row.
- **GitHub Actions.** `gh run view` keeps the run ID, workflow, state and distinct title. Job names appear under `passed`, `failed` or their specific state (such as `queued` or `cancelled`). Jobs with failed steps include `name` and `failed_steps`.
- **Jest and Vitest.** SHK removes known runner frames and uses the test file’s stack frame for the failure line. It keeps helper frames and multiline diffs. When a comparison ends in a single pair of labeled values, SHK records them once in `expected` and `actual`.
- **Test failures.** Reports include the test name and available source location, assertion and error details. For pytest, `assertion` holds the source expression when available and `message` carries pytest's rendered details. Operand order alone does not establish `actual` and `expected`, so pytest comparisons omit those fields. Expected failures and unexpected passes count toward the test total. Deselected tests do not.
- **Exit codes.** When a wrapped command exits normally, `shk` forwards its exit code. Each captured output stream has a 64 MiB safety limit. Exceeding it stops the command and reports a capture failure with exit code 127.
- **Scope.** Tool versions and output flags affect what the parser sees. The wrapper cannot recover text that a tool omits or shortens. It reads Vitest report files up to 64 MiB and falls back to inline output if the file is larger.

### Reading Ruff diagnostics

`shk ruff check` returns one row per violation. A shared `file` applies to every row. If paths differ, the first column holds the path. The `help` column appears when Ruff supplies fix instructions.

```json
{"file":"app.py","cols":["code","line","col","msg","help"],"rows":[["F401",1,8,"`os` imported but unused","Remove unused import: `os`"]]}
```

### Reading ESLint diagnostics

SHK groups errors and warnings separately by rule and exact message. Each group lists every distinct location in `file:line:column` order, using the coordinates ESLint supplies. If a location repeats, `count` gives the total number of occurrences.

```json
{"errors":[{"rule":"no-console","msg":"Unexpected console statement.","locations":["a.js:1:1","a.js:1:17","b.js:1:1"]}]}
```

A clean run exits 0 without printing a summary. A run that exceeds `--max-warnings` keeps the warnings, ESLint’s explanation and the failing exit code.

### Reading a pytest failure

Failing pytest runs put counts and `failures` at the top level. The test ID includes the filename. A separate `file` appears when the failure points elsewhere, such as a fixture in `conftest.py`.

```json
{"tests":1,"failed":1,"failures":[{"test":"test_roles.py::test_price","line":6,"assertion":"assert expected_price == actual_price","message":"assert 42 == 41"}]}
```

A passing run with one skipped test might return `{"passed":19,"skipped":1}`. SHK forwards pytest’s exit code.

### When you need the original output

Commands such as `rg`, `cat`, `git diff`, `git show`, `tsc`, `gh run list`, `gh pr list`, `gh pr view`, `gh issue list` and `gh issue view` pass through unchanged. For example, a search may depend on the very last match. The shell hook also skips pipelines, redirections and most command chains. It recognizes a single leading `cd <dir> &&` and common runner forms listed below.

For the complete log of a supported command, run it directly in a terminal without the agent hook. Optional [CLI hygiene rules](integrations/CLI_HYGIENE.md) are available through `shk init --all`.

## What Shrink Supports

| Ecosystem | Supported Commands | Recognized forms | Input format or parser |
|---|---|---|---|
| **Rust** | `cargo check\|c`, `cargo build\|b`, `cargo clippy`, `cargo doc`, `cargo test\|t`, `cargo nextest run`, `cargo fmt --check`, `cargo deny check` | `env VAR=VAL`, full paths, `cd &&` | `--message-format=json`, `--format json`, `libtest`/nextest, rustfmt diff |
| **Python** | `pytest`, `ruff check`, `pyright`, `basedpyright` | `uv run [flags]`, `python -m`, `python3 -m` | `--tb=short -r fE`, `--output-format=json`, `--outputjson` |
| **JS / TS** | `eslint`, `vitest run`, `jest`, `node --test` | `npx`, `pnpm exec`, `yarn`, `bunx` | `--format json`, `--reporter=json`, `--json`, TAP |
| **Xcode / Swift** | `xcodebuild build\|test\|build-for-testing\|test-without-building\|analyze\|archive`, `swift build\|test` | `env VAR=VAL`, full paths | Swift/Clang diagnostics + XCTest / Swift Testing |
| **Docker** | `docker build`, `docker buildx build`, `docker compose build` | `env VAR=VAL`, full paths | BuildKit `--progress=plain` |
| **Terraform / OpenTofu** | `terraform\|tofu validate`, `plan`, `apply -auto-approve` | `-chdir=<dir>`, `env VAR=VAL`, full paths | Native `-json` streaming NDJSON |
| **Ansible** | `ansible-playbook` | `uv run [flags]`, `env VAR=VAL`, full paths | `ANSIBLE_STDOUT_CALLBACK=json` |
| **Kubernetes** | `kubectl get`, `kubectl apply`, `kubectl rollout status` | `-n`, `--context`, `--kubeconfig`, `env` | Native `-o json` + apply/rollout |
| **GitHub CLI** | `gh pr checks`, `gh run view` | `env VAR=VAL`, full paths | Native `--json <fields>` |
| **Git** | `git status`, `git log`, `git merge` | `git -C <dir>` | `--porcelain=v2 --branch`, delimited format |

## Benchmarks

These charts show direct runs of the same tasks with raw commands, RTK and `shk`. The output chart estimates tokens with `ceil(characters / 4)`. The timing chart shows elapsed time for selected warm runs. Session costs and the time spent inside the wrapper alone are outside these measurements.

The charts predate the change to keep full diagnostic values and all warning locations. Current output can be larger. See the [benchmark ledger](docs/BENCHMARKS.md) for recorded commands, byte counts, exit codes and examples, including cases where RTK produced less output.

<p align="center">
  <img src="assets/benchmark-tokens.svg" alt="Estimated output tokens by command for raw output, RTK and Shrink" width="100%" />
</p>

<p align="center">
  <img src="assets/benchmark-speed.svg" alt="Recorded warm-run wall times for RTK and Shrink" width="100%" />
</p>

## Agent setup

```bash
shk init --dry-run  # Preview changes
shk init            # Configure detected agents
shk init --all      # Also install optional CLI hygiene rules
shk init --uninstall
```

Use a per-agent flag to target one integration. The [agent instructions](integrations/SHK.md) and [tool registry](integrations/tools.json) describe which commands to wrap. See [corpus testing](docs/CORPUS_TESTING.md) and [adapter guidelines](AGENTS.md) for contributor guidance.

| Harness | Install | How | Verified On |
|---|---|---|---|
| **Claude Code** | `shk init --claude` | `PreToolUse` hook (`~/.claude/settings.json`) | `v2.1.334` |
| **Codex CLI / Desktop** | `shk init --codex` | `PreToolUse` hook (`~/.codex/hooks.json`) | `v0.153.4` |
| **Google Antigravity** | `shk init --gemini` | `PreToolUse` hook (`~/.gemini/config/hooks.json`) | `v2.43.0` |
| **OpenCode** | `shk init --opencode` | Plugin (`~/.config/opencode/plugins/shk.ts`) | `v2.4.2` |
| **Hermes Agent / Desktop** | `shk init --hermes` + `hermes plugins enable shk` | `pre_tool_call` plugin (`~/.hermes/plugins/shk/`) | `v0.20.2` |
| **Mistral Vibe** | `shk init --vibe` | `pre_tool` hook (`~/.vibe/hooks.toml`) | `v3.2.9` (`3.x+`) |

See the [installation guide](docs/INSTALL.md) for manual setup, other integrations and uninstall instructions.

## License

MIT — Julien Grimal
