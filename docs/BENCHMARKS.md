# Shrink (`shk`) Benchmark Ledger

[Supported tools and verified versions](SUPPORTED_TOOLS.md) lists the release compatibility coverage and command limitations.

## Public repository benchmarks

On 26 December 2026, SHK v0.1.5 reduced the combined output of six commands from **270,789 tokens to 260** (99.9%). RTK 0.48.0 returned **151,005 tokens**. All three variants returned the same exit code for each command.

We counted stdout followed by stderr, including trailing newlines, with `tiktoken` 0.14.0 and `o200k_base`.

[View the chart](../assets/benchmark-tokens.svg) · [Methodology and setup](benchmarks/v0.1.5/methodology.md) · [Commands and results (CSV)](benchmarks/v0.1.5/results.csv)

| Repository | Workload | Native tokens | RTK tokens | SHK tokens | Exit |
|---|---|---:|---:|---:|---:|
| [Wikipedia iOS](https://github.com/wikimedia/wikipedia-ios/tree/d66122b86613ad694b1f0677ce4885c323b5efef/WMFLocalizations) | Clean simulator build of WMFLocalizations | 107,038 | 2,899 | **2** | 0 |
| [Immer](https://github.com/immerjs/immer/tree/06364d1444eb72619418154391762dc589c65890) | Vitest, 3,750 tests with one injected failure | 146,620 | 146,619 | **70** | 1 |
| [ripgrep](https://github.com/BurntSushi/ripgrep/tree/af60c2de9d85e7f3d81c78601669468cf02dabab) | Workspace tests, 1,154 passed and 3 ignored | 14,568 | 21 | **10** | 0 |
| [HTTPX](https://github.com/encode/httpx/tree/e347fb5e93b91f7cf63a575f595f33db8d90fe20) | pytest, 1,416 passed, 1 failed and 1 skipped | 1,359 | 1,358 | **106** | 1 |
| [Cargo](https://github.com/rust-lang/cargo/pull/17971) | 30 passing PR checks | 1,063 | 22 | **9** | 0 |
| [fd](https://github.com/sharkdp/fd/tree/d5e53849ce96ee1dd8a9a8daa50942bc820d7811) | Type mismatch in `src/main.rs` | 141 | 86 | **63** | 101 |
| **Combined** | **Six commands** | **270,789** | **151,005** | **260** | — |

### Workloads

The [workload instructions](benchmarks/v0.1.5/methodology.md#workloads) link to each source revision and explain how to prepare the clean build, warm the Rust caches and reproduce the failures. The [CSV](benchmarks/v0.1.5/results.csv) includes the complete command for every row.

### Hook overhead

Each measurement includes starting the release binary, sending the hook payload over stdin and reading its reply. The harness timed 101 separate `shk hook` processes per input with a monotonic clock. The commands in the payloads were never executed.

| Command in payload | Hook decision | Median | 95th percentile |
|---|---|---:|---:|
| `cargo test` | Rewrite | 1.88 ms | 2.02 ms |
| `git diff` | Leave unchanged | 1.85 ms | 1.97 ms |

The [invocation ledger](INVOCATIONS.md) records 443 rewrites and 147 passthroughs across the [test matrix](../tests/compat/invocations.json). Run `cargo test invocation_compatibility_matrix` to verify the command text and check that rewritten commands are never wrapped twice.

The [onboarding regression test](../tests/install_path_cli.rs) checks clean login-shell PATH resolution and binary identity. `cargo test resolves_shk_after_env_and_shell_quoting` checks already-prefixed commands and preserves explicit paths, pipes and redirections. These are correctness checks, separate from the hook timings above.

## Additional adapter benchmarks

Counts use `o200k_base` on stdout followed by stderr, including trailing newlines, from local macOS runs on 25 December 2026. RTK 0.48.0 and TRS 0.12.2 ran with default output. All four exit codes matched.

### Go

Go 1.25.6 ran the standard library’s `encoding/json` package with a warm cache. Both test commands reported 580 passing tests and subtests. The last four rows use isolated Go modules. The subtest failed along with its parent. The build fixtures returned a string from one or eight functions declared to return an integer.

| Workload | Native | RTK | TRS | SHK | Exit |
|---|---:|---:|---:|---:|---:|
| `go test encoding/json` | 9 | 11 | 8 | 5 | 0 |
| `go test -v encoding/json` | 15,074 | 11 | 50 | 5 | 0 |
| `go build encoding/json` | 0 | 1 | 0 | 0 | 0 |
| `go test -v`, failing subtest | 117 | 83 | 106 | 69 | 1 |
| `go build`, type error | 32 | 35 | 57 | 48 | 1 |
| `go test`, compile failure | 42 | 71 | 84 | 52 | 1 |
| `go build`, eight identical type errors | 214 | 214 | 57 | 76 | 1 |

A clean build stays silent. The single compiler error costs extra tokens for the package, file, line, column and message fields. Repeated errors share the message and retain every position.

### golangci-lint

On [chi v5.5.0](https://github.com/go-chi/chi/tree/v5.5.0), golangci-lint 2.16.0 and Go 1.27.5 produced the following `o200k_base` counts. Each comparison uses the text and JSON from a single lint run. SHK preserves issue limits, source positions and suggested fixes.

| `golangci-lint run` on `./...` | Issues | Native | SHK |
|---|---:|---:|---:|
| `--enable-only=govet` | 0 | 3 | 3 |
| `--enable-only=errcheck --max-issues-per-linter=1` | 1 | 52 | 52 |
| `--tests=false` | 18 | 696 | 696 |
| Default | 37 | 1,608 | 1,120 |
| `--enable=gocritic,revive,goconst,gocyclo` | 130 | 6,461 | 3,578 |
| Same linters with `--max-issues-per-linter=0 --max-same-issues=0` | 513 | 24,168 | 6,703 |

The first three runs kept native output. SHK requires a 20% byte reduction after serialization, including the final newline. The selected findings can vary between capped runs.

### Pylint

Pylint 4.2.1 checked [HTTPX](https://github.com/encode/httpx/tree/e347fb5e93b91f7cf63a575f595f33db8d90fe20) with Python 3.13.11. The counts use `o200k_base` on native output and SHK output from the same run. SHK preserves each rule ID, symbol, category, message and reported location, including multiline duplicate-code reports.

| Command | Findings | Native | SHK | Exit |
|---|---:|---:|---:|---:|
| `pylint -E httpx/_urls.py` | 0 | 0 | 0 | 0 |
| `pylint -E httpx` | 1 | 45 | 45 | 2 |
| `pylint --disable=all --enable=W httpx` | 51 | 1,718 | 1,421 | 4 |
| `pylint httpx` | 343 | 11,451 | 7,794 | 30 |

The warnings-only run went from 6,035 to 4,304 bytes. The 20% threshold measures serialized bytes, so token savings can differ. The full run kept the rating, comparison with the previous run and failure threshold.

### Swift build diagnostics

The [compatibility fixture](../tests/compat/release_cases.json) assigns a string to an integer in `Price.swift`. Swift 6.2.3 reported the type error and a failed module step. SHK now counts one error and keeps the file, line and compiler message. The normalized result fell from 75 to 55 `o200k_base` tokens with the duration set to zero.

### Biome

Biome 2.6.12 checked a clean file containing `export const answer = 42;` and 17 files in [Immer](https://github.com/immerjs/immer/tree/06364d1444eb72619418154391762dc589c65890/src). Each run used `RAYON_NUM_THREADS=1` to stabilize diagnostic order.

| Workload | Native | RTK | TRS | SHK | Exit |
|---|---:|---:|---:|---:|---:|
| `biome lint answer.js`, clean | 15 | 16 | 15 | 2 | 0 |
| `biome check answer.js`, clean | 15 | 16 | 15 | 2 | 0 |
| `biome lint src` | 4,926 | 4,927 | 4,972 | 878 | 1 |
| `biome check src` | 10,504 | 10,505 | 10,549 | 8,241 | 1 |
| `biome lint --max-diagnostics=none src` | 80,652 | 80,653 | 80,704 | 8,351 | 1 |
| `biome check --max-diagnostics=none src` | 118,006 | 118,007 | 118,057 | 48,451 | 1 |

By default, Biome displayed 20 diagnostics per command. SHK kept each rule and location, with `unreported` counts of 340 for lint and 370 for check. Explicit numeric limits pass through unchanged. With `--max-diagnostics=none`, SHK used Biome’s JSON reporter for all 360 lint and 390 check diagnostics. The check results also include the displayed formatting and import patches (8 by default, 30 with no limit).

### TypeScript

TypeScript 5.9.3 checked the original clean and failing audit cases, a nested invoice type mismatch and eight repeated assignments. TypeScript 5.0.2 checked the same [Immer revision](https://github.com/immerjs/immer/tree/06364d1444eb72619418154391762dc589c65890) with `@types/node@24.3.1`. Its native output matched the earlier capture exactly. All 42 errors came from dependency declarations.

| Workload | Native | RTK | TRS | SHK | Exit |
|---|---:|---:|---:|---:|---:|
| `tsc --noEmit`, clean | 0 | 7 | 0 | 0 | 0 |
| `tsc --noEmit`, one error | 27 | 38 | 84 | 27 | 2 |
| `tsc --noEmit`, nested type mismatch | 63 | 74 | 84 | 63 | 2 |
| `tsc --noEmit`, eight identical errors | 216 | 251 | 154 | 68 | 2 |
| `tsc --noEmit`, Immer | 1,637 | 1,710 | 716 | 726 | 2 |

SHK kept the first three outputs byte for byte. It grouped the 42 Immer errors into eight distinct code and message pairs across 18 files. Expanding the grouped results reproduced every code, message, file, line and column in both workloads. The adapter requires at least 20% savings in serialized bytes before switching to JSON. Token counts include log file paths.

## Historical measurements

These are live measurements from December 2026. Head-to-head rows run the same task and command flags on the same repository in raw, RTK and `shk` modes. Some tables report only raw and `shk` runs. Bytes and elapsed times are measured. Token counts are estimates using `ceil(characters / 4)`. Cold and warm builds can produce different amounts of output and take different amounts of time.

The recorded outputs below predate the change to retain full extracted values, warning groups and locations. Current reports can be larger. In particular, pytest now preserves the rendered comparison in `message` instead of assigning `actual` and `expected` by position. The original measurements and examples are preserved here for comparison.

`tsc` passes through unchanged. ESLint groups matching errors and warnings separately and retains file, line and column when available.

Clean `cargo fmt --check` and `eslint` runs exit 0 silently. Other clean diagnostics return `OK` (3 bytes including the newline). Successful test runs return `passed` and nonzero counts. Git log shares repeated dates, Ruff uses rows with line and column, and GitHub workflow runs group jobs by state. Jest and Vitest failures omit known runner frames and report simple labeled comparisons once.

---

## 1. Rust (`cargo`) — Multi-Crate Workspace (933 tests, ~2,256 warnings, 1 failing test)

Date: **2026-12-20**  
Rust toolchain: `cargo 1.93.1`  
Comparison: RTK vs `shk` (release build)

### Head-to-Head Results

| Command | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|---:|
| `cargo check --offline` | raw | 0 | 15,792 | 476,382 | 119,096 | — | 16,564ms *(cold)* |
| `cargo check --offline` | RTK | 0 | 13,646 | 473,353 | 118,339 | -0.6% | 732ms |
| `cargo check --offline` | **shk** | 0 | **1** | **3,790** | **948** | **-99.2%** | **367ms** |
| `env RUST_LOG=info /.../cargo check --offline` | RTK | 0 | 13,646 | 473,353 | 118,339 | -0.6% *(pass-through fallback)* | — |
| `env RUST_LOG=info /.../cargo check --offline` | **shk** | 0 | **1** | **3,790** | **948** | **-99.2%** | **367ms** |
| `cargo clippy --offline` | raw | 0 | 17,912 | 568,388 | 142,095 | — | 14,432ms *(cold)* |
| `cargo clippy --offline` | RTK | 0 | 104 | 3,573 | 883 | -99.4% | 467ms |
| `cargo clippy --offline` | **shk** | 0 | **1** | **3,804** | **951** | **-99.3%** | **431ms** |
| `cargo test --offline` | raw | 101 | 1,642 | 121,304 | 30,326 | — | 146,099ms |
| `cargo test --offline` | RTK | 101 | 11 | 752 | 188 | -99.4% | 146,323ms |
| `cargo test --offline` | **shk** | 101 | **1** | **501** | **126** | **-99.6%** | **131,190ms** |

### Exact Sample Outputs

**`shk cargo test --offline` on a 933-test Rust workspace (501 bytes / ~126 tokens, down from 1,642 lines / 121 KB):**
```json
{"status":"fail","totals":{"tests":933,"failed":1,"ignored":20,"warnings":74,"duration_s":131.19},"failures":[{"test":"ui::design_system::audit::production_renderers_cannot_introduce_local_color_literals","file":"src/ui/design_system/audit.rs","line":149,"message":"src/ui/architecture/style.rs:525: move this color to assets/ui.theme.json | src/ui/architecture/style.rs:568: move this color to assets/ui.theme.json | src/ui/architecture/dashboard.rs:2064: move this color to assets/ui.theme.json"}]}
```

**`shk cargo test` on `shk` itself (all passing, 56 bytes / ~14 tokens):**
```json
{"status":"pass","totals":{"tests":8,"duration_s":0.08}}
```

**`shk --pretty cargo test` on a minimal `assert_eq!` failure (exit code `101`):**
```json
{
  "status": "fail",
  "totals": {
    "tests": 2,
    "failed": 1,
    "duration_s": 0.51
  },
  "failures": [
    {
      "test": "tests::test_b",
      "file": "src/lib.rs",
      "line": 10,
      "assertion": "assertion `left == right` failed",
      "actual": "\"List emptied\"",
      "expected": "\"DUXList emptied\""
    }
  ]
}
```

When a failing `cargo test` assertion contains heavily quoted payloads where JSON escaping would expand the report (for example, 1,000 quoted strings plus one compiler warning: 18,223 bytes as JSON), compact `shk cargo test` falls back to the 16,462-byte plain `libtest` output with `warning: 1 compiler warning` appended and exit code `101` preserved (`--pretty` still returns structured JSON).

---

## 2. Git (`status`, `log`, `diff`, `show`) — Multi-Crate Rust Workspace

Date: **2026-12-20**

| Command | Mode | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|
| `git status` *(dirty, 52 lines)* | raw | 52 | 2,051 | 513 | — | 139ms |
| `git status` | RTK | 38 | 1,407 | 352 | -31.4% | 76ms |
| `git status` | **shk** | 1 | 1,476 | **369** | **-28.1%** | 326ms |
| `git log -n 15` | raw | 93 | 3,372 | 843 | — | 8ms |
| `git log -n 15` | RTK | 16 | 1,718 | 430 | -49.0% | 13ms |
| `git log -n 15` | **shk** *(columnar + hoisted author)* | 1 | **1,493** | **374** | **-55.6%** | **10ms** |
| `git diff HEAD~1..HEAD` *(4,037 lines)* | raw | 4,037 | 186,298 | 46,561 | — | 14ms |
| `git diff HEAD~1..HEAD` | RTK *(truncates at ~560 lines)* | 561 | 22,403 | 5,601 | -88.0% *(lossy)* | 24ms |
| `git diff HEAD~1..HEAD` | shk *(JSON-escaped hunks)* | 1 | 192,052 | 47,999 | **+3.1% (regression!)** | **13ms** |
| `git show HEAD` *(4,043 lines)* | raw | 4,043 | 186,528 | 46,618 | — | 10ms |
| `git show HEAD` | RTK *(truncates at ~560 lines)* | 560 | 22,522 | 5,631 | -87.9% *(lossy)* | 37ms |
| `git show HEAD` | shk *(JSON-escaped hunks)* | 1 | 192,228 | 48,043 | **+3.1% (regression!)** | **12ms** |

### Key Finding on `git diff` / `git show` (Dropped)
- **JSON escaping expands large code/diff blobs**: embedding 4,000 lines of source code inside JSON strings escapes every `"` → `\"` and newline → `\n`, adding ~3% overhead compared to raw unified diff.
- **Decision**: `git diff` and `git show` were intentionally removed from `shk`. There is nothing semantic to extract from a verbatim code diff; `shk` keeps `git status`, `git log`, and `git merge` only.

---

## 3. Python (`pytest` / `uv run pytest`)

Date: **2026-12-20**  
Runtime: `Python 3.14.2`, `pytest 9.2.0` via `uv run --with pytest pytest`

| Command | Mode | Exit | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|
| `uv run --with pytest pytest` *(20 pass)* | raw | 0 | 363 | 91 | — | 586ms |
| `uv run --with pytest pytest` *(20 pass)* | RTK | 0 | 363 | 91 | 0.0% *(missed `uv run`)* | 472ms |
| `uv run --with pytest pytest` *(20 pass)* | **shk** | 0 | **58** | **15** | **-83.5%** | **430ms** |
| `uv run --with pytest pytest` *(1/2 fail)* | raw | 1 | 932 | 233 | — | 440ms |
| `uv run --with pytest pytest` *(1/2 fail)* | RTK | 1 | 932 | 233 | 0.0% *(missed `uv run`)* | 455ms |
| `uv run --with pytest pytest` *(1/2 fail)* | **shk** | 1 | **256** | **64** | **-72.5%** | **452ms** |
| `.venv/bin/pytest` *(2,025 tests, 1 fail)* | raw | 1 | 18,663 | 4,666 | — | 91,434ms |
| `.venv/bin/pytest` *(2,025 tests, 1 fail)* | RTK | 1 | 18,663 | 4,666 | 0.0% *(missed full path)* | 89,761ms |
| `.venv/bin/pytest` *(2,025 tests, 1 fail)* | **shk** | 1 | **468** | **117** | **-97.5%** *(40× smaller)* | 90,385ms |

**Compact pytest failure** · `test_roles.py::test_price` with pytest 9.2.0, exit 1, 162 bytes including the final newline.

```json
{"tests":1,"failed":1,"failures":[{"test":"test_roles.py::test_price","line":6,"assertion":"assert expected_price == actual_price","message":"assert 42 == 41"}]}
```

**Outputs from the recorded runs above**
```json
{"status":"pass","totals":{"tests":20,"duration_s":0.01}}
```
```json
{"status":"fail","totals":{"tests":2,"failed":1,"duration_s":0.01},"failures":[{"test":"test_x.py::test_b","file":"test_x.py","line":5,"assertion":"assert \"List emptied\" == \"DUXList emptied\"","actual":"'List emptied'","expected":"'DUXList emptied'"}]}
```

---

## 4. Xcode (`xcodebuild`) — Native Swift macOS App & Ionic/Capacitor iOS App

Date: **2026-12-20**  
Toolchain: `Xcode 26.2` (`Build 17C52`)

| Project | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|---:|
| Ionic/Capacitor iOS app *(CocoaPods)* | raw | 0 | 6,048 | 1,613,754 | 403,425 | — | 42,655ms *(cold)* |
| Ionic/Capacitor iOS app | RTK | 0 | 63 | 5,765 | 1,428 | -99.6% | 1,749ms |
| Ionic/Capacitor iOS app | **shk** | 0 | **1** | **70** | **18** | **-99.996%** *(79× smaller)* | **1,709ms** |
| Native Swift macOS app | raw | 0 | 2,616 | 331,293 | 82,824 | — | 18,750ms *(cold)* |
| Native Swift macOS app | RTK | 0 | 28 | 3,154 | 789 | -99.0% | 1,422ms |
| Native Swift macOS app | **shk** | 0 | **1** | **71** | **18** | **-99.98%** *(44× smaller)* | **1,284ms** |
| Native Swift macOS app *(failing compile)* | raw | 65 | 1,795 | 269,118 | 67,280 | — | 10,309ms *(cold)* |
| Native Swift macOS app *(failing compile)* | RTK | 65 | 71 | 23,096 | 5,774 | -91.4% | 4,220ms |
| Native Swift macOS app *(failing compile)* | **shk** | 65 | **1** | **213** | **54** | **-99.92%** *(107× smaller)* | **2,508ms** |
| Swift package *(failing XCTest, 1/2)* | raw | 65 | 369 | 52,305 | 13,076 | — | 21,709ms *(cold)* |
| Swift package *(failing XCTest, 1/2)* | RTK | 65 | 52 | 3,474 | 868 | -93.4% | 11,092ms |
| Swift package *(failing XCTest, 1/2)* | **shk** | 65 | **1** | **350** | **88** | **-99.3%** *(10× smaller)* | **10,449ms** |

**Exact `shk xcodebuild` outputs:**
- Pass (70 bytes / 18 tokens):
```json
{"status":"pass","totals":{"errors":0,"warnings":0,"duration_s":1.28}}
```
- Failing compile on native Swift macOS app (213 bytes / 54 tokens):
```json
{"status":"fail","totals":{"errors":1,"warnings":0,"duration_s":2.5},"errors":[{"file":"App/Utilities.swift","line":53,"msg":"cannot convert return expression of type 'String' to return type 'Int'"}]}
```
- Failing XCTest (350 bytes / 88 tokens):
```json
{"status":"fail","totals":{"tests":2,"failed":1,"duration_s":10.44},"failures":[{"test":"-[DemoTests.DemoTests testFail]","file":"/tmp/shk-xcode-fail/Tests/DemoTests/DemoTests.swift","line":10,"actual":"\"List emptied\"","expected":"\"DUXList emptied\"","message":"XCTAssertEqual failed: (\"List emptied\") is not equal to (\"DUXList emptied\")"}]}
```


---

## 5. Terraform / OpenTofu (`validate`, `plan`, `apply -auto-approve`)

Date: **2026-12-23**  
Toolchain: `OpenTofu v1.13.13` (18-resource local `terraform_data` topology)

| Command | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|---:|
| `tofu plan` *(0 changes)* | raw | 0 | 21 | 1,998 | 500 | — | 36ms |
| `tofu plan` *(0 changes)* | **shk** | 0 | **1** | **78** | **20** | **-96.0%** | 38ms |
| `tofu plan` *(+18 resources)* | raw | 0 | 285 | 11,895 | 2,936 | — | 44ms |
| `tofu plan` *(+18 resources)* | **shk** | 0 | **1** | **1,200** | **300** | **-89.8%** | 45ms |
| `tofu apply -auto-approve` *(+18)* | raw | 0 | 319 | 14,704 | 3,676 | — | 50ms |
| `tofu apply -auto-approve` *(+18)* | **shk** | 0 | **1** | **1,992** | **498** | **-86.5%** | **49ms** |
| `tofu validate` *(fail, HCL error)* | raw | 1 | 9 | 450 | 108 | — | 23ms |
| `tofu validate` *(fail, HCL error)* | **shk** | 1 | **1** | **260** | **65** | **-39.8%** | 25ms |

---

## 6. Ansible (`ansible-playbook`)

Date: **2026-12-23**  
Toolchain: `ansible-core 2.21.2` (`localhost` local connection)

| Command | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|---:|
| 17-task playbook *(pass)* | raw | 0 | 78 | 2,804 | 701 | — | 4,465ms |
| 17-task playbook *(pass)* | **shk** | 0 | **1** | **77** | **20** | **-97.2%** | 6,177ms |
| 5-task playbook *(fail, `assert`)* | raw | 2 | 38 | 1,406 | 352 | — | 2,532ms |
| 5-task playbook *(fail, `assert`)* | **shk** | 2 | **1** | **195** | **49** | **-86.1%** | **1,417ms** |

---

## 7. GitHub CLI (`gh`)

SHK wraps `gh pr checks` and `gh run view`. Workflow lists, pull request lists and views, and issue lists and views pass through unchanged.

Date: **2026-12-23**  
Toolchain: `gh v2.101.0` (live read-only queries against `rust-lang/cargo` and `cli/cli`)

| Command | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw | Wall Time |
|---|---|---:|---:|---:|---:|---:|---:|
| `gh pr checks 17971 -R rust-lang/cargo` | raw | 0 | 30 | 3,246 | 812 | — | 1,539ms |
| `gh pr checks 17971 -R rust-lang/cargo` | **shk** | 0 | **1** | **25** | **7** | **-99.1%** | **1,313ms** |
| `gh issue view 17972 -R rust-lang/cargo` | raw | 0 | 161 | 6,279 | 1,543 | — | 1,228ms |
| `gh issue view 17972 -R rust-lang/cargo` | **shk** | 0 | **1** | **179** | **45** | **-97.1%** | **718ms** |
| `gh pr view 17971 -R rust-lang/cargo` | raw | 0 | 34 | 1,500 | 374 | — | 1,464ms |
| `gh pr view 17971 -R rust-lang/cargo` | **shk** | 0 | **1** | **195** | **49** | **-86.9%** | **787ms** |
| `gh run view 51371992518 -R cli/cli` | raw | 0 | 9 | 295 | 73 | — | 2,619ms |
| `gh run view 51371992518 -R cli/cli` | **shk** | 0 | **1** | **159** | **40** | **-45.2%** | **1,437ms** |
| `gh run list -R cli/cli -L 10` | raw | 0 | 10 | 1,420 | 355 | — | 1,331ms |
| `gh run list -R cli/cli -L 10` | **shk** | 0 | **1** | **1,039** | **260** | **-26.8%** | **1,062ms** |

---

## 8. Docker (`docker build`) & Kubernetes (`kubectl`)

Date: **2026-12-23**  
Toolchain: Colima Docker + `kubectl v1.35.0` against live `k3s v1.33.4+k3s1`

| Command | Mode | Exit | Lines | Bytes | ~Tokens | Savings vs Raw |
|---|---|---:|---:|---:|---:|---:|
| `docker build --no-cache` *(pass)* | raw | 0 | 40 | 1,713 | 429 | — |
| `docker build --no-cache` *(pass)* | **shk** | 0 | **1** | **67** | **17** | **-96.0%** |
| `docker build --no-cache` *(fail)* | raw | 1 | 33 | 1,191 | 298 | — |
| `docker build --no-cache` *(fail)* | **shk** | 1 | **1** | **148** | **37** | **-87.6%** |
| `kubectl get pods -A` | raw `-o json` | 0 | 868 | 36,901 | 9,226 | — |
| `kubectl get pods -A` | **shk** | 0 | **1** | **333** | **84** | **-99.1%** *(vs `-o json`)* |
| `kubectl apply -f manifest.yaml` *(unchanged)* | raw | 0 | 3 | 92 | 23 | — |
| `kubectl apply -f manifest.yaml` *(unchanged)* | **shk** | 0 | **1** | **32** | **8** | **-65.2%** |
| `kubectl rollout status deploy/shk-demo` | raw | 0 | 2 | 140 | 35 | — |
| `kubectl rollout status deploy/shk-demo` | **shk** | 0 | **1** | **96** | **24** | **-31.4%** |

### CTest

[fmt 11.2.0](https://github.com/fmtlib/fmt/tree/11.2.0) ran with CTest 4.2.3 and `ctest --test-dir build --output-on-failure`. Counts use `o200k_base` on stdout and stderr including newlines.

| Run | Native | SHK | Exit |
|---|---:|---:|---:|
| 21 tests passed | 708 | 5 | 0 |
| One failing test | 1,204 | 535 | 8 |

Changing the expected 42 to 41 in `test/args-test.cc:19` broke `args_test.basic`. SHK kept the full failed test output from CTest’s JUnit report and the original stderr. Explicit reports, verbose runs and incomplete results stay native.

### Maven

[JSON-java 20250517](https://github.com/stleary/JSON-java/tree/20250517) ran with Maven 3.9.16, Temurin 17.0.21.1 and `mvn -o -B test` after warming the dependency cache. Counts use `o200k_base` on stdout and stderr including newlines.

| Run | Native | SHK | Exit |
|---|---:|---:|---:|
| 712 passed, 2 skipped | 2,300 | 335 | 0 |
| 711 passed, 1 failed, 2 skipped | 2,756 | 458 | 1 |
| Compilation failed before tests | 1,365 | 1,365 | 1 |

Changing the expected cookie position from 25 to 24 triggered a JUnit comparison failure. SHK returned the comparison and application frame, grouped eight plugin compatibility warnings and retained stderr. Returning a StringBuilder in place of a String in `Cookie.java` then failed compilation. SHK ignored the previous XML and kept the compiler diagnostic.

### Gradle

[JSON-java 20250517](https://github.com/stleary/JSON-java/tree/20250517) ran with Gradle 8.14.4 and Temurin 17.0.21.1. The test runs used `gradle --offline --console=plain clean test`. The compiler failure used `test` without `clean` to leave the previous report on disk. Counts use `o200k_base` on stdout and stderr including newlines.

| Run | Native | SHK | Exit |
|---|---:|---:|---:|
| 712 passed, 2 skipped | 202 | 44 | 0 |
| 711 passed, 1 failed, 2 skipped | 321 | 161 | 1 |
| Compilation failed before tests | 344 | 344 | 1 |

The same cookie assertion failed as in Maven. Gradle’s console gave the exception and source line. The XML supplied the comparison. SHK kept the deprecation warning and the report locations. The release fixture also passed on Gradle 9.9.4 with both successful and failing tests.

### CMake

[fmt 11.2.0](https://github.com/fmtlib/fmt/tree/11.2.0) ran with CMake 4.2.3 and Unix Makefiles. Both runs used `cmake --build build -j 3` after configuring with `-DFMT_TEST=ON -DFMT_DOC=OFF`. Counts use `o200k_base` on stdout followed by stderr, including newlines.

| Run | Native | SHK | Exit |
|---|---:|---:|---:|
| Full build, 50 objects and 25 links | 1,826 | 102 | 0 |
| Up to date, no compilation or linking | 266 | 102 | 0 |
| Compiler error in the fmt target | 197 | 197 | 2 |

SHK kept all 25 target names on both successful runs. Changing `std::locale` to `std::locael` in `include/fmt/format-inl.h` and building with `--target fmt` reproduced the compiler error. Both streams matched byte for byte.

### npm outdated

[Axios 1.8.4](https://github.com/axios/axios/tree/v1.8.4) ran in `axios-1.8.4` with npm 11.12.1 and Node 26.0.0 after `npm ci --no-audit --no-fund --ignore-scripts`. Counts use `o200k_base` on stdout followed by stderr, including newlines, on 26 December 2026.

| Run | Native | SHK | Exit |
|---|---:|---:|---:|
| `npm outdated`, 42 packages | 1,697 | 1,000 | 1 |
| `npm outdated --omit=dev`, 3 packages | 133 | 102 | 1 |
| Empty dependency list | 0 | 0 | 0 |
| Unreachable registry, production dependencies | 300 | 300 | 1 |

Expanding the shared `dependent` and `node_modules/{package}` location restored all six columns in every row, including packages where Current and Wanted matched but Latest differed. A project with no dependencies stayed silent. With retries and log files disabled, a refused registry connection returned the original diagnostic byte for byte.
