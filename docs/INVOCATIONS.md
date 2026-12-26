# Invocation compatibility ledger

**590 of 590 hook decisions matched the expected behavior.** Each case checks whether SHK should wrap a command or leave it unchanged. Both outcomes count as a pass when they match the expectation.

## How to read the ledger

- **Wrap** means the hook inserts `shk` while preserving the original arguments, quoting and shell assignments. The observed command shows the executable as `shk` for readability.
- **Keep** means the hook leaves the original command unchanged. Examples include pipelines, explicitly requested formats and commands already wrapped by SHK.

The [test matrix](../tests/compat/invocations.json) combines 57 commands with five prefixes, then adds runner, insertion and passthrough cases. Each command is sent to `shk hook` as input. The check compares the exact rewrite and verifies that a second pass leaves it alone.

Run `cargo test invocation_compatibility_matrix` to repeat these checks. For live tool execution, see the [release checks](RELEASE.md).

## Results by ecosystem

| Ecosystem | Passed |
|---|---:|
| [CMake](#cmake) | 18/18 |
| [npm](#npm) | 19/19 |
| [Gradle](#gradle) | 19/19 |
| [Maven](#maven) | 16/16 |
| [CTest](#ctest) | 15/15 |
| [Python](#python) | 109/109 |
| [Go](#go) | 34/34 |
| [Rust](#rust) | 93/93 |
| [JavaScript and TypeScript](#javascript-and-typescript) | 110/110 |
| [Xcode and Swift](#xcode-and-swift) | 47/47 |
| [GitHub CLI](#github-cli) | 11/11 |
| [Git](#git) | 25/25 |
| [Docker](#docker) | 15/15 |
| [Terraform and OpenTofu](#terraform-and-opentofu) | 32/32 |
| [Kubernetes](#kubernetes) | 18/18 |
| [Ansible](#ansible) | 9/9 |
| **Total** | **590/590** |

## CMake

| Invocation | Expected | Observed |
|---|---|---|
| `cmake --build build` | Wrap | `shk cmake --build build` |
| `env CI=1 cmake --build build` | Wrap | `shk env CI=1 cmake --build build` |
| `/opt/bin/cmake --build build` | Wrap | `shk /opt/bin/cmake --build build` |
| `cd app && cmake --build build` | Wrap | `cd app && shk cmake --build build` |
| `cd app && env A=1 B=2 /opt/bin/cmake --build build` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cmake --build build` |
| `cmake --build "build dir" -j 3` | Wrap | `shk cmake --build "build dir" -j 3` |
| `cmake --build . --target app --parallel 4` | Wrap | `shk cmake --build . --target app --parallel 4` |
| `cmake --build build -j4` | Wrap | `shk cmake --build build -j4` |
| `cmake --build build --config Release` | Wrap | `shk cmake --build build --config Release` |
| `cmake -S . -B build` | Keep | `cmake -S . -B build` |
| `cmake --build build -v` | Keep | `cmake --build build -v` |
| `cmake --build build --verbose` | Keep | `cmake --build build --verbose` |
| `cmake --build build -- -n` | Keep | `cmake --build build -- -n` |
| `cmake --build build --target help --verbose` | Keep | `cmake --build build --target help --verbose` |
| `cmake --build --help` | Keep | `cmake --build --help` |
| `cmake --build build --version` | Keep | `cmake --build build --version` |
| `cmake --build build --preset release` | Keep | `cmake --build build --preset release` |
| `cmake --build build --target --help` | Keep | `cmake --build build --target --help` |

## npm

| Invocation | Expected | Observed |
|---|---|---|
| `npm outdated` | Wrap | `shk npm outdated` |
| `env CI=1 npm outdated` | Wrap | `shk env CI=1 npm outdated` |
| `/opt/bin/npm outdated` | Wrap | `shk /opt/bin/npm outdated` |
| `cd app && npm outdated` | Wrap | `cd app && shk npm outdated` |
| `cd app && env A=1 B=2 /opt/bin/npm outdated` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/npm outdated` |
| `npm outdated --omit=dev` | Wrap | `shk npm outdated --omit=dev` |
| `npm outdated --omit dev` | Wrap | `shk npm outdated --omit dev` |
| `npm outdated @scope/pkg lodash` | Wrap | `shk npm outdated @scope/pkg lodash` |
| `npm outdated --omit=optional` | Wrap | `shk npm outdated --omit=optional` |
| `npm outdated --json` | Keep | `npm outdated --json` |
| `npm outdated --long` | Keep | `npm outdated --long` |
| `npm outdated -p` | Keep | `npm outdated -p` |
| `npm outdated --workspace app` | Keep | `npm outdated --workspace app` |
| `npm outdated --help` | Keep | `npm outdated --help` |
| `npm outdated --version` | Keep | `npm outdated --version` |
| `npm outdated --global` | Keep | `npm outdated --global` |
| `npm outdated --all` | Keep | `npm outdated --all` |
| `npm audit` | Keep | `npm audit` |
| `npm update` | Keep | `npm update` |

## CTest

| Invocation | Expected | Observed |
|---|---|---|
| `ctest` | Wrap | `shk ctest` |
| `env CI=1 ctest` | Wrap | `shk env CI=1 ctest` |
| `/opt/bin/ctest` | Wrap | `shk /opt/bin/ctest` |
| `cd app && ctest` | Wrap | `cd app && shk ctest` |
| `cd app && env A=1 B=2 /opt/bin/ctest` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/ctest` |
| `ctest --test-dir build --output-on-failure` | Wrap | `shk ctest --test-dir build --output-on-failure` |
| `ctest -j4 -R unit` | Wrap | `shk ctest -j4 -R unit` |
| `ctest -C Release` | Wrap | `shk ctest -C Release` |
| `ctest -N` | Keep | `ctest -N` |
| `ctest -V` | Keep | `ctest -V` |
| `ctest --show-only=json-v1` | Keep | `ctest --show-only=json-v1` |
| `ctest --output-junit report.xml` | Keep | `ctest --output-junit report.xml` |
| `ctest --help` | Keep | `ctest --help` |
| `ctest -S script.cmake` | Keep | `ctest -S script.cmake` |
| `ctest --version` | Keep | `ctest --version` |

## Maven

| Invocation | Expected | Observed |
|---|---|---|
| `mvn test` | Wrap | `shk mvn test` |
| `env CI=1 mvn test` | Wrap | `shk env CI=1 mvn test` |
| `/opt/bin/mvn test` | Wrap | `shk /opt/bin/mvn test` |
| `cd app && mvn test` | Wrap | `cd app && shk mvn test` |
| `cd app && env A=1 B=2 /opt/bin/mvn test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/mvn test` |
| `mvn -o -B test` | Wrap | `shk mvn -o -B test` |
| `./mvnw clean test` | Wrap | `shk ./mvnw clean test` |
| `mvn -Dtest=PriceTest test` | Wrap | `shk mvn -Dtest=PriceTest test` |
| `./mvnw -ntp test` | Wrap | `shk ./mvnw -ntp test` |
| `mvn -q test` | Keep | `mvn -q test` |
| `mvn verify` | Keep | `mvn verify` |
| `mvn -DskipTests test` | Keep | `mvn -DskipTests test` |
| `./mvnw --version` | Keep | `./mvnw --version` |
| `mvn -pl module test` | Keep | `mvn -pl module test` |
| `mvn test package` | Keep | `mvn test package` |
| `mvn test -X` | Keep | `mvn test -X` |

## Gradle

| Invocation | Expected | Observed |
|---|---|---|
| `gradle test` | Wrap | `shk gradle test` |
| `env CI=1 gradle test` | Wrap | `shk env CI=1 gradle test` |
| `/opt/bin/gradle test` | Wrap | `shk /opt/bin/gradle test` |
| `cd app && gradle test` | Wrap | `cd app && shk gradle test` |
| `cd app && env A=1 B=2 /opt/bin/gradle test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/gradle test` |
| `./gradlew test` | Wrap | `shk ./gradlew test` |
| `./gradlew --offline clean test` | Wrap | `shk ./gradlew --offline clean test` |
| `gradle --console=plain test` | Wrap | `shk gradle --console=plain test` |
| `gradle test --tests 'PriceTest.*'` | Wrap | `shk gradle test --tests 'PriceTest.*'` |
| `./gradlew :test` | Wrap | `shk ./gradlew :test` |
| `gradle tasks` | Keep | `gradle tasks` |
| `gradle --version` | Keep | `gradle --version` |
| `gradle test --continuous` | Keep | `gradle test --continuous` |
| `gradle :app:test` | Keep | `gradle :app:test` |
| `./gradlew build` | Keep | `./gradlew build` |
| `./gradlew test --scan` | Keep | `./gradlew test --scan` |
| `gradle test --info` | Keep | `gradle test --info` |
| `gradle test --dry-run` | Keep | `gradle test --dry-run` |
| `gradle test --console=rich` | Keep | `gradle test --console=rich` |

## Python

| Invocation | Expected | Observed |
|---|---|---|
| `pytest` | Wrap | `shk pytest` |
| `ruff check` | Wrap | `shk ruff check` |
| `pyright` | Wrap | `shk pyright` |
| `basedpyright` | Wrap | `shk basedpyright` |
| `env CI=1 pytest` | Wrap | `shk env CI=1 pytest` |
| `env CI=1 ruff check` | Wrap | `shk env CI=1 ruff check` |
| `env CI=1 pyright` | Wrap | `shk env CI=1 pyright` |
| `env CI=1 basedpyright` | Wrap | `shk env CI=1 basedpyright` |
| `/opt/bin/pytest` | Wrap | `shk /opt/bin/pytest` |
| `/opt/bin/ruff check` | Wrap | `shk /opt/bin/ruff check` |
| `/opt/bin/pyright` | Wrap | `shk /opt/bin/pyright` |
| `/opt/bin/basedpyright` | Wrap | `shk /opt/bin/basedpyright` |
| `cd app && pytest` | Wrap | `cd app && shk pytest` |
| `cd app && ruff check` | Wrap | `cd app && shk ruff check` |
| `cd app && pyright` | Wrap | `cd app && shk pyright` |
| `cd app && basedpyright` | Wrap | `cd app && shk basedpyright` |
| `cd app && env A=1 B=2 /opt/bin/pytest` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/pytest` |
| `cd app && env A=1 B=2 /opt/bin/ruff check` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/ruff check` |
| `cd app && env A=1 B=2 /opt/bin/pyright` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/pyright` |
| `cd app && env A=1 B=2 /opt/bin/basedpyright` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/basedpyright` |
| `uv run pytest` | Wrap | `shk uv run pytest` |
| `uv run --with pytest pytest` | Wrap | `shk uv run --with pytest pytest` |
| `uv run --no-project --python 3.12 -- pytest` | Wrap | `shk uv run --no-project --python 3.12 -- pytest` |
| `uv run python -m pytest` | Wrap | `shk uv run python -m pytest` |
| `python -m pytest` | Wrap | `shk python -m pytest` |
| `python3 -m pytest` | Wrap | `shk python3 -m pytest` |
| `/path/.venv/bin/python3.12 -m pytest` | Wrap | `shk /path/.venv/bin/python3.12 -m pytest` |
| `uv run ruff check` | Wrap | `shk uv run ruff check` |
| `uv run --with pytest ruff check` | Wrap | `shk uv run --with pytest ruff check` |
| `uv run --no-project --python 3.12 -- ruff check` | Wrap | `shk uv run --no-project --python 3.12 -- ruff check` |
| `uv run python -m ruff check` | Wrap | `shk uv run python -m ruff check` |
| `python -m ruff check` | Wrap | `shk python -m ruff check` |
| `python3 -m ruff check` | Wrap | `shk python3 -m ruff check` |
| `/path/.venv/bin/python3.12 -m ruff check` | Wrap | `shk /path/.venv/bin/python3.12 -m ruff check` |
| `uv run pyright` | Wrap | `shk uv run pyright` |
| `uv run --with pytest pyright` | Wrap | `shk uv run --with pytest pyright` |
| `uv run --no-project --python 3.12 -- pyright` | Wrap | `shk uv run --no-project --python 3.12 -- pyright` |
| `uv run python -m pyright` | Wrap | `shk uv run python -m pyright` |
| `python -m pyright` | Wrap | `shk python -m pyright` |
| `python3 -m pyright` | Wrap | `shk python3 -m pyright` |
| `/path/.venv/bin/python3.12 -m pyright` | Wrap | `shk /path/.venv/bin/python3.12 -m pyright` |
| `uv run basedpyright` | Wrap | `shk uv run basedpyright` |
| `uv run --with pytest basedpyright` | Wrap | `shk uv run --with pytest basedpyright` |
| `uv run --no-project --python 3.12 -- basedpyright` | Wrap | `shk uv run --no-project --python 3.12 -- basedpyright` |
| `uv run python -m basedpyright` | Wrap | `shk uv run python -m basedpyright` |
| `python -m basedpyright` | Wrap | `shk python -m basedpyright` |
| `python3 -m basedpyright` | Wrap | `shk python3 -m basedpyright` |
| `/path/.venv/bin/python3.12 -m basedpyright` | Wrap | `shk /path/.venv/bin/python3.12 -m basedpyright` |
| `uv run --project "my repo" pytest` | Wrap | `shk uv run --project "my repo" pytest` |
| `uv --directory app run pytest` | Wrap | `shk uv --directory app run pytest` |
| `uv run --no-group dev pytest` | Wrap | `shk uv run --no-group dev pytest` |
| `uv run --with-editable . pytest` | Wrap | `shk uv run --with-editable . pytest` |
| `uv run --frozen pytest` | Wrap | `shk uv run --frozen pytest` |
| `uv run -- pytest` | Wrap | `shk uv run -- pytest` |
| `uv run python -X dev -m pytest` | Wrap | `shk uv run python -X dev -m pytest` |
| `python3 -B -m pytest` | Wrap | `shk python3 -B -m pytest` |
| `pytest -k "foo or bar"` | Wrap | `shk pytest -k "foo or bar"` |
| `pytest -k "x > y"` | Wrap | `shk pytest -k "x > y"` |
| `poetry run pytest` | Wrap | `shk poetry run pytest` |
| `uvx pytest` | Wrap | `shk uvx pytest` |
| `pipenv run pytest` | Wrap | `shk pipenv run pytest` |
| `pytest -k "x && y"` | Wrap | `shk pytest -k "x && y"` |
| `uv run --with pytest pytest -q` | Wrap | `shk uv run --with pytest pytest -q` |
| `.venv/bin/pytest` | Wrap | `shk .venv/bin/pytest` |
| `python -m pytest -q` | Wrap | `shk python -m pytest -q` |
| `env CI=1 .venv/bin/pytest` | Wrap | `shk env CI=1 .venv/bin/pytest` |
| `cd backend && uv run pytest` | Wrap | `cd backend && shk uv run pytest` |
| `uv run --with-editable . --group dev python -X dev -m pytest` | Wrap | `shk uv run --with-editable . --group dev python -X dev -m pytest` |
| `CI=1 pytest` | Wrap | `CI=1 shk pytest` |
| `cd backend && CI=1 uv run python -m pytest` | Wrap | `cd backend && CI=1 shk uv run python -m pytest` |
| `shk pytest` | Keep | Unchanged |
| `pytest --collect-only` | Keep | Unchanged |
| `pytest $(echo foo)` | Keep | Unchanged |
| `pytest "unclosed` | Keep | Unchanged |
| ``pytest `find .``` | Keep | Unchanged |
| `pytest # --help` | Keep | Unchanged |
| `env FOO=1 shk pytest` | Keep | Unchanged |
| `CI=1 shk pytest` | Keep | Unchanged |
| `python -c "print(1)" -m pytest` | Keep | Unchanged |
| `uv run --script pytest` | Keep | Unchanged |
| `uv run --no-group pytest echo hello` | Keep | Unchanged |
| `pytest && cargo check` | Keep | Unchanged |
| `cd app && pytest \| head` | Keep | Unchanged |
| `.venv/bin/pytest --help` | Keep | Unchanged |
| `uv run --with-editable` | Keep | Unchanged |
| `uv run -m pytest` | Keep | Unchanged |
| `pylint src` | Wrap | `shk pylint src` |
| `env CI=1 pylint src` | Wrap | `shk env CI=1 pylint src` |
| `/opt/bin/pylint src` | Wrap | `shk /opt/bin/pylint src` |
| `cd app && pylint src` | Wrap | `cd app && shk pylint src` |
| `cd app && env A=1 B=2 /opt/bin/pylint src` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/pylint src` |
| `uv run pylint src` | Wrap | `shk uv run pylint src` |
| `uv run --with pylint pylint src` | Wrap | `shk uv run --with pylint pylint src` |
| `uv run python -m pylint src` | Wrap | `shk uv run python -m pylint src` |
| `python -m pylint src` | Wrap | `shk python -m pylint src` |
| `python3 -m pylint src` | Wrap | `shk python3 -m pylint src` |
| `/path/.venv/bin/python3.12 -m pylint src` | Wrap | `shk /path/.venv/bin/python3.12 -m pylint src` |
| `poetry run pylint app` | Wrap | `shk poetry run pylint app` |
| `pipenv run pylint src` | Wrap | `shk pipenv run pylint src` |
| `uvx pylint src` | Wrap | `shk uvx pylint src` |
| `pylint -E src` | Wrap | `shk pylint -E src` |
| `pylint -f json src` | Keep | Unchanged |
| `pylint --output-format=json2 src` | Keep | Unchanged |
| `uv run pylint -o lint.txt src` | Keep | Unchanged |
| `python -m pylint --help` | Keep | Unchanged |
| `pylint --version` | Keep | Unchanged |
| `pylint --reports=y src` | Keep | Unchanged |
| `pylint --from-stdin a.py` | Keep | Unchanged |
| `pylint --list-msgs` | Keep | Unchanged |

## Go

| Invocation | Expected | Observed |
|---|---|---|
| `go test ./...` | Wrap | `shk go test ./...` |
| `go build ./...` | Wrap | `shk go build ./...` |
| `env CI=1 go test ./...` | Wrap | `shk env CI=1 go test ./...` |
| `env CI=1 go build ./...` | Wrap | `shk env CI=1 go build ./...` |
| `/opt/bin/go test ./...` | Wrap | `shk /opt/bin/go test ./...` |
| `/opt/bin/go build ./...` | Wrap | `shk /opt/bin/go build ./...` |
| `cd app && go test ./...` | Wrap | `cd app && shk go test ./...` |
| `cd app && go build ./...` | Wrap | `cd app && shk go build ./...` |
| `cd app && env A=1 B=2 /opt/bin/go test ./...` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/go test ./...` |
| `cd app && env A=1 B=2 /opt/bin/go build ./...` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/go build ./...` |
| `go -C api test -v ./...` | Wrap | `shk go -C api test -v ./...` |
| `go test -C src -run TestPrice` | Wrap | `shk go test -C src -run TestPrice` |
| `go -C=api build .` | Wrap | `shk go -C=api build .` |
| `go test -json ./...` | Keep | Unchanged |
| `go build -json` | Keep | Unchanged |
| `go test -list .` | Keep | Unchanged |
| `go test -bench .` | Keep | Unchanged |
| `go test -cover` | Keep | Unchanged |
| `go test -c` | Keep | Unchanged |
| `go test -args -debug` | Keep | Unchanged |
| `go build -n` | Keep | Unchanged |
| `go test -help` | Keep | Unchanged |
| `go run .` | Keep | Unchanged |
| `golangci-lint run ./...` | Wrap | `shk golangci-lint run ./...` |
| `env CI=1 golangci-lint run ./...` | Wrap | `shk env CI=1 golangci-lint run ./...` |
| `/opt/bin/golangci-lint run ./...` | Wrap | `shk /opt/bin/golangci-lint run ./...` |
| `cd app && golangci-lint run ./...` | Wrap | `cd app && shk golangci-lint run ./...` |
| `cd app && env A=1 B=2 /opt/bin/golangci-lint run ./...` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/golangci-lint run ./...` |
| `golangci-lint run --tests=false ./...` | Wrap | `shk golangci-lint run --tests=false ./...` |
| `golangci-lint version` | Keep | Unchanged |
| `golangci-lint run --output.json.path=stdout ./...` | Keep | Unchanged |
| `golangci-lint run --fix` | Keep | Unchanged |
| `golangci-lint run --help` | Keep | Unchanged |
| `golangci-lint run --out-format=json` | Keep | Unchanged |

## Rust

| Invocation | Expected | Observed |
|---|---|---|
| `cargo check` | Wrap | `shk cargo check` |
| `cargo c` | Wrap | `shk cargo c` |
| `cargo clippy` | Wrap | `shk cargo clippy` |
| `cargo build` | Wrap | `shk cargo build` |
| `cargo b` | Wrap | `shk cargo b` |
| `cargo doc` | Wrap | `shk cargo doc` |
| `cargo test` | Wrap | `shk cargo test` |
| `cargo t` | Wrap | `shk cargo t` |
| `cargo fmt --check` | Wrap | `shk cargo fmt --check` |
| `cargo nextest run` | Wrap | `shk cargo nextest run` |
| `cargo deny check` | Wrap | `shk cargo deny check` |
| `env CI=1 cargo check` | Wrap | `shk env CI=1 cargo check` |
| `env CI=1 cargo c` | Wrap | `shk env CI=1 cargo c` |
| `env CI=1 cargo clippy` | Wrap | `shk env CI=1 cargo clippy` |
| `env CI=1 cargo build` | Wrap | `shk env CI=1 cargo build` |
| `env CI=1 cargo b` | Wrap | `shk env CI=1 cargo b` |
| `env CI=1 cargo doc` | Wrap | `shk env CI=1 cargo doc` |
| `env CI=1 cargo test` | Wrap | `shk env CI=1 cargo test` |
| `env CI=1 cargo t` | Wrap | `shk env CI=1 cargo t` |
| `env CI=1 cargo fmt --check` | Wrap | `shk env CI=1 cargo fmt --check` |
| `env CI=1 cargo nextest run` | Wrap | `shk env CI=1 cargo nextest run` |
| `env CI=1 cargo deny check` | Wrap | `shk env CI=1 cargo deny check` |
| `/opt/bin/cargo check` | Wrap | `shk /opt/bin/cargo check` |
| `/opt/bin/cargo c` | Wrap | `shk /opt/bin/cargo c` |
| `/opt/bin/cargo clippy` | Wrap | `shk /opt/bin/cargo clippy` |
| `/opt/bin/cargo build` | Wrap | `shk /opt/bin/cargo build` |
| `/opt/bin/cargo b` | Wrap | `shk /opt/bin/cargo b` |
| `/opt/bin/cargo doc` | Wrap | `shk /opt/bin/cargo doc` |
| `/opt/bin/cargo test` | Wrap | `shk /opt/bin/cargo test` |
| `/opt/bin/cargo t` | Wrap | `shk /opt/bin/cargo t` |
| `/opt/bin/cargo fmt --check` | Wrap | `shk /opt/bin/cargo fmt --check` |
| `/opt/bin/cargo nextest run` | Wrap | `shk /opt/bin/cargo nextest run` |
| `/opt/bin/cargo deny check` | Wrap | `shk /opt/bin/cargo deny check` |
| `cd app && cargo check` | Wrap | `cd app && shk cargo check` |
| `cd app && cargo c` | Wrap | `cd app && shk cargo c` |
| `cd app && cargo clippy` | Wrap | `cd app && shk cargo clippy` |
| `cd app && cargo build` | Wrap | `cd app && shk cargo build` |
| `cd app && cargo b` | Wrap | `cd app && shk cargo b` |
| `cd app && cargo doc` | Wrap | `cd app && shk cargo doc` |
| `cd app && cargo test` | Wrap | `cd app && shk cargo test` |
| `cd app && cargo t` | Wrap | `cd app && shk cargo t` |
| `cd app && cargo fmt --check` | Wrap | `cd app && shk cargo fmt --check` |
| `cd app && cargo nextest run` | Wrap | `cd app && shk cargo nextest run` |
| `cd app && cargo deny check` | Wrap | `cd app && shk cargo deny check` |
| `cd app && env A=1 B=2 /opt/bin/cargo check` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo check` |
| `cd app && env A=1 B=2 /opt/bin/cargo c` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo c` |
| `cd app && env A=1 B=2 /opt/bin/cargo clippy` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo clippy` |
| `cd app && env A=1 B=2 /opt/bin/cargo build` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo build` |
| `cd app && env A=1 B=2 /opt/bin/cargo b` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo b` |
| `cd app && env A=1 B=2 /opt/bin/cargo doc` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo doc` |
| `cd app && env A=1 B=2 /opt/bin/cargo test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo test` |
| `cd app && env A=1 B=2 /opt/bin/cargo t` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo t` |
| `cd app && env A=1 B=2 /opt/bin/cargo fmt --check` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo fmt --check` |
| `cd app && env A=1 B=2 /opt/bin/cargo nextest run` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo nextest run` |
| `cd app && env A=1 B=2 /opt/bin/cargo deny check` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/cargo deny check` |
| `env VAR="a b" cargo test` | Wrap | `shk env VAR="a b" cargo test` |
| `/usr/bin/env CI=1 cargo test` | Wrap | `shk /usr/bin/env CI=1 cargo test` |
| `env -- CI=1 cargo test` | Wrap | `shk env -- CI=1 cargo test` |
| `"/opt/cargo" test` | Wrap | `shk "/opt/cargo" test` |
| `"/my tools/cargo" test` | Wrap | `shk "/my tools/cargo" test` |
| `cargo +stable test` | Wrap | `shk cargo +stable test` |
| `cargo --offline test` | Wrap | `shk cargo --offline test` |
| `cargo --locked check` | Wrap | `shk cargo --locked check` |
| `cargo -q test` | Wrap | `shk cargo -q test` |
| `cargo test -q` | Wrap | `shk cargo test -q` |
| `env CI="a \| b" cargo +stable --offline test` | Wrap | `shk env CI="a \| b" cargo +stable --offline test` |
| `cargo -q check` | Wrap | `shk cargo -q check` |
| `env CI=1 cargo test --offline` | Wrap | `shk env CI=1 cargo test --offline` |
| `CI=1 cargo test` | Wrap | `CI=1 shk cargo test` |
| `cd "src dir" && CI=1 FOO="x y" cargo --offline test` | Wrap | `cd "src dir" && CI=1 FOO="x y" shk cargo --offline test` |
| `command cargo test` | Wrap | `command shk cargo test` |
| `CI=1 cargo --offline test` | Wrap | `CI=1 shk cargo --offline test` |
| `cargo test \| head` | Keep | Unchanged |
| `cargo check --message-format=json` | Keep | Unchanged |
| `cargo test --message-format=json` | Keep | Unchanged |
| `cargo build --message-format=json` | Keep | Unchanged |
| `env -u FOO cargo test` | Keep | Unchanged |
| `bash -lc "cargo test"` | Keep | Unchanged |
| `cargo test 2>&1` | Keep | Unchanged |
| `cd repo && cargo test && git status` | Keep | Unchanged |
| `cargo +stable --offline check --message-format json` | Keep | Unchanged |
| `cargo clippy --message-format=json-diagnostic-rendered-ansi` | Keep | Unchanged |
| `env CI=true cargo test -- --format json` | Keep | Unchanged |
| `cargo test --message-format=short` | Keep | Unchanged |
| `cargo test >out` | Keep | Unchanged |
| `cargo test &` | Keep | Unchanged |
| `cargo test; echo done` | Keep | Unchanged |
| `cargo test && git status` | Keep | Unchanged |
| `env -i cargo test` | Keep | Unchanged |
| `shk cargo test` | Keep | Unchanged |
| `CI=1 cargo check --message-format=json` | Keep | Unchanged |
| `cargo --list test` | Keep | Unchanged |
| `env A=1 -- cargo test` | Keep | Unchanged |

## JavaScript and TypeScript

| Invocation | Expected | Observed |
|---|---|---|
| `eslint src` | Wrap | `shk eslint src` |
| `vitest run` | Wrap | `shk vitest run` |
| `jest` | Wrap | `shk jest` |
| `node --test` | Wrap | `shk node --test` |
| `env CI=1 eslint src` | Wrap | `shk env CI=1 eslint src` |
| `env CI=1 vitest run` | Wrap | `shk env CI=1 vitest run` |
| `env CI=1 jest` | Wrap | `shk env CI=1 jest` |
| `env CI=1 node --test` | Wrap | `shk env CI=1 node --test` |
| `/opt/bin/eslint src` | Wrap | `shk /opt/bin/eslint src` |
| `/opt/bin/vitest run` | Wrap | `shk /opt/bin/vitest run` |
| `/opt/bin/jest` | Wrap | `shk /opt/bin/jest` |
| `/opt/bin/node --test` | Wrap | `shk /opt/bin/node --test` |
| `cd app && eslint src` | Wrap | `cd app && shk eslint src` |
| `cd app && vitest run` | Wrap | `cd app && shk vitest run` |
| `cd app && jest` | Wrap | `cd app && shk jest` |
| `cd app && node --test` | Wrap | `cd app && shk node --test` |
| `cd app && env A=1 B=2 /opt/bin/eslint src` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/eslint src` |
| `cd app && env A=1 B=2 /opt/bin/vitest run` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/vitest run` |
| `cd app && env A=1 B=2 /opt/bin/jest` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/jest` |
| `cd app && env A=1 B=2 /opt/bin/node --test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/node --test` |
| `npx eslint src` | Wrap | `shk npx eslint src` |
| `npx vitest run` | Wrap | `shk npx vitest run` |
| `npx jest --runInBand` | Wrap | `shk npx jest --runInBand` |
| `npx node --test` | Wrap | `shk npx node --test` |
| `pnpm exec eslint src` | Wrap | `shk pnpm exec eslint src` |
| `pnpm exec vitest run` | Wrap | `shk pnpm exec vitest run` |
| `pnpm exec jest --runInBand` | Wrap | `shk pnpm exec jest --runInBand` |
| `pnpm exec node --test` | Wrap | `shk pnpm exec node --test` |
| `yarn eslint src` | Wrap | `shk yarn eslint src` |
| `yarn vitest run` | Wrap | `shk yarn vitest run` |
| `yarn jest --runInBand` | Wrap | `shk yarn jest --runInBand` |
| `yarn node --test` | Wrap | `shk yarn node --test` |
| `bunx eslint src` | Wrap | `shk bunx eslint src` |
| `bunx vitest run` | Wrap | `shk bunx vitest run` |
| `bunx jest --runInBand` | Wrap | `shk bunx jest --runInBand` |
| `bunx node --test` | Wrap | `shk bunx node --test` |
| `npm exec -- vitest run` | Wrap | `shk npm exec -- vitest run` |
| `npx --yes vitest run` | Wrap | `shk npx --yes vitest run` |
| `npx vitest@3 run` | Wrap | `shk npx vitest@3 run` |
| `pnpm -C app exec vitest run` | Wrap | `shk pnpm -C app exec vitest run` |
| `pnpm --filter app exec vitest run` | Wrap | `shk pnpm --filter app exec vitest run` |
| `yarn run jest` | Wrap | `shk yarn run jest` |
| `bunx --bun vitest run` | Wrap | `shk bunx --bun vitest run` |
| `npm exec -- node --test` | Wrap | `shk npm exec -- node --test` |
| `pnpm -C app exec vitest run --coverage` | Wrap | `shk pnpm -C app exec vitest run --coverage` |
| `node --import tsx --test` | Wrap | `shk node --import tsx --test` |
| `npx --yes --package vitest vitest run` | Wrap | `shk npx --yes --package vitest vitest run` |
| `pnpm exec node --test src.test.js` | Wrap | `shk pnpm exec node --test src.test.js` |
| `jest --watch` | Keep | Unchanged |
| `vitest` | Keep | Unchanged |
| `tsc --build` | Keep | Unchanged |
| `eslint --format json` | Keep | Unchanged |
| `npm test` | Keep | Unchanged |
| `npm exec --package vitest -- echo run` | Keep | Unchanged |
| `npm run jest` | Keep | Unchanged |
| `pnpm --filter vitest exec echo run` | Keep | Unchanged |
| `yarn run dev` | Keep | Unchanged |
| `node server.js --test` | Keep | Unchanged |
| `npx vitest@3 run --reporter=json` | Keep | Unchanged |
| `npm exec --package` | Keep | Unchanged |
| `pnpm --filter` | Keep | Unchanged |
| `yarn run jest --json` | Keep | Unchanged |
| `npx jest --outputFile=result.json` | Keep | Unchanged |
| `node --eval "console.log(1)" --test` | Keep | Unchanged |
| `biome lint src` | Wrap | `shk biome lint src` |
| `biome check src` | Wrap | `shk biome check src` |
| `env CI=1 biome lint src` | Wrap | `shk env CI=1 biome lint src` |
| `env CI=1 biome check src` | Wrap | `shk env CI=1 biome check src` |
| `/opt/bin/biome lint src` | Wrap | `shk /opt/bin/biome lint src` |
| `/opt/bin/biome check src` | Wrap | `shk /opt/bin/biome check src` |
| `cd app && biome lint src` | Wrap | `cd app && shk biome lint src` |
| `cd app && biome check src` | Wrap | `cd app && shk biome check src` |
| `cd app && env A=1 B=2 /opt/bin/biome lint src` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/biome lint src` |
| `cd app && env A=1 B=2 /opt/bin/biome check src` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/biome check src` |
| `npx @biomejs/biome check .` | Wrap | `shk npx @biomejs/biome check .` |
| `npx @biomejs/biome@2 lint src` | Wrap | `shk npx @biomejs/biome@2 lint src` |
| `npm exec -- biome check .` | Wrap | `shk npm exec -- biome check .` |
| `pnpm exec biome lint src` | Wrap | `shk pnpm exec biome lint src` |
| `pnpm dlx @biomejs/biome check .` | Wrap | `shk pnpm dlx @biomejs/biome check .` |
| `yarn biome check src` | Wrap | `shk yarn biome check src` |
| `bunx @biomejs/biome lint src` | Wrap | `shk bunx @biomejs/biome lint src` |
| `biome lint --reporter=json` | Keep | Unchanged |
| `biome check --reporter-file=report.txt` | Keep | Unchanged |
| `biome check --write` | Keep | Unchanged |
| `biome lint --fix` | Keep | Unchanged |
| `biome check --stdin-file-path=file.ts` | Keep | Unchanged |
| `biome lint --max-diagnostics=5` | Keep | Unchanged |
| `biome format src` | Keep | Unchanged |
| `biome check --help` | Keep | Unchanged |
| `npx @biomejs/biome check --reporter github` | Keep | Unchanged |
| `biome check --verbose` | Keep | Unchanged |
| `tsc --noEmit` | Wrap | `shk tsc --noEmit` |
| `env CI=1 tsc --noEmit` | Wrap | `shk env CI=1 tsc --noEmit` |
| `/opt/bin/tsc --noEmit` | Wrap | `shk /opt/bin/tsc --noEmit` |
| `cd app && tsc --noEmit` | Wrap | `cd app && shk tsc --noEmit` |
| `cd app && env A=1 B=2 /opt/bin/tsc --noEmit` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/tsc --noEmit` |
| `npx tsc --noEmit` | Wrap | `shk npx tsc --noEmit` |
| `npm exec -- tsc --noEmit` | Wrap | `shk npm exec -- tsc --noEmit` |
| `pnpm exec tsc --noEmit` | Wrap | `shk pnpm exec tsc --noEmit` |
| `yarn tsc --noEmit` | Wrap | `shk yarn tsc --noEmit` |
| `bunx tsc --noEmit` | Wrap | `shk bunx tsc --noEmit` |
| `./node_modules/.bin/tsc -p tsconfig.json --noEmit` | Wrap | `shk ./node_modules/.bin/tsc -p tsconfig.json --noEmit` |
| `tsc` | Keep | Unchanged |
| `tsc --noEmit false` | Keep | Unchanged |
| `tsc --noEmit --pretty false` | Keep | Unchanged |
| `tsc --noEmit --watch` | Keep | Unchanged |
| `tsc -b --noEmit` | Keep | Unchanged |
| `tsc --noEmit --listFiles` | Keep | Unchanged |
| `tsc --noEmit --showConfig` | Keep | Unchanged |
| `tsc --noEmit --extendedDiagnostics` | Keep | Unchanged |

## Xcode and Swift

| Invocation | Expected | Observed |
|---|---|---|
| `swift test` | Wrap | `shk swift test` |
| `swift build` | Wrap | `shk swift build` |
| `xcodebuild -scheme App build` | Wrap | `shk xcodebuild -scheme App build` |
| `xcodebuild -scheme App test` | Wrap | `shk xcodebuild -scheme App test` |
| `xcodebuild -scheme App archive` | Wrap | `shk xcodebuild -scheme App archive` |
| `xcodebuild -scheme App analyze` | Wrap | `shk xcodebuild -scheme App analyze` |
| `xcodebuild -scheme App build-for-testing` | Wrap | `shk xcodebuild -scheme App build-for-testing` |
| `xcodebuild -scheme App test-without-building` | Wrap | `shk xcodebuild -scheme App test-without-building` |
| `env CI=1 swift test` | Wrap | `shk env CI=1 swift test` |
| `env CI=1 swift build` | Wrap | `shk env CI=1 swift build` |
| `env CI=1 xcodebuild -scheme App build` | Wrap | `shk env CI=1 xcodebuild -scheme App build` |
| `env CI=1 xcodebuild -scheme App test` | Wrap | `shk env CI=1 xcodebuild -scheme App test` |
| `env CI=1 xcodebuild -scheme App archive` | Wrap | `shk env CI=1 xcodebuild -scheme App archive` |
| `env CI=1 xcodebuild -scheme App analyze` | Wrap | `shk env CI=1 xcodebuild -scheme App analyze` |
| `env CI=1 xcodebuild -scheme App build-for-testing` | Wrap | `shk env CI=1 xcodebuild -scheme App build-for-testing` |
| `env CI=1 xcodebuild -scheme App test-without-building` | Wrap | `shk env CI=1 xcodebuild -scheme App test-without-building` |
| `/opt/bin/swift test` | Wrap | `shk /opt/bin/swift test` |
| `/opt/bin/swift build` | Wrap | `shk /opt/bin/swift build` |
| `/opt/bin/xcodebuild -scheme App build` | Wrap | `shk /opt/bin/xcodebuild -scheme App build` |
| `/opt/bin/xcodebuild -scheme App test` | Wrap | `shk /opt/bin/xcodebuild -scheme App test` |
| `/opt/bin/xcodebuild -scheme App archive` | Wrap | `shk /opt/bin/xcodebuild -scheme App archive` |
| `/opt/bin/xcodebuild -scheme App analyze` | Wrap | `shk /opt/bin/xcodebuild -scheme App analyze` |
| `/opt/bin/xcodebuild -scheme App build-for-testing` | Wrap | `shk /opt/bin/xcodebuild -scheme App build-for-testing` |
| `/opt/bin/xcodebuild -scheme App test-without-building` | Wrap | `shk /opt/bin/xcodebuild -scheme App test-without-building` |
| `cd app && swift test` | Wrap | `cd app && shk swift test` |
| `cd app && swift build` | Wrap | `cd app && shk swift build` |
| `cd app && xcodebuild -scheme App build` | Wrap | `cd app && shk xcodebuild -scheme App build` |
| `cd app && xcodebuild -scheme App test` | Wrap | `cd app && shk xcodebuild -scheme App test` |
| `cd app && xcodebuild -scheme App archive` | Wrap | `cd app && shk xcodebuild -scheme App archive` |
| `cd app && xcodebuild -scheme App analyze` | Wrap | `cd app && shk xcodebuild -scheme App analyze` |
| `cd app && xcodebuild -scheme App build-for-testing` | Wrap | `cd app && shk xcodebuild -scheme App build-for-testing` |
| `cd app && xcodebuild -scheme App test-without-building` | Wrap | `cd app && shk xcodebuild -scheme App test-without-building` |
| `cd app && env A=1 B=2 /opt/bin/swift test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/swift test` |
| `cd app && env A=1 B=2 /opt/bin/swift build` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/swift build` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App build` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App build` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App test` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App test` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App archive` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App archive` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App analyze` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App analyze` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App build-for-testing` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App build-for-testing` |
| `cd app && env A=1 B=2 /opt/bin/xcodebuild -scheme App test-without-building` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/xcodebuild -scheme App test-without-building` |
| `xcrun xcodebuild -scheme App build` | Wrap | `shk xcrun xcodebuild -scheme App build` |
| `xcrun swift test` | Wrap | `shk xcrun swift test` |
| `xcrun --sdk iphonesimulator xcodebuild build` | Wrap | `shk xcrun --sdk iphonesimulator xcodebuild build` |
| `xcrun --find swift test` | Keep | Unchanged |
| `xcrun --sdk` | Keep | Unchanged |
| `xcrun --show-sdk-path` | Keep | Unchanged |
| `xcrun --show-sdk-version swift build` | Keep | Unchanged |

## GitHub CLI

| Invocation | Expected | Observed |
|---|---|---|
| `gh pr checks 1` | Wrap | `shk gh pr checks 1` |
| `gh run view 1` | Wrap | `shk gh run view 1` |
| `env CI=1 gh pr checks 1` | Wrap | `shk env CI=1 gh pr checks 1` |
| `env CI=1 gh run view 1` | Wrap | `shk env CI=1 gh run view 1` |
| `/opt/bin/gh pr checks 1` | Wrap | `shk /opt/bin/gh pr checks 1` |
| `/opt/bin/gh run view 1` | Wrap | `shk /opt/bin/gh run view 1` |
| `cd app && gh pr checks 1` | Wrap | `cd app && shk gh pr checks 1` |
| `cd app && gh run view 1` | Wrap | `cd app && shk gh run view 1` |
| `cd app && env A=1 B=2 /opt/bin/gh pr checks 1` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/gh pr checks 1` |
| `cd app && env A=1 B=2 /opt/bin/gh run view 1` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/gh run view 1` |
| `gh pr list` | Keep | Unchanged |

## Git

| Invocation | Expected | Observed |
|---|---|---|
| `git log` | Wrap | `shk git log` |
| `git status` | Wrap | `shk git status` |
| `git merge branch` | Wrap | `shk git merge branch` |
| `env CI=1 git log` | Wrap | `shk env CI=1 git log` |
| `env CI=1 git status` | Wrap | `shk env CI=1 git status` |
| `env CI=1 git merge branch` | Wrap | `shk env CI=1 git merge branch` |
| `/opt/bin/git log` | Wrap | `shk /opt/bin/git log` |
| `/opt/bin/git status` | Wrap | `shk /opt/bin/git status` |
| `/opt/bin/git merge branch` | Wrap | `shk /opt/bin/git merge branch` |
| `cd app && git log` | Wrap | `cd app && shk git log` |
| `cd app && git status` | Wrap | `cd app && shk git status` |
| `cd app && git merge branch` | Wrap | `cd app && shk git merge branch` |
| `cd app && env A=1 B=2 /opt/bin/git log` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/git log` |
| `cd app && env A=1 B=2 /opt/bin/git status` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/git status` |
| `cd app && env A=1 B=2 /opt/bin/git merge branch` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/git merge branch` |
| `git -C repo log` | Wrap | `shk git -C repo log` |
| `git -C repo status` | Wrap | `shk git -C repo status` |
| `git -C repo merge branch` | Wrap | `shk git -C repo merge branch` |
| `git -C "my repo" status` | Wrap | `shk git -C "my repo" status` |
| `cd "my repo" && git status` | Wrap | `cd "my repo" && shk git status` |
| `git -C my\ repo status` | Wrap | `shk git -C my\ repo status` |
| `git status --porcelain` | Keep | Unchanged |
| `git log --oneline` | Keep | Unchanged |
| `git diff` | Keep | Unchanged |
| `git -C "src dir" log --oneline` | Keep | Unchanged |

## Docker

| Invocation | Expected | Observed |
|---|---|---|
| `docker build .` | Wrap | `shk docker build .` |
| `docker buildx build .` | Wrap | `shk docker buildx build .` |
| `docker compose build` | Wrap | `shk docker compose build` |
| `env CI=1 docker build .` | Wrap | `shk env CI=1 docker build .` |
| `env CI=1 docker buildx build .` | Wrap | `shk env CI=1 docker buildx build .` |
| `env CI=1 docker compose build` | Wrap | `shk env CI=1 docker compose build` |
| `/opt/bin/docker build .` | Wrap | `shk /opt/bin/docker build .` |
| `/opt/bin/docker buildx build .` | Wrap | `shk /opt/bin/docker buildx build .` |
| `/opt/bin/docker compose build` | Wrap | `shk /opt/bin/docker compose build` |
| `cd app && docker build .` | Wrap | `cd app && shk docker build .` |
| `cd app && docker buildx build .` | Wrap | `cd app && shk docker buildx build .` |
| `cd app && docker compose build` | Wrap | `cd app && shk docker compose build` |
| `cd app && env A=1 B=2 /opt/bin/docker build .` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/docker build .` |
| `cd app && env A=1 B=2 /opt/bin/docker buildx build .` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/docker buildx build .` |
| `cd app && env A=1 B=2 /opt/bin/docker compose build` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/docker compose build` |

## Terraform and OpenTofu

| Invocation | Expected | Observed |
|---|---|---|
| `terraform validate` | Wrap | `shk terraform validate` |
| `terraform plan` | Wrap | `shk terraform plan` |
| `terraform apply -auto-approve` | Wrap | `shk terraform apply -auto-approve` |
| `tofu validate` | Wrap | `shk tofu validate` |
| `tofu plan` | Wrap | `shk tofu plan` |
| `tofu apply -auto-approve` | Wrap | `shk tofu apply -auto-approve` |
| `env CI=1 terraform validate` | Wrap | `shk env CI=1 terraform validate` |
| `env CI=1 terraform plan` | Wrap | `shk env CI=1 terraform plan` |
| `env CI=1 terraform apply -auto-approve` | Wrap | `shk env CI=1 terraform apply -auto-approve` |
| `env CI=1 tofu validate` | Wrap | `shk env CI=1 tofu validate` |
| `env CI=1 tofu plan` | Wrap | `shk env CI=1 tofu plan` |
| `env CI=1 tofu apply -auto-approve` | Wrap | `shk env CI=1 tofu apply -auto-approve` |
| `/opt/bin/terraform validate` | Wrap | `shk /opt/bin/terraform validate` |
| `/opt/bin/terraform plan` | Wrap | `shk /opt/bin/terraform plan` |
| `/opt/bin/terraform apply -auto-approve` | Wrap | `shk /opt/bin/terraform apply -auto-approve` |
| `/opt/bin/tofu validate` | Wrap | `shk /opt/bin/tofu validate` |
| `/opt/bin/tofu plan` | Wrap | `shk /opt/bin/tofu plan` |
| `/opt/bin/tofu apply -auto-approve` | Wrap | `shk /opt/bin/tofu apply -auto-approve` |
| `cd app && terraform validate` | Wrap | `cd app && shk terraform validate` |
| `cd app && terraform plan` | Wrap | `cd app && shk terraform plan` |
| `cd app && terraform apply -auto-approve` | Wrap | `cd app && shk terraform apply -auto-approve` |
| `cd app && tofu validate` | Wrap | `cd app && shk tofu validate` |
| `cd app && tofu plan` | Wrap | `cd app && shk tofu plan` |
| `cd app && tofu apply -auto-approve` | Wrap | `cd app && shk tofu apply -auto-approve` |
| `cd app && env A=1 B=2 /opt/bin/terraform validate` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/terraform validate` |
| `cd app && env A=1 B=2 /opt/bin/terraform plan` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/terraform plan` |
| `cd app && env A=1 B=2 /opt/bin/terraform apply -auto-approve` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/terraform apply -auto-approve` |
| `cd app && env A=1 B=2 /opt/bin/tofu validate` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/tofu validate` |
| `cd app && env A=1 B=2 /opt/bin/tofu plan` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/tofu plan` |
| `cd app && env A=1 B=2 /opt/bin/tofu apply -auto-approve` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/tofu apply -auto-approve` |
| `tofu -chdir=app plan` | Wrap | `shk tofu -chdir=app plan` |
| `terraform -chdir=app apply -auto-approve` | Wrap | `shk terraform -chdir=app apply -auto-approve` |

## Kubernetes

| Invocation | Expected | Observed |
|---|---|---|
| `kubectl get pods` | Wrap | `shk kubectl get pods` |
| `kubectl apply -f file.yml` | Wrap | `shk kubectl apply -f file.yml` |
| `kubectl rollout status deployment/app` | Wrap | `shk kubectl rollout status deployment/app` |
| `env CI=1 kubectl get pods` | Wrap | `shk env CI=1 kubectl get pods` |
| `env CI=1 kubectl apply -f file.yml` | Wrap | `shk env CI=1 kubectl apply -f file.yml` |
| `env CI=1 kubectl rollout status deployment/app` | Wrap | `shk env CI=1 kubectl rollout status deployment/app` |
| `/opt/bin/kubectl get pods` | Wrap | `shk /opt/bin/kubectl get pods` |
| `/opt/bin/kubectl apply -f file.yml` | Wrap | `shk /opt/bin/kubectl apply -f file.yml` |
| `/opt/bin/kubectl rollout status deployment/app` | Wrap | `shk /opt/bin/kubectl rollout status deployment/app` |
| `cd app && kubectl get pods` | Wrap | `cd app && shk kubectl get pods` |
| `cd app && kubectl apply -f file.yml` | Wrap | `cd app && shk kubectl apply -f file.yml` |
| `cd app && kubectl rollout status deployment/app` | Wrap | `cd app && shk kubectl rollout status deployment/app` |
| `cd app && env A=1 B=2 /opt/bin/kubectl get pods` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/kubectl get pods` |
| `cd app && env A=1 B=2 /opt/bin/kubectl apply -f file.yml` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/kubectl apply -f file.yml` |
| `cd app && env A=1 B=2 /opt/bin/kubectl rollout status deployment/app` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/kubectl rollout status deployment/app` |
| `kubectl --context dev -n app get po` | Wrap | `shk kubectl --context dev -n app get po` |
| `kubectl --kubeconfig c apply -f a.yml` | Wrap | `shk kubectl --kubeconfig c apply -f a.yml` |
| `kubectl -n app rollout status deploy/example` | Wrap | `shk kubectl -n app rollout status deploy/example` |

## Ansible

| Invocation | Expected | Observed |
|---|---|---|
| `ansible-playbook play.yml` | Wrap | `shk ansible-playbook play.yml` |
| `env CI=1 ansible-playbook play.yml` | Wrap | `shk env CI=1 ansible-playbook play.yml` |
| `/opt/bin/ansible-playbook play.yml` | Wrap | `shk /opt/bin/ansible-playbook play.yml` |
| `cd app && ansible-playbook play.yml` | Wrap | `cd app && shk ansible-playbook play.yml` |
| `cd app && env A=1 B=2 /opt/bin/ansible-playbook play.yml` | Wrap | `cd app && shk env A=1 B=2 /opt/bin/ansible-playbook play.yml` |
| `uv run ansible-playbook p.yml` | Wrap | `shk uv run ansible-playbook p.yml` |
| `uv run --with ansible ansible-playbook p.yml` | Wrap | `shk uv run --with ansible ansible-playbook p.yml` |
| `env ANSIBLE_STDOUT_CALLBACK=yaml ansible-playbook p.yml` | Keep | Unchanged |
| `ANSIBLE_STDOUT_CALLBACK=yaml ansible-playbook p.yml` | Keep | Unchanged |
