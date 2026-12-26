# SHK v0.1.5 benchmark methodology

On 26 December 2026, six commands produced **270,789 tokens** with the native CLI, **151,005** with RTK and **260** with SHK. All three variants returned the same exit code on each workload.

[Benchmark ledger](../../BENCHMARKS.md#public-repository-benchmarks) · [Chart](../../../assets/benchmark-tokens.svg) · [Results and complete commands (CSV)](results.csv)

## Counting output

Each command ran once per variant in the same project directory, first directly, then with the `rtk` prefix, then with `shk`. The test harness captured stdout and stderr separately without a terminal, concatenated stdout followed by stderr without adding a separator, and counted the UTF-8 text with `tiktoken` 0.14.0 using `o200k_base`. It retained trailing newlines, paths, timing text and diagnostic messages. The graph shows command output only.

The combined reduction is `(1 − 260 / 270789) × 100 = 99.904%`, displayed as **99.9%**. Each row uses its own native output as the baseline. The bar axis starts at one token and each tick increases by a factor of ten.

## Environment

Apple silicon, macOS 26.1, Xcode 26.2 (17C52), Cargo 1.93.1, Node.js 26.0.0, Vitest 3.2.6, Python 3.12.8, pytest 8.4.1, Click 8.5.1 and GitHub CLI 2.101.0.

The macOS arm64 binaries came from the [SHK v0.1.5 release](https://github.com/jeigisolutions/shk/releases/tag/v0.1.5) and [RTK v0.48.0 release](https://github.com/rtk-ai/rtk/releases/tag/v0.48.0). Both archives passed SHA-256 verification. Local workloads used an isolated home directory with default RTK filtering and recovery logs enabled. The GitHub checks used the authenticated GitHub CLI session for all three variants. No hooks were installed for this test.

## Workloads

Check out the linked revisions and use the commands in the [Invocation column](results.csv). Run them outside agent hooks so the native command stays unwrapped. For example, the three ripgrep runs are `cargo test --workspace --locked`, `rtk cargo test --workspace --locked` and `shk cargo test --workspace --locked`. The two injected failures use the [SHK v0.1.5 fixtures](https://github.com/jeigisolutions/shk/blob/v0.1.5/tests/corpus/corpus.json).

| Source | Setup and observed result |
| --- | --- |
| [Wikipedia iOS · d66122b](https://github.com/wikimedia/wikipedia-ios/tree/d66122b86613ad694b1f0677ce4885c323b5efef/WMFLocalizations) | Run inside WMFLocalizations. Set `DD` to the same fresh, empty DerivedData path for each simulator build. The build succeeded. SHK returned `OK` and a newline. |
| [Immer · 06364d1](https://github.com/immerjs/immer/tree/06364d1444eb72619418154391762dc589c65890) | Run `npm install --ignore-scripts --no-audit --no-fund --legacy-peer-deps --prefer-offline --no-save vitest@3.2.6`. Append the `ts-immer` assertion to `__tests__/base.js`. It adds one failing test to 3,749 passing tests. SHK reported the test name, file, line 4910 and assertion message. |
| [ripgrep · af60c2d](https://github.com/BurntSushi/ripgrep/tree/af60c2de9d85e7f3d81c78601669468cf02dabab) | Run the locked workspace tests once to warm the build cache. The measured runs passed 1,154 tests and ignored three. |
| [HTTPX · e347fb5](https://github.com/encode/httpx/tree/e347fb5e93b91f7cf63a575f595f33db8d90fe20) | Use the [HTTPX environment](#httpx-environment) below. The suite treated a Click deprecation warning in `test_download` as an error. 1,416 tests passed, one failed and one was skipped. |
| [Cargo · PR 17971](https://github.com/rust-lang/cargo/pull/17971) | Query the live PR checks. All 30 passed at measurement time. |
| [fd · d5e5384](https://github.com/sharkdp/fd/tree/d5e53849ce96ee1dd8a9a8daa50942bc820d7811) | Append the `rust-fd` check fixture to `src/main.rs` and warm the build once. Rust reported E0308 on line 497 because the function returned a string where it expected a u32. |

## HTTPX environment

Run these commands from the HTTPX checkout to prepare the test environment.

```sh
uv venv --python 3.12.8
uv pip install -e '.[brotli,cli,http2,socks,zstd]' \
  pytest==8.4.1 click==8.5.1 anyio==4.16.0 pluggy==1.7.0 trio==0.31.0 \
  trustme==1.2.1 cryptography==45.0.7 uvicorn==0.38.0 chardet==5.2.0
```

## Checking a rerun

Check the exit codes and test outcomes against the [CSV](results.csv). Paths, timings and live PR check results can change the exact token counts.
