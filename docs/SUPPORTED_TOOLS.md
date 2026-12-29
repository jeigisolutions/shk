# Supported tools and verified versions

SHK v0.2.0 supports the commands below. Prefix a command with `shk`, or [configure your coding agent](../README.md#work-in-your-agent) to do it automatically.

The verified versions come from the reviewed [Linux](../tests/compat/baselines/linux/snapshot.json), [macOS](../tests/compat/baselines/macos/snapshot.json) and [Windows](../tests/compat/baselines/windows/snapshot.json) release snapshots. Each row identifies the platform on which that version was exercised. A verified version is an exact test point. Minimum requirements are stated separately where established.

- [Languages, compilers and build tools](#languages-compilers-and-build-tools)
- [Test runners, linters and type checkers](#test-runners-linters-and-type-checkers)
- [Containers and infrastructure](#containers-and-infrastructure)
- [Git and GitHub](#git-and-github)
- [Invocation forms and output](#invocation-forms-and-output)
- [Verification scope](#verification-scope)

## Languages, compilers and build tools

| Tool | Supported commands | Verified version | Tested platform | Requirements and limitations |
|---|---|---|---|---|
| Rust toolchain | `cargo check`, `cargo build`, `cargo clippy`, `cargo doc`, `cargo test`, `cargo fmt --check` | 1.101.0 | Linux | Includes Cargo, rustc, Clippy and rustfmt from this toolchain. Compiler diagnostics use JSON. Tests and formatting use their native reports; failing `cargo test` runs fall back to plain test output with any compiler warning count when JSON would grow. Aliases `c`, `b` and `t` are recognized. |
| Go | `go test`, `go build` | 1.27.5 | Linux, Windows | Build JSON requires Go 1.24+. Test events use `go test -json`. Supports `go -C`, verbose tests and package patterns. |
| Maven | `mvn test`, `./mvnw test` | 3.10.3 | Linux | Fresh single-module Surefire XML in `target/surefire-reports`, with matching console totals. Warnings are preserved. Multi-module, ambiguous or stale results stay native. [1] |
| Gradle | `gradle test`, `./gradlew test` | 9.9.4 | Linux | Fresh root test reports in `build/test-results/test`. Cached tasks, unrelated build failures and ambiguous reports stay native. [1] |
| Java runtime | Runtime for Maven and Gradle tests | Temurin 21.0.13.1 | Linux | The JDK used by the release fixtures. SHK wraps Maven and Gradle test commands. Direct `java` and `javac` commands have no adapter. |
| CMake | `cmake --build <dir>` | 4.5.2 | Linux | Summarizes successful Unix Makefiles builds. Counts compile and link steps separately from completed targets. Warnings, failures and custom output stay native. [1] |
| Xcode | `xcodebuild build`, `test`, `build-for-testing`, `test-without-building`, `analyze`, `archive` | 27.3 (build 27C47) | macOS | Extracts Swift and Clang diagnostics, XCTest and Swift Testing results. Release fixtures exercise build and test with signing disabled. Requires an installed Xcode toolchain. |
| Swift | `swift build`, `swift test` | 6.4.4 | macOS | Build diagnostics and XCTest / Swift Testing summaries. The release fixtures use a dependency-free Swift package. |
| npm | `npm outdated` | 12.2.3 | Linux | Retains every reported package version and exit code. Exit 1 can mean updates are available. Empty successful output stays silent. [1] |

## Test runners, linters and type checkers

| Tool | Supported commands | Verified version | Tested platform | Requirements and limitations |
|---|---|---|---|---|
| cargo-nextest | `cargo nextest run` | 0.9.154 | Linux | Nextest summaries and test failures. Install the plugin separately from the Rust toolchain. |
| cargo-deny | `cargo deny check` | 0.22.3 | Linux | Reads JSON diagnostics. Install the plugin separately from the Rust toolchain. |
| CTest | `ctest` | 4.5.2 | Linux | Reads a private JUnit report. Supports `--test-dir`, `--output-on-failure`, `-R` and `-j`. Failed tests retain their full report output. Unknown and short results stay native. [1] |
| golangci-lint | `golangci-lint run` | 2.16.0 | Linux | Requires the v2 CLI. Grouped JSON retains issue locations and suggested fixes. Clean and short reports stay native. [1] |
| pytest | `pytest` | 9.2.0 | Linux | Parses short tracebacks and failure summaries. Read `assertion` and `message` together. Python runner forms are listed below. |
| Ruff | `ruff check` | 0.17.8 | Linux | Reads JSON diagnostics. Shared row fields are described by `cols`. Other Ruff subcommands stay native. |
| Pyright | `pyright` | 1.1.414 | Linux | Reads `--outputjson` diagnostics. Watch mode stays native. |
| basedpyright | `basedpyright` | 1.40.3 | Linux | Reads `--outputjson` diagnostics. Watch mode stays native. |
| Pylint | `pylint` | 4.2.1 | Linux | Reads JSON2 diagnostics. Retains ranges, rating and exit code. Clean and short reports stay native. [1] |
| TypeScript | `tsc --noEmit` | 7.1.2 | Linux | Groups repeated diagnostics. Clean checks stay silent. `tsc --build` and watch mode stay native. [1] |
| Biome | `biome lint`, `biome check` | 2.6.12 | Linux | Handles diagnostics and formatting patches. Uses JSON for unlimited runs and preserves explicit diagnostic limits. |
| ESLint | `eslint` | 10.17.0 | Linux | Reads JSON and retains all reported locations. Clean checks stay silent. Exit codes retain warning-limit failures. |
| Vitest | `vitest run` | 5.1.2 | Linux | Reads JSON. Preserves multiline assertion messages and application frames. Bare `vitest` and watch mode stay native. |
| Jest | `jest` | 30.5.2 | Linux | Reads JSON. Preserves multiline assertion messages and application frames. Watch mode stays native. |
| Node.js | `node --test` | 26.15.1 | Linux | Reads TAP test results. Other Node commands stay native. |

## Containers and infrastructure

| Tool | Supported commands | Verified version | Tested platform | Requirements and limitations |
|---|---|---|---|---|
| Docker CLI | `docker build` | 29.10.2 | Linux | Reads BuildKit plain progress. Release checks use the runner's Docker daemon. The version here identifies the CLI. |
| Docker Buildx | `docker buildx build` | 0.39.1 | Linux | Requires the Buildx plugin. Reads BuildKit plain progress. |
| Docker Compose | `docker compose build` | 5.8.1 | Linux | Requires the Compose plugin. Reads build progress. Other Compose subcommands stay native. |
| Terraform | `terraform validate`, `plan`, `apply -auto-approve` | 1.17.3 | Linux | Reads JSON validation and event streams. Supports `-chdir`. Interactive apply stays native. Release fixtures use local built-in resources. |
| OpenTofu | `tofu validate`, `plan`, `apply -auto-approve` | 1.13.14 | Linux | Reads JSON validation and event streams. Supports `-chdir`. Interactive apply stays native. Release fixtures use local built-in resources. |
| Ansible | `ansible-playbook` | Ansible 15.1.0 / ansible-core 2.22.1 | Linux | Uses the JSON stdout callback. An explicitly configured callback stays native, as do listing, syntax-check and step modes. |
| Kubernetes CLI | `kubectl get`, `apply`, `rollout status` | 1.38.0 | Linux | Reads JSON for `get`, resource changes for `apply` and rollout status. Watch and explicit output modes stay native. This is the client version. The gate uses loopback API fixtures. |

## Git and GitHub

| Tool | Supported commands | Verified version | Tested platform | Requirements and limitations |
|---|---|---|---|---|
| Git | `git status`, `git log`, `git merge` | 2.98.0 | Linux | Uses porcelain v2 status, delimited log entries and merge conflict reports. Supports `git -C <dir>`. `git diff` and `git show` stay native. |
| GitHub CLI | `gh pr checks`, `gh run view` | 2.108.0 | Linux | Reads explicit JSON fields and retains failed step names. `gh run list`, PR and issue bodies, logs and interactive modes stay native. The gate uses the real client against loopback API fixtures. |

## Invocation forms and output

SHK recognizes environment prefixes, full executable paths and common runners. The [invocation ledger](INVOCATIONS.md) records exact combinations and passthrough cases.

| Context | Recognized forms |
|---|---|
| Shell and paths | `VAR=VAL`, `env VAR=VAL`, absolute executable paths, quoted paths and a single leading `cd <dir> &&` |
| Python | `uv run`, `uvx`, `python -m`, `python3 -m`, `poetry run`, `pipenv run` |
| JavaScript / TypeScript | `npx`, `npm exec --`, `pnpm exec`, `yarn`, `yarn run`, `bunx` |
| Java builds | `./mvnw test`, `./gradlew test` |
| Apple toolchains | `xcrun swift`, `xcrun xcodebuild` |
| Repository and package selection | `git -C <dir>`, `go -C <dir>`, Cargo global options |

**[1] Output size.** These adapters emit their compact report only when it saves at least 20% in bytes. Otherwise they preserve native output. This decision happens after extraction.

SHK preserves command exit codes. Clean `cargo fmt --check`, `go build`, `eslint` and `tsc --noEmit` runs stay silent. Most other clean diagnostic commands print `OK`. Tests, warnings and failures generally use JSON. Use `--pretty` for expanded JSON where supported.

The hook leaves pipelines, redirects, help, version queries and explicit output formats alone where listed in the invocation ledger. Watch and interactive modes are handled by each adapter's recognition rules.

Open-ended inspection commands remain native, including `rg`, `grep`, `git diff`, `git show`, `cat`, `sed`, `ps`, `tail` and `ls`. [CLI guidance](../integrations/CLI_HYGIENE.md) helps agents scope these commands at the source.

## Verification scope

These tables cover every CLI adapter in the [tool registry](../integrations/tools.json), including separately versioned plugins and the runtime dependencies recorded in the release snapshots.

| Release lane | Environment | Coverage |
|---|---|---|
| Linux | Ubuntu 24.04 | The tools marked Linux above, with Python 3.13.11 for the Python fixtures. |
| macOS | Xcode 27 runner | Xcode and Swift build and test fixtures. |
| Windows | Windows Server 2025 runner | Go test, compiler and standard library fixtures. |

The [scenario definitions](../tests/compat/release_cases.json) show the passing and failing invocations exercised by the gate. Tested platforms describe that evidence. The [installation page](INSTALL.md) lists available SHK binaries.

The [release checks](RELEASE.md) compare the candidate against the previous and current locked tool sets. Each release tag preserves its reviewed snapshots. The [local compatibility ledger](../tests/compat/ledger.json) records earlier installed-tool checks with dates and may contain different versions.

For agent hook and plugin versions, see [Work in Your Agent](../README.md#work-in-your-agent). The CLI release snapshots above cover wrapped tools.

When preparing a release, update this page from the reviewed snapshots together with any changes to commands, requirements and test coverage.
