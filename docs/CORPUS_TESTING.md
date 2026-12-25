# Testing

## Unit tests

```bash
cargo test
```

## Local compatibility checks

These checks use installed tools and can skip missing binaries. The [release gate](RELEASE.md) requires every registered tool.

```bash
# Run pass + fail checks against installed binaries
uv run tests/compat/run_compat.py

# Upgrade tools to latest, re-test, and update tests/compat/ledger.json
uv run tests/compat/run_compat.py --upgrade --update
```

## Real open-source repository corpus

```bash
# Optional: start Colima to include Docker and Kubernetes suites
colima start --kubernetes --cpu 2 --memory 4

# Run all suites (or filter with --only rust-fd,python-httpx,...)
uv run tests/corpus/run_corpus.py

colima stop
```
