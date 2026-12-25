# AGENTS.md — Extending Shrink (`shk`)

## Core Principle: Semantic Extraction Only

**Shrink** (`shk`) exists to extract **structured, decision-relevant facts** from noisy dev tools — **not** to be a generic terminal compressor.

**Never fall into the text-compressor trap:**
- Do **not** build heuristic text-filtering or line-truncating wrappers over arbitrary human terminal output just to save characters.
- Do **not** arbitrarily truncate output (diffs, logs, search matches, command lines) where the agent might need the missing data and be forced to bypass `shk`.
- Do **not** build lossy heuristic filters for open-ended inspection tools (`ps`, `rg`, `cat`, `sed`, `tail`, `git diff`, `git show`). If a tool has no fixed semantic contract, `shk` cannot know what the agent is looking for — hiding or truncating it creates silent false negatives.

## Gate Before Adding a New Adapter

Before implementing any new tool adapter:
1. **Verify there is a fixed semantic contract**: pass/fail status, compiler/type/lint diagnostics (`code`, `file`, `line`, `msg`), test failure records (`test`, `file`, `line`, `assertion`, `actual`, `expected`), or structured repo state (`git status`, `git log`, `git merge`).
2. **Prefer native structured output at the source**: `--message-format=json`, `--output-format=json`, `--outputjson`, `--porcelain=v2`, `--reporter=json`, `--json`, TAP, etc.
3. **Live-verify pass AND fail against the real binary (never ship fixture-only)**:
   - Run `shk` live on both a passing and a failing invocation of the actual tool (e.g. a real OSS repo or minimal repro in `/tmp`) and record it in local `LIVE_VERIFICATION.md` (gitignored).
   - Benchmark live (`raw` vs `shk`) on a real repo:
   - If JSON string-escaping (`\"`, `\n`) makes output larger or barely smaller (as proved on `git diff` / `git show`), **drop the adapter** and record the finding in `docs/BENCHMARKS.md`.
   - If the token burn comes from an agent habit rather than tool noise (as proved on `ps`, `rg`, `tail`), add a concise habit rule to `integrations/SHK.md` and document it in `docs/` instead of wrapping the command.

## Engineering Rules for Adapters & Hooks

- **Zero silent bypasses / zero missed invocations**: always handle `env VAR=VAL ...` prefixes, full binary paths (`/path/to/tool`), and common runners (`uv run`, `python -m`, `npx`, `pnpm exec`, `yarn`, `bunx`, `git -C`).
- **Always preserve intent and exit codes**:
  - Forward the wrapped command's exact exit code.
  - Pass through `--help`, `--version`, watch/interactive modes (`--watch`, bare `vitest`), pipes/redirects, and invocations that already request a machine-readable format (`--json`, `--porcelain`, `--outputjson`, `--format`).
  - Never report `"status":"pass"` or empty errors when the underlying command exits non-zero.
- **Stay minimal**: keep dependencies tiny (`serde`, `serde_json`), omit empty/zero optional JSON fields, and group repetitive warnings by `(code, msg)` with count + sample locations while keeping errors explicit.

## Release protocol

Before tagging, follow [the release checks](docs/RELEASE.md). Register new tools in `tests/compat/release_tools.json` and add live scenarios in `tests/compat/release_cases.json`. Review the portable snapshots for every lane. Keep raw captures and host information out of Git and release assets.

## Verification & Release Checklist

After any change:
```bash
cargo test
cargo clippy -- -D warnings
cargo install --path . --force
```
Keep `README.md`, `integrations/SHK.md`, and `docs/BENCHMARKS.md` updated in the same commit.
