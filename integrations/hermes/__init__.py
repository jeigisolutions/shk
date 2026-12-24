"""Shrink (shk) plugin for Hermes Agent.

Rewrites supported terminal commands through `shk` via `shk hook` on `pre_tool_call`.
"""

from __future__ import annotations

import json
import os
import subprocess
from pathlib import Path
from typing import Any, Optional


def _resolve_shk_bin() -> Optional[str]:
    env_bin = os.environ.get("SHK_BIN")
    if env_bin:
        return env_bin
    exe = "shk.exe" if os.name == "nt" else "shk"
    home = Path.home()
    for candidate in (home / ".local" / "bin" / exe, home / ".cargo" / "bin" / exe):
        if candidate.is_file():
            return str(candidate)
    # Search only absolute PATH entries to avoid Windows CWD executable hijacking.
    for entry in os.environ.get("PATH", "").split(os.pathsep):
        if not entry or not os.path.isabs(entry):
            continue
        candidate = Path(entry) / exe
        if candidate.is_file():
            return str(candidate)
    return None


_SHK_BIN = _resolve_shk_bin()


def _on_pre_tool_call(
    tool_name: str = "",
    args: Any = None,
    **_: Any,
) -> Optional[dict[str, Any]]:
    if not _SHK_BIN or tool_name != "terminal" or not isinstance(args, dict):
        return None
    cmd = args.get("command")
    if not isinstance(cmd, str) or not cmd.strip():
        return None
    try:
        payload = json.dumps(
            {
                "hook_event_name": "pre_tool_call",
                "tool_name": tool_name,
                "tool_input": args,
            }
        )
        res = subprocess.run(
            [_SHK_BIN, "hook"],
            input=payload,
            capture_output=True,
            text=True,
            timeout=2,
            check=False,
        )
        if res.returncode != 0 or not res.stdout.strip():
            return None
        parsed = json.loads(res.stdout.strip())
        if parsed.get("action") == "modify" and isinstance(parsed.get("args"), dict):
            return parsed
    except Exception:
        return None
    return None


def register(ctx: Any) -> None:
    ctx.register_hook("pre_tool_call", _on_pre_tool_call)
