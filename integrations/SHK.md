# Shrink (`shk`) — Structured CLI Output for Coding Agents

Use `shk` to get compact output on noisy dev commands (works alongside or without `PreToolUse` hooks).

[Supported tools and verified versions](../docs/SUPPORTED_TOOLS.md) lists the release compatibility coverage and command limitations.

## Rule

Prefix **only** supported commands with `shk` (do not wrap `cat`, `sed`, `rg`, `git diff`, `tsc --build`, `gh run list`, etc.):

```bash
shk cargo check | build | clippy | doc | test | nextest run | fmt --check | deny check
shk go test | build
shk gradle test | ./gradlew test
shk mvn test | ./mvnw test
shk cmake --build build -j 3
shk ctest --test-dir build --output-on-failure
shk golangci-lint run
shk git status | log | merge
shk pytest | python -m pytest | uv run pytest
shk ruff check | pyright | basedpyright | pylint
shk npm outdated | npm outdated --omit=dev
shk tsc --noEmit
shk biome lint | check
shk eslint | vitest run | jest | node --test
shk xcodebuild build | test | build-for-testing | analyze | archive
shk swift build | test
shk docker build | buildx build | compose build
shk terraform | tofu validate | plan | apply -auto-approve
shk ansible-playbook | uv run ansible-playbook
shk kubectl get | apply | rollout status
shk gh pr checks | run view
```

- Supports `env VAR=VAL ...`, full binary paths, and `git -C <dir>`.
- The hook resolves bare or quoted `shk` in simple commands, including `env VAR=VAL shk ...`, to its installed path. For compound scripts, use a working PATH or the binary path recorded by `shk init`.
- Keep shell assignments before SHK (`CI=1 shk cargo --offline test`). The hook understands quoted paths, a single leading `cd … &&`, Python and JS runners, and `xcrun`. Pipelines, redirections and explicit Cargo message formats stay native.
- `tsc --noEmit` stays silent on success. SHK groups repeated errors when the JSON saves at least 20% in bytes. Otherwise it preserves native output.
- Clean `cargo fmt --check`, `go build` and `eslint` runs are silent. Check their exit code. Most other clean diagnostic commands print `OK`. Warnings, failures and test totals usually use JSON. Use `--pretty` for JSON on clean checks too.
- For `golangci-lint run` and `pylint`, clean and short reports stay native. In grouped JSON, read each issue using `cols`. Locations start with the zero-based index into `files`, line and column, followed by any range or suggested fixes. Pylint includes end line and end column when available and preserves the rating in `rating`.
- Go diagnostics omit the leading `./` or `.\` from relative paths. Parent directories and absolute paths are preserved.
- Maven and Gradle read fresh test XML from the default directories. Read `failures[].message` and `detail` together. Cached tasks, unrelated build failures and ambiguous reports stay native.
- For `npm outdated`, read `rows` using the `columns` array. Replace `{package}` in the shared `location` with the package name. Exit 1 can mean updates are available. An empty successful report stays silent.
- CMake reports compile and link counts separately from completed targets. An up-to-date build can list targets with zero compile and link steps.
- CTest uses a private JUnit report. Read the failed test’s full output in `failures[].output`. Unknown or short results stay native.
- Passing tests report `passed` and any other nonzero counts. Failing `cargo test` runs fall back to plain test output with any compiler warning count when JSON escaping would expand the output. Use `--pretty` for `totals` and duration.
- Read `git log` and Ruff rows using `cols`. Top-level `author`, `date` or `file` applies to every row.
- For `gh run view`, check the run state and job groups. Jobs with failed steps include `name` and `failed_steps`.
- For ESLint, read every location in each error or warning group. Groups share a rule and message. Use the exit code to detect warning limits.
- For Jest and Vitest, read `expected` and `actual` when present. The `message` retains multiline comparisons and application frames.
- For pytest, read `assertion` and `message` together. Do not assign expected and actual values from operand order. Default counts are at the root on success and failure. Use `file` when present, otherwise read the path from the test ID.
- For raw logs or a native benchmark baseline, run the underlying command outside the agent hook.
