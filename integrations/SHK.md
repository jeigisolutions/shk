# Shrink (`shk`) — Structured CLI Output for Coding Agents

Use `shk` to get compact output on noisy dev commands (works alongside or without `PreToolUse` hooks).

## Rule

Prefix **only** supported commands with `shk` (do not wrap `cat`, `sed`, `rg`, `git diff`, `tsc`, `gh run list`, etc.):

```bash
shk cargo check | build | clippy | doc | test | nextest run | fmt --check | deny check
shk git status | log | merge
shk pytest | python -m pytest | uv run pytest
shk ruff check | pyright | basedpyright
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
- A clean diagnostic command prints `no error`. Warnings, failures and test totals use JSON. Use `--pretty` for JSON on clean checks too.
- For ESLint, read every location in each error or warning group. Groups share a rule and message. Use the exit code to detect warning limits.
- For Jest and Vitest, read `expected` and `actual` when present. The `message` retains multiline comparisons and application frames.
- For pytest, read `assertion` and `message` together. Do not assign expected and actual values from operand order. Read counts directly from the root on failure and from `totals` on success. Use `file` when present, otherwise read the path from the test ID.
- For raw logs, run the underlying command outside the agent hook.
