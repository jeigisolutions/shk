# Case Study: Why We Fixed `rg` With a Habit Rule Instead of Wrapping It

Date: **2026-12-20**

## 1. The Loss (Measured in 20 Codex Sessions)

Across 20 recent Codex sessions:
- **`rg` calls**: **1,538 calls**
- **Total output tokens**: **1,766,951 tokens** (90.5% content search, 9.4% `--files`, 0.1% `-l`)
- **Power-law concentration**: Top **20 calls** burned **679,508 tokens (38.5%)**; top **50 calls** burned **913,989 tokens (51.7%)**.

**Where the tokens actually went:**
1. **Repeated file-path prefixes**: only **6.8%** of characters (too small to justify JSON wrapping, where string-escaping `\"` and `\n` eats the gain).
2. **Giant single lines (>300 chars)**: **28.8%** of all `rg` characters (e.g., grepping JSONL/evidence files with `8,165`-char lines = **76,115 tokens**, or `ui.theme.json` = **33,052 tokens**).
3. **Unbounded searches on logs & lockfiles**:
   - `rg -n -A 14 '^error' work/.../counter-check.log` → **328,105 tokens** in one call.
   - 10-term OR regex across a repo → **28,105 tokens**.
   - `rg -n '^name =|^version =|arcmap' Cargo.toml Cargo.lock` → **12,374 tokens**.
   - `rg --files --hidden --no-ignore ...dist` → **24,227 tokens**.

## 2. Why Not Wrap or Auto-Inject Flags on `rg` in `shk`?

- **No fixed semantic schema**: arbitrary grep matches have no pass/fail structure to extract, and JSON escaping fights the 6.8% path savings.
- **Auto-injecting `--max-columns 250` risks unwanted loss**: if an agent intentionally greps a long JSON/HTML/SQL line and needs a field past column 250, mechanical truncation forces a second turn ("let me bypass shk to see the full line") — the exact friction `shk` exists to avoid.

## 3. The Instruction (Global Agent Rule)

Added to `integrations/SHK.md` (included by `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, and Antigravity Global Rules):

```markdown
- **Scope broad `rg` searches first**: when searching logs, wide OR-regexes, or unknown repos, start with `rg -l` / `rg -c`, exclude lockfiles (`-g '!Cargo.lock'`), or pass `--max-columns 250 --max-columns-preview` on JSON/HTML/minified files so one search doesn't dump 50k–300k tokens.
```

## 4. The Win

The agent chooses when to scope (`-l`, `-c`, `-g '!Cargo.lock'`, `--max-columns 250`) during exploration — eliminating the 50k–328k-token tail spikes — while retaining full, unmodified `rg` output whenever it actually needs complete lines.
