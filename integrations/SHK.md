# Shrink (`shk`) — Structured CLI Output for Coding Agents

Use `shk` to get compact, structured JSON output on noisy dev commands (works alongside or without `PreToolUse` hooks).

## Rule

Prefix **only** supported commands with `shk` (do not wrap `cat`, `sed`, `rg`, `git diff`, etc.):

```bash
shk cargo check | build | clippy | doc | test | nextest run | fmt --check | deny check
shk git status | log | merge
shk pytest | python -m pytest | uv run pytest
shk ruff check | pyright | basedpyright
shk tsc | eslint | vitest run | jest | node --test
shk xcodebuild build | test | build-for-testing | analyze | archive
shk swift build | test
shk docker build | buildx build | compose build
shk terraform | tofu validate | plan | apply -auto-approve
shk ansible-playbook | uv run ansible-playbook
shk kubectl get | apply | rollout status
shk gh pr list|view|checks | run list|view | issue list|view
```

- Supports `env VAR=VAL ...`, full binary paths, and `git -C <dir>`.
- Reports contain selected fields. Request `gh issue view 123 --json body` when you need the issue description.
- For pytest, read `assertion` and `message` together. Do not assign expected and actual values from operand order. Check `totals.xfailed` and `totals.xpassed` when present.
- Use `shk --pretty ...` for indented JSON. For raw logs, run the underlying command outside the agent hook.
