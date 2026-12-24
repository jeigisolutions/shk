<div align="center">

<img src="assets/logo.svg" alt="Shrink (shk) logo" width="148" />

# Shrink (`shk`)

**Semantic CLI output extractor for coding agents.**  
*Transform noisy CLI output into minimal, consumable JSON — never guess, never truncate.*

[![Version](https://img.shields.io/badge/version-v0.1.0-22D3EE?labelColor=0F172A)](#quick-start)
[![License: MIT](https://img.shields.io/badge/license-MIT-34D399?labelColor=0F172A)](Cargo.toml)
[![Harnesses](https://img.shields.io/badge/harnesses-Claude%20%7C%20Codex%20%7C%20Antigravity%20%7C%20OpenCode%20%7C%20Hermes%20%7C%20Vibe-6366F1?labelColor=0F172A)](#work-in-your-agent)

</div>

---

**Stop burning your context window on build noise.**  
Every `cargo test`, `xcodebuild`, `pytest`, or `docker build` dumps thousands of lines of banners, compiler ASCII art, and passing test names straight into your agent's context. **Shrink (`shk`)** collapses them into one minimal JSON line — up to **99.996% smaller** with negligible runtime overhead.

<p align="center">
  <img src="assets/benchmark-tokens.svg" alt="Token Footprint Across Stacks: Raw vs. RTK vs. Shrink (shk)" width="100%" />
</p>

<p align="center">
  <img src="assets/benchmark-speed.svg" alt="Speed and Runtime Overhead: Shrink (shk) vs. RTK" width="100%" />
</p>

*All runs measured live on real repositories (`ceil(chars / 4)` tokens). Full 11-workload ledger in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).*

---

## How It Works

### Semantic extraction, not text compression

Other solutions sit **downstream as text compressors** — filtering, grouping, and truncating human terminal output until the agent wastes a turn bypassing them.

**Shrink (`shk`) is a Semantic Extractor.**

It transforms noisy CLI output into one minimal, consumable JSON schema:

- **Native machine-readable channels where available** — automatically switches tools to `--message-format=json`, `-json`, `-o json`, `--porcelain=v2`, `ANSIBLE_STDOUT_CALLBACK=json`, or TAP.
- **Structured parsing when a tool has none** — extracts clean diagnostics and test failures from `pytest`, `xcodebuild`, `swift`, `tsc`, and `docker build`.
- **Zero arbitrary truncation** — exact exit-code forwarding, with open-ended inspection tools left untouched.

### Catches real-world agent commands

Agents rarely run bare `cargo test` — they emit `env VAR=VAL ...`, full binary paths (`/path/to/cargo`), `cd <dir> && ...`, `uv run`, `npx`, or `git -C <dir>`.

Other wrappers often fail to catch these calls and silently fall back to raw output. Shrink unwraps environment prefixes, execution paths, and runners before matching, so the command is caught reliably every time.

### Example outputs

Failing `xcodebuild` on a Swift macOS app (`1,795 lines / 269 KB` → `1 line / 213 bytes`, **-99.92%**):

```json
{"status":"fail","totals":{"errors":1,"warnings":0,"duration_s":2.5},"errors":[{"file":"App/Utilities.swift","line":53,"msg":"cannot convert return expression of type 'String' to return type 'Int'"}]}
```

Failing `cargo test` on a 933-test Rust workspace (`1,642 lines / 121 KB` → `1 line / 501 bytes`, **-99.6%**):

```json
{"status":"fail","totals":{"tests":933,"failed":1,"ignored":20,"warnings":74,"duration_s":131.19},"failures":[{"test":"ui::design_system::audit::production_renderers_cannot_introduce_local_color_literals","file":"src/ui/design_system/audit.rs","line":149,"message":"src/ui/architecture/style.rs:525: move this color to assets/ui.theme.json | ..."}]}
```

---

## What Shrink Supports

| Ecosystem | Supported Commands | Also Unwraps | Structured Source |
|---|---|---|---|
| **Rust** | `cargo check\|c`, `cargo build\|b`, `cargo clippy`, `cargo doc`, `cargo test\|t`, `cargo nextest run`, `cargo fmt --check`, `cargo deny check` | `env VAR=VAL`, full paths, `cd &&` | `--message-format=json`, `--format json`, `libtest`/nextest, rustfmt diff |
| **Python** | `pytest`, `ruff check`, `pyright`, `basedpyright` | `uv run [flags]`, `python -m`, `python3 -m` | `--tb=short -r fE`, `--output-format=json`, `--outputjson` |
| **JS / TS** | `tsc`, `eslint`, `vitest run`, `jest`, `node --test` | `npx`, `pnpm exec`, `yarn`, `bunx` | `--pretty false`, `--format json`, `--reporter=json`, `--json`, TAP |
| **Xcode / Swift** | `xcodebuild build\|test\|build-for-testing\|test-without-building\|analyze\|archive`, `swift build\|test` | `env VAR=VAL`, full paths | Swift/Clang diagnostics + XCTest / Swift Testing |
| **Docker** | `docker build`, `docker buildx build`, `docker compose build` | `env VAR=VAL`, full paths | BuildKit `--progress=plain` |
| **Terraform / OpenTofu** | `terraform\|tofu validate`, `plan`, `apply -auto-approve` | `-chdir=<dir>`, `env VAR=VAL`, full paths | Native `-json` streaming NDJSON |
| **Ansible** | `ansible-playbook` | `uv run [flags]`, `env VAR=VAL`, full paths | `ANSIBLE_STDOUT_CALLBACK=json` |
| **Kubernetes** | `kubectl get`, `kubectl apply`, `kubectl rollout status` | `-n`, `--context`, `--kubeconfig`, `env` | Native `-o json` + apply/rollout |
| **GitHub CLI** | `gh pr list\|view\|checks`, `gh run list\|view`, `gh issue list\|view` | `env VAR=VAL`, full paths | Native `--json <fields>` |
| **Git** | `git status`, `git log`, `git merge` | `git -C <dir>` | `--porcelain=v2 --branch`, delimited format |

### Why It Doesn't Wrap Everything

`shk` intentionally leaves open-ended inspection commands (`cat`, `sed`, `rg`, `grep`, `ps`, `tail`, `ls`, `git diff`, `git show`) **untouched**. They have no fixed semantic schema — filtering or truncating them risks silently hiding the exact line the agent asked for (and JSON-escaping verbatim diffs actually *adds* `+3.1%` tokens).

For those common high-burn commands, this repository also provides **optional** CLI token hygiene rules in [`integrations/CLI_HYGIENE.md`](integrations/CLI_HYGIENE.md) (e.g., filtering `ps`, scoping `rg`, piping `.jsonl` through `jq -c`). They are not required to use `shk` and are never forced on you — opt in with `shk init --all` if you want them, or stick to `shk init` for hooks and core `SHK.md` only.

---

## Quick Start

### 1. Install `shk`

```bash
# Pre-built binary (macOS, Linux, Windows via Git Bash) — zero dependencies
curl -fsSL https://raw.githubusercontent.com/jeigisolutions/shk/main/install.sh | sh

# Or build from source with Cargo
cargo install --git https://github.com/jeigisolutions/shk.git
```

### 2. Wire Your Coding Agents

```bash
shk init          # Wire hooks + core SHK.md rules (recommended)
shk init --all    # Also include optional CLI_HYGIENE.md rules for untouched tools
```

Auto-detects installed agents (**Claude Code**, **Codex**, **Antigravity**, **OpenCode**, **Hermes**, **Mistral Vibe**). Supports `--dry-run`, `--uninstall`, and per-agent flags — see [`docs/INSTALL.md`](docs/INSTALL.md).

### 3. Or Use Directly as a CLI Wrapper

```bash
shk cargo test
shk --pretty cargo clippy
shk uv run pytest
shk xcodebuild -scheme App build
```

---

## Documentation

- [`docs/INSTALL.md`](docs/INSTALL.md) — automated and manual harness setup.
- [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) — full head-to-head benchmark ledger and sample outputs.
- [`docs/CORPUS_TESTING.md`](docs/CORPUS_TESTING.md) — weekly version-drift and real open-source corpus testing protocol.
- [`docs/PS_HABIT_RULE.md`](docs/PS_HABIT_RULE.md) & [`docs/RG_HABIT_RULE.md`](docs/RG_HABIT_RULE.md) — why open-ended inspection tools belong in habit rules, not lossy filters.
- [`AGENTS.md`](AGENTS.md) — engineering rules for adding new adapters without drifting into lossy heuristics.

---

## Work in Your Agent

With a hook or plugin, `shk init` installs it automatically and extraction runs transparently on every matching command. Running `shk init` with no flags detects every supported harness on your machine and wires them all at once; each command below targets one harness directly.

| Harness | Install | How | Verified On |
|---|---|---|---|
| **Claude Code** | `shk init --claude` | `PreToolUse` hook (`~/.claude/settings.json`) | `v2.1.334` |
| **Codex CLI / Desktop** | `shk init --codex` | `PreToolUse` hook (`~/.codex/hooks.json`) | `v0.153.4` |
| **Google Antigravity** | `shk init --gemini` | `PreToolUse` hook (`~/.gemini/config/hooks.json`) | `v2.43.0` |
| **OpenCode** | `shk init --opencode` | Plugin (`~/.config/opencode/plugins/shk.ts`) | `v2.4.2` |
| **Hermes Agent / Desktop** | `shk init --hermes` + `hermes plugins enable shk` | `pre_tool_call` plugin (`~/.hermes/plugins/shk/`) | `v0.20.2` |
| **Mistral Vibe** | `shk init --vibe` | `pre_tool` hook (`~/.vibe/hooks.toml`) | `v3.2.9` (`3.x+`) |

*Using another harness? Point your agent at [`integrations/agents.json`](integrations/agents.json) and ask it to wire `shk hook` into its own hook config.*

## License

MIT — Julien Grimal
