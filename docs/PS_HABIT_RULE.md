# Case Study: Why We Fixed `ps` With a Habit Rule Instead of a Filter

Date: **2026-12-20**

## 1. The Loss (Measured in 20 Codex Sessions)

Across 20 recent Codex sessions (9,435 CLI calls, 7.92M output tokens):
- **`ps` calls**: 85 calls (59 top-level + compound `sh -c` calls)
- **Total output tokens**: **527,097 tokens** (~7% of all CLI output)
- **Average per unfiltered call**: **~9,365 tokens**
- **Worst single calls**: **41,871**, **36,655**, **33,748**, and **29,321 tokens**

**Why it blew up:**
1. macOS lists **~500+ background system daemons** (`/sbin/launchd`, `/usr/libexec/*`, `/System/Library/*`, `/Library/Apple/*`) on every unfiltered `ps -axo ...` call (85–90% of all lines).
2. With `command` (full args), a single `rustc` or `ld` invocation in a Rust workspace emits **3,700+ characters** of `--extern crate=/path/...rlib` flags on one line.

## 2. Why Not Build `shk ps`?

Unlike `cargo` or `pytest` (which have a fixed pass/fail + diagnostic contract), `ps` is an open-ended inspection tool:
- Silently hiding `/System/` or `/usr/libexec/` creates a **false negative** if the agent actually *is* debugging a system daemon.
- Truncating long command lines loses data if the agent is searching for a flag or path inside the arguments.

**`shk` principle:** Stick to **semantically lossless extraction**; fix bad shell habits at the agent instruction layer.

## 3. The Instruction (Global Agent Rule)

Maintained in one single source of truth — [integrations/SHK.md](../integrations/SHK.md) — and included via `@.../integrations/SHK.md` in `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, and `~/.gemini/config/GEMINI.md`:

```markdown
- **Never run unfiltered `ps`** (`ps aux`, `ps -ef`, `ps -axo ...`, `ps -Ao ...`): always filter at the source with `pgrep -fl <pattern>`, `ps -p <pid>`, or `ps ... | rg <pattern>` so macOS system daemons and long `rustc`/`ld` flag lines don't flood context.
```

## 4. The Win

| Approach | Output on a 544-process macOS host | Risk of hiding needed data |
|---|---:|---|
| Unfiltered `ps -axo pid,etime,pcpu,command` | **24,000–41,871 tokens** | None (too noisy, often truncated by harness) |
| Filtered `pgrep -fl 'cargo\|rustc'` or `ps ... \| rg 'cargo\|rustc'` | **~30–150 tokens** (**-99%**) | **Zero** — agent can still query `pgrep -fl logd` or `rg --extern` whenever needed |
