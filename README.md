<div align="center">

<img src="assets/logo.svg" alt="Shrink (shk) logo" width="148" />

# Shrink (`shk`)

**Structured CLI output for coding agents.**  
*A Rust CLI that turns build logs and test results into compact JSON.*

[![Version](https://img.shields.io/badge/version-v0.2.0-22D3EE?labelColor=0F172A)](#quick-start)
[![License: MIT](https://img.shields.io/badge/license-MIT-34D399?labelColor=0F172A)](Cargo.toml)
[![Harnesses](https://img.shields.io/badge/harnesses-Claude%20%7C%20Codex%20%7C%20Antigravity%20%7C%20OpenCode%20%7C%20Hermes%20%7C%20Vibe-6366F1?labelColor=0F172A)](#work-in-your-agent)

[How it works](#how-it-works) · [Commands](#what-shrink-supports) · [Install](docs/INSTALL.md) · [Quick start](#quick-start) · [Agents](#work-in-your-agent) · [Benchmarks](docs/BENCHMARKS.md) · [Docs](#documentation)

</div>

---

**One test failed. Does your agent need to read about the other 3,749?**

We added one failing test to Immer’s Vitest suite. The run produced **146,620 tokens** of output. **Shrink (`shk`)** returned the test name, file, line number and assertion message in **70 tokens**.

A clean Xcode build of the Wikipedia iOS `WMFLocalizations` package produced **107,038 tokens**. SHK returned **2** — `OK` and a newline.

Across six public repositories, SHK v0.1.5 reduced the combined output from **270,789 tokens to 260**, a **99.9% reduction**.

<p align="center">
  <img src="assets/benchmark-tokens.svg" alt="Six commands produced 270,789 tokens with the native CLI, 151,005 with RTK 0.48.0 and 260 with SHK 0.1.5" width="100%" />
</p>

[Results by repository](docs/BENCHMARKS.md#public-repository-benchmarks) · [Methodology](docs/benchmarks/v0.1.5/methodology.md) · [Commands and results (CSV)](docs/benchmarks/v0.1.5/results.csv) · [Hook timings](docs/BENCHMARKS.md#hook-overhead)

---

## How It Works

### Semantic extraction, not text compression

SHK identifies the command, runs the underlying tool and extracts the fields that matter for that task. A compiler error points to a file and line. A failed test can include the assertion and the values it compared. A merge conflict lists the affected paths.

**SHK preserves the tool’s exit code.** Your agent can tell whether the command succeeded before it reads the report.

Most checks print `OK` when they finish without errors or warnings. Clean `tsc --noEmit`, `eslint`, `go build` and `cargo fmt --check` runs stay silent. Passing test suites report counts. When a test fails, SHK includes the failure details.

- **Read structured output directly.** SHK requests Cargo’s JSON diagnostics, Git’s porcelain status or Node’s TAP results when available.
- **Parse tool-specific output.** For tools such as `pytest` and `xcodebuild`, SHK extracts test names, source locations and diagnostic messages from the log.
- **Keep the details that explain the failure.** SHK preserves multiline assertion diffs and groups repeated warnings without dropping their locations.

### Catches commands the way agents actually run them

Your agent might switch directories, set an environment variable or use a project’s virtual environment. SHK recognizes the test runner behind each of these commands.

```bash
pytest
.venv/bin/pytest
python3 -m pytest
uv run pytest
CI=1 pytest
cd backend && uv run python -m pytest
```

Six ways to run pytest. **Same structured output.**

The hook leaves pipelines and redirections alone. If you ask for a specific format, such as `cargo check --message-format=json`, you get Cargo’s own output.

✅ **590/590 invocation checks passed**, including cases where the hook should leave the command unchanged. [View the compatibility ledger →](docs/INVOCATIONS.md)

### Example outputs

**Xcode build failure.** The compiler expected an `Int` and got a `String`. SHK turned a 1,795-line build log (269 KB) into **213 bytes** pointing straight to `App/Utilities.swift` at line 53.

```json
{"status":"fail","totals":{"errors":1,"warnings":0,"duration_s":2.5},"errors":[{"file":"App/Utilities.swift","line":53,"msg":"cannot convert return expression of type 'String' to return type 'Int'"}]}
```

**Cargo test failure.** One test failed in a 933-test workspace. SHK reduced 1,642 lines of output (121 KB) to **501 bytes**. This excerpt names the failing test and shows the first hardcoded color it flagged.

```json
{"status":"fail","totals":{"tests":933,"failed":1,"ignored":20,"warnings":74,"duration_s":131.19},"failures":[{"test":"ui::design_system::audit::production_renderers_cannot_introduce_local_color_literals","file":"src/ui/design_system/audit.rs","line":149,"message":"src/ui/architecture/style.rs:525: move this color to assets/ui.theme.json | ..."}]}
```

---

## What Shrink Supports

Prefix any of these commands with `shk`, or [set up your agent](#work-in-your-agent) to do it automatically.

[Supported tools and verified versions](docs/SUPPORTED_TOOLS.md) lists the tested versions, platforms, requirements and limitations for every tool below.

| Ecosystem | Supported commands | Common invocation forms | Output SHK reads |
|---|---|---|---|
| **Rust** | `cargo check\|c`, `cargo build\|b`, `cargo clippy`, `cargo doc`, `cargo test\|t`, `cargo nextest run`, `cargo fmt --check`, `cargo deny check` | `VAR=VAL`, `env`, full paths, `cd <dir> && …`, Cargo global options | `--message-format=json`, `--format json`, `libtest` and nextest summaries (falling back to plain test output with compiler warning counts when JSON escaping would expand a failing `cargo test`), rustfmt diffs |
| **Go** | `go test`, `go build` | `go -C <dir>`, `go test -v`, `go test ./...` | Test and build events from `-json` (Go 1.24+ for builds) |
| **Gradle** | `gradle test`, `./gradlew test` | `clean test`, `--offline`, `--tests` | Fresh root test reports with failure details. Cached tasks and build errors stay native. JSON must save at least 20% in bytes. |
| **Maven** | `mvn test`, `./mvnw test` | `clean test`, `-B`, `-Dtest=…` | Fresh single-module Surefire XML with matching console totals. Keeps warnings and returns native output unless JSON saves at least 20% in bytes. |
| **CMake** | `cmake --build <dir>` | `--target`, `-j`, `--parallel` | Successful Unix Makefiles builds report compile and link counts and target names when JSON saves at least 20% in bytes. Warnings, failures and custom output stay native. |
| **CTest** | `ctest` | `--test-dir`, `--output-on-failure`, `-R`, `-j` | Private JUnit XML with counts and failed test output. JSON must save at least 20% in bytes. |
| **Go lint** | `golangci-lint run` (v2) | `--tests=false`, `--enable`, issue limits | Groups diagnostics and keeps suggested fixes when JSON saves at least 20% in bytes. Otherwise returns native text. |
| **Python** | `pytest`, `ruff check`, `pyright`, `basedpyright` | `uv run`, `uvx`, `python -m`, `python3 -m`, `poetry run`, `pipenv run` | `--tb=short -r fE`, `--output-format=json`, `--outputjson` |
| **Python lint** | `pylint` | `python -m pylint`, `uv run`, `uvx`, `poetry run`, `pipenv run` | Groups JSON2 diagnostics when JSON saves at least 20% in bytes. Keeps the rating line and exit code. Clean checks stay native. |
| **npm** | `npm outdated` | `--omit=dev`, package names | Shares the dependent and location pattern across rows. Keeps every version and the exit code. Tables stay native unless JSON saves at least 20% in bytes. |
| **JS / TS** | `tsc --noEmit`, `biome lint`, `biome check`, `eslint`, `vitest run`, `jest`, `node --test` | `npx`, `npm exec --`, `pnpm exec`, `yarn`, `yarn run`, `bunx` | TypeScript groups repeated errors when JSON saves at least 20% in bytes. Biome diagnostics and patches, JSON for unlimited runs, ESLint JSON, Vitest/Jest JSON, TAP |
| **Xcode / Swift** | `xcodebuild build\|test\|build-for-testing\|test-without-building\|analyze\|archive`, `swift build\|test` | `xcrun`, `env VAR=VAL`, full paths | Swift and Clang diagnostics, XCTest and Swift Testing results. SHK counts a Swift source error once even when the build repeats the failure in a summary. |
| **Docker** | `docker build`, `docker buildx build`, `docker compose build` | `env VAR=VAL`, full paths | BuildKit `--progress=plain` |
| **Terraform / OpenTofu** | `terraform\|tofu validate`, `plan`, `apply -auto-approve` | `-chdir=<dir>`, `env VAR=VAL`, full paths | `-json` reports and event streams |
| **Ansible** | `ansible-playbook` | `uv run [flags]`, `env VAR=VAL`, full paths | `ANSIBLE_STDOUT_CALLBACK=json` |
| **Kubernetes** | `kubectl get`, `kubectl apply`, `kubectl rollout status` | `-n`, `--context`, `--kubeconfig`, `env` | `-o json` for `get`, resource changes for `apply`, rollout status |
| **GitHub CLI** | `gh pr checks`, `gh run view` | `env VAR=VAL`, full paths | `--json <fields>` |
| **Git** | `git status`, `git log`, `git merge` | `git -C <dir>` | Porcelain v2 status, delimited log entries, merge conflicts |

### Why It Doesn't Wrap Everything

A compiler tells you which line failed. A search tool can’t tell you which match matters. **SHK leaves `rg`, `grep`, `git diff` and `git show` untouched**, along with `cat`, `sed`, `ps`, `tail` and `ls`. In one [Git benchmark](docs/BENCHMARKS.md#key-finding-on-git-diff--git-show-dropped), encoding the full diff as JSON increased the estimated token count by 3.1%.

To help your agent request less output up front, use `shk init --all`. It adds [optional guidance](integrations/CLI_HYGIENE.md) on scoping `rg` searches, filtering `ps` output and reading JSON Lines with `jq`. Plain `shk init` installs only the integration and core SHK instructions.

---

## Quick Start

### 1. Install `shk`

```bash
# Install the prebuilt binary on macOS, Linux or Windows (Git Bash)
curl -fsSL https://raw.githubusercontent.com/jeigisolutions/shk/main/install.sh | sh

# Or build from source with Cargo
cargo install --git https://github.com/jeigisolutions/shk.git
```

### 2. Wire Your Coding Agents

```bash
shk init          # Set up SHK for all detected agents
shk init --all    # Also install guidance for commands SHK leaves untouched
```

The installer and `shk init` check that agent login shells can find the installed binary without inheriting your terminal’s custom PATH. Follow any printed PATH warning.

Run `shk init --dry-run` to preview changes. To configure just one agent, choose its [setup command](#work-in-your-agent). To remove the integration, run `shk init --uninstall`.

To update an existing installation later (binary + configured agent instructions):

```bash
shk update            # Download, verify SHA-256, and update to the latest release
shk update --check    # Check if a newer release is available
```

### 3. Or Use Directly as a CLI Wrapper

You can try SHK without configuring an agent. Add `--pretty` before the command to see the full, indented JSON report.

```bash
shk cargo test
shk --pretty cargo clippy
shk uv run pytest
shk xcodebuild -scheme App build
```

---

## Documentation

- [Supported tools](docs/SUPPORTED_TOOLS.md) — verified versions, tested platforms and command limitations.
- [Installation](docs/INSTALL.md) — install the binary, configure an agent or remove an integration.
- [Benchmarks](docs/BENCHMARKS.md) — compare token counts and inspect the commands, revisions and sample outputs.
- [Corpus testing](docs/CORPUS_TESTING.md) — run compatibility checks against installed tools and public repositories.
- [Process listings](docs/PS_HABIT_RULE.md) and [code searches](docs/RG_HABIT_RULE.md) — narrow `ps` and `rg` queries at the source.
- [Release checks](docs/RELEASE.md) — verify current tool versions and replay approved baselines.
- [Contributor guide](AGENTS.md) — decide when to add an adapter and how to verify it.

---

## Work in Your Agent

Once configured, the hook or plugin adds `shk` to matching commands before they run. Your agent can keep calling `cargo test`, `pytest` or `git status` as usual.

| Agent | Setup command | Integration | Verified version |
|---|---|---|---|
| **Claude Code** | `shk init --claude` | `PreToolUse` hook (`~/.claude/settings.json`) | `v2.1.334` |
| **Codex CLI / Desktop** | `shk init --codex` | `PreToolUse` hook (`~/.codex/hooks.json`) | `v0.153.4` |
| **Google Antigravity** | `shk init --gemini` | `PreToolUse` hook (`~/.gemini/config/hooks.json`) | `v2.43.0` |
| **OpenCode** | `shk init --opencode` | Plugin (`~/.config/opencode/plugins/shk.ts`) | `v2.4.2` |
| **Hermes Agent / Desktop** | `shk init --hermes` + `hermes plugins enable shk` | `pre_tool_call` plugin (`~/.hermes/plugins/shk/`) | `v0.20.2` |
| **Mistral Vibe** | `shk init --vibe` | `pre_tool` hook (`~/.vibe/hooks.toml`) | `v3.2.9` (`3.x+`) |

*Using another agent? The [integration registry](integrations/agents.json) shows how to connect `shk hook` to an agent that can rewrite commands before execution.*

## License

MIT — Julien Grimal
