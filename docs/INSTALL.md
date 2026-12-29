# Installing Shrink (`shk`) & Agent Integrations

`shk` ships as a single self-contained Rust binary with three built-in lifecycle commands:
- `shk hook` — native `PreToolUse` JSON rewriter for **Claude Code**, **Codex**, **OpenCode**, and **Antigravity / Gemini**.
- `shk init` — pure-Rust agent configurator (zero Python, zero `jq`, cross-platform).
- `shk update` — self-updater that verifies `SHA256SUMS.txt` from GitHub Releases, replaces the binary in place, and refreshes configured `SHK.md` instructions.

---

## 1. Install the Binary

### Option A: Pre-built Release Binary (Recommended — No Rust Required)

```bash
curl -fsSL https://raw.githubusercontent.com/jeigisolutions/shk/main/install.sh | sh
```

`install.sh` detects your OS and CPU architecture (`darwin`, `linux`, `windows` via Git Bash; `x86_64`, `aarch64`) and downloads the matching archive from GitHub Releases into `~/.local/bin` (overridable via `SHK_INSTALL_DIR`). On macOS and Linux, `install.sh` checks your non-interactive login shell (`zsh -lc` / `bash -lc`) starting with `/usr/bin:/bin:/usr/sbin:/sbin`, so a terminal-only PATH entry cannot hide missing agent setup. It verifies that `shk` resolves to the installed binary, including through a symlink. With the default install directory, it tries writable `/opt/homebrew/bin` or `/usr/local/bin` locations and verifies reachability after linking. Otherwise it prints the profile change needed; a custom `SHK_INSTALL_DIR` never creates these symlinks.

Supported release targets:
- `aarch64-apple-darwin` (Apple Silicon macOS)
- `x86_64-apple-darwin` (Intel macOS)
- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`
- `x86_64-pc-windows-msvc` (`.zip` archive on GitHub Releases)

### Option B: Build from Source with Cargo

```bash
cargo install --git https://github.com/jeigisolutions/shk.git
# or from a local clone:
cargo install --path . --force
```

Verify the binary:

```bash
shk --version
```

### Updating `shk`

Once installed, update in place without re-running `install.sh`:

```bash
shk update                    # Update to the latest GitHub Release (verifies SHA-256)
shk update --check            # Check for updates without downloading or modifying files
shk update --version v0.2.0   # Install a specific release tag
shk update --no-init          # Update the binary only without refreshing ~/.config/shk/SHK.md
```

If `shk init` was previously configured, `shk update` automatically invokes the newly installed binary's `init` (preserving `--all` hygiene rules when present) so `~/.config/shk/SHK.md` and agent hooks stay in sync.

---

## 2. Wire Coding Agents (`shk init`)

By default, `shk init` wires **hooks/plugins + core [`SHK.md`](../integrations/SHK.md)** (which commands `shk` wraps and how to use `--pretty` / escape hatches). Optional CLI token hygiene rules for untouched tools ([`CLI_HYGIENE.md`](../integrations/CLI_HYGIENE.md)) are **not** included unless you pass `--all` (or `--with-hygiene`).

```bash
# Preview changes without modifying any files
shk init --dry-run

# Wire hooks + core SHK.md into all detected agents (recommended default)
shk init

# Also append optional CLI_HYGIENE.md rules for untouched tools (ps, rg, tail, ls, gh api)
shk init --all

# Target specific agents only
shk init --claude --codex --opencode --gemini

# Cleanly remove all shk hooks, plugins, and SHK.md references
shk init --uninstall
```

What `shk init` configures (all defined in [`integrations/agents.json`](../integrations/agents.json)):
- **Claude Code**: `~/.claude/settings.json` (`PreToolUse` hook on `Bash`) + `~/.claude/CLAUDE.md` (`@~/.config/shk/SHK.md`).
- **Codex**: `~/.codex/hooks.json` (`PreToolUse` hook on `Bash`) + `~/.codex/AGENTS.md` (`@~/.config/shk/SHK.md`).
- **Google Antigravity**: `~/.gemini/config/hooks.json` (`PreToolUse` hook on `run_command`) + `~/.gemini/config/GEMINI.md` (`@[SHK](~/.config/shk/SHK.md)`).
- **OpenCode**: `~/.config/opencode/plugins/shk.ts` + `~/.config/opencode/opencode.json` (`instructions`).
- **Hermes Agent**: `~/.hermes/plugins/shk/` (`pre_tool_call` plugin — activate with `hermes plugins enable shk`).
- **Mistral Vibe (3.x)**: `~/.vibe/hooks.toml` (`pre_tool` hook on `bash`).
- **GitHub Copilot CLI**: `~/.copilot/hooks/shk.json` (`preToolUse` hook).
- **Windsurf / Kimi AI**: rules-file includes (`@~/.config/shk/SHK.md`).

> **Why does `shk init` write the absolute path to `shk`?**
> Agent shells often run non-interactively without `~/.local/bin` or `~/.cargo/bin` on `PATH`. The hook uses the resolved binary path, including when a simple command already starts with `shk`, quoted `"shk"`, or `env VAR=VAL shk`. `shk init` also records the binary path in the generated instructions and runs the same clean-PATH check as the installer. Compound scripts still need a working PATH or an explicit binary path.

---

## 3. Manual Setup (Reference)

### Claude Code (`~/.claude/settings.json`) & Codex (`~/.codex/hooks.json`)

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "/ABSOLUTE/PATH/TO/shk hook"
          }
        ]
      }
    ]
  }
}
```

### Antigravity / Gemini (`~/.gemini/config/hooks.json`)

```json
{
  "shk": {
    "PreToolUse": [
      {
        "matcher": "run_command",
        "hooks": [
          {
            "type": "command",
            "command": "/ABSOLUTE/PATH/TO/shk hook",
            "timeout": 5
          }
        ]
      }
    ]
  }
}
```

### OpenCode (`~/.config/opencode/plugins/shk.ts`)

Copy [`integrations/opencode/shk.ts`](../integrations/opencode/shk.ts) to `~/.config/opencode/plugins/shk.ts`.

### Optional Agent Instructions (`integrations/SHK.md`)

Only if you want agents to follow the 5 hygiene rules for untouched tools (`ps`, `rg`, `tail`, `ls`, `gh api`), reference `integrations/SHK.md` (or `~/.config/shk/SHK.md` installed by `shk init --all`):
- **Codex** (`~/.codex/AGENTS.md`): `@/ABSOLUTE/PATH/TO/SHK.md`
- **Claude Code** (`~/.claude/CLAUDE.md`): `@/ABSOLUTE/PATH/TO/SHK.md`
- **Antigravity / Gemini** (`~/.gemini/config/GEMINI.md`): `@[SHK](/ABSOLUTE/PATH/TO/SHK.md)`
- **OpenCode** (`~/.config/opencode/opencode.json`): add path to `"instructions"` array.

---

## 4. Verification

```bash
printf '%s\n' '{"tool_name":"Bash","tool_input":{"command":"cargo test --offline"}}' \
  | shk hook
```

Expected output (minified JSON):

```json
{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecisionReason":"shk auto-rewrite","updatedInput":{"command":"/path/to/shk cargo test --offline"}}}
```

Unsupported and piped commands return empty stdout (transparent pass-through).
