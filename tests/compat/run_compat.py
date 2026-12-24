#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Data-driven live compatibility & version-drift runner for Shrink (shk).

Reads all tool specs and recorded versions from tests/compat/ledger.json.
Never hardcodes tool checks or versions in code.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

DEFAULT_LEDGER = Path(__file__).with_name("ledger.json")


def run_cmd(cmd: list[str], cwd: Path | None = None, timeout: int = 90) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        cmd,
        cwd=str(cwd) if cwd else None,
        env=os.environ.copy(),
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )


def first_line(text: str) -> str:
    for line in text.splitlines():
        s = line.strip()
        if s:
            return s
    return "unknown"


def parse_json(stdout: str) -> dict[str, Any] | None:
    text = stdout.strip()
    if not text:
        return None
    try:
        val = json.loads(text)
        return val if isinstance(val, dict) else None
    except json.JSONDecodeError:
        return None


def write_files(base: Path, files: dict[str, str]) -> None:
    for rel, content in files.items():
        p = base / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")


def verify_entry(entry: dict[str, Any], shk: str, tmp: Path, upgrade: bool = False) -> dict[str, Any]:
    tid = entry["id"]
    name = entry["name"]
    binary = entry["binary"]
    recorded_ver = entry.get("verified_version", "")

    if not shutil.which(binary):
        return {
            "id": tid,
            "name": name,
            "status": "skip",
            "live_version": "missing",
            "recorded_version": recorded_ver,
            "drifted": False,
            "detail": f"`{binary}` not installed",
        }

    if upgrade and entry.get("upgrade_cmd"):
        ucmd = entry["upgrade_cmd"]
        if shutil.which(ucmd[0]):
            run_cmd(ucmd, timeout=180)

    v_res = run_cmd(entry["version_cmd"], timeout=30)
    live_ver = first_line(v_res.stdout or v_res.stderr)[:80]
    drifted = bool(recorded_ver and live_ver != recorded_ver)

    work = tmp / tid
    work.mkdir(parents=True, exist_ok=True)
    write_files(work, entry.get("setup_files", {}))
    for scmd in entry.get("setup_cmds", []):
        run_cmd(scmd, cwd=work)

    # Pass check
    p_res = run_cmd([shk, *entry["pass_cmd"]], cwd=work)
    p_data = parse_json(p_res.stdout)
    pass_keys = entry.get("pass_keys")
    if entry.get("silent_pass"):
        p_ok = p_res.returncode == 0 and not p_res.stdout and not p_res.stderr
    elif entry.get("diagnostic") and p_res.stdout == "OK\n":
        p_ok = p_res.returncode == 0
    elif pass_keys:
        p_ok = p_res.returncode == 0 and bool(p_data and all(k in p_data for k in pass_keys))
    else:
        p_ok = p_res.returncode == 0 and bool(p_data and p_data.get("status") == "pass")
    p_err = "" if p_ok else f"pass failed (exit={p_res.returncode}): {p_res.stdout[:160]}"

    # Optional mutation before fail check
    write_files(work, entry.get("fail_files", {}))

    # Fail (or secondary) check
    f_res = run_cmd([shk, *entry["fail_cmd"]], cwd=work)
    f_data = parse_json(f_res.stdout)
    fail_keys = entry.get("fail_keys", ["errors", "failures", "files"])
    expect_zero = bool(entry.get("fail_expect_exit_zero", False))
    if expect_zero:
        f_ok = f_res.returncode == 0 and bool(f_data and any(k in f_data for k in fail_keys))
    elif columns := entry.get("fail_columns"):
        f_ok = (
            f_res.returncode != 0
            and f_data is not None
            and all(key in f_data.get("cols", []) for key in columns)
            and all(bool(f_data.get(k)) for k in fail_keys)
        )
    elif count_keys := entry.get("fail_count_keys"):
        f_ok = (
            f_res.returncode != 0
            and f_data is not None
            and any(f_data.get(k, 0) > 0 for k in count_keys)
            and any(bool(f_data.get(k)) for k in fail_keys)
        )
    else:
        f_ok = (
            f_res.returncode != 0
            and bool(f_data and f_data.get("status") == "fail")
            and any(bool(f_data.get(k)) for k in fail_keys)
        )
    f_err = "" if f_ok else f"fail check failed (exit={f_res.returncode}): {f_res.stdout[:160]}"

    status = "pass" if (p_ok and f_ok) else "fail"
    return {
        "id": tid,
        "name": name,
        "status": status,
        "live_version": live_ver,
        "recorded_version": recorded_ver,
        "drifted": drifted,
        "detail": "; ".join(x for x in (p_err, f_err) if x),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Ledger-driven live compatibility runner for shk")
    parser.add_argument("--ledger", type=Path, default=DEFAULT_LEDGER, help="Path to ledger.json")
    parser.add_argument("--shk", default=shutil.which("shk") or "shk", help="Path to shk binary")
    parser.add_argument("--only", help="Comma-separated tool IDs from ledger.json")
    parser.add_argument("--upgrade", action="store_true", help="Run each tool's upgrade_cmd before verifying")
    parser.add_argument("--update", action="store_true", help="Write passing live versions back to ledger.json")
    parser.add_argument("--json", action="store_true", help="Emit JSON summary")
    args = parser.parse_args()

    ledger = json.loads(args.ledger.read_text(encoding="utf-8"))
    tools: list[dict[str, Any]] = ledger["tools"]
    only_set = {x.strip() for x in args.only.split(",") if x.strip()} if args.only else None

    results: list[dict[str, Any]] = []
    today = dt.date.today().isoformat()
    with tempfile.TemporaryDirectory(prefix="shk-compat-") as td:
        tmp = Path(td)
        for entry in tools:
            if only_set and entry["id"] not in only_set:
                continue
            r = verify_entry(entry, args.shk, tmp, upgrade=args.upgrade)
            results.append(r)
            if args.update and r["status"] == "pass":
                entry["verified_version"] = r["live_version"]
                entry["last_verified"] = today

    if args.update:
        args.ledger.write_text(json.dumps(ledger, indent=2) + "\n", encoding="utf-8")

    if args.json:
        print(json.dumps(results, indent=2))
    else:
        print(f"{'Tool':<20} {'Status':<6} {'Drift':<6} {'Live Version'}")
        print("-" * 82)
        for r in results:
            drift = "DRIFT" if r["drifted"] else ("-" if r["status"] == "skip" else "same")
            print(f"{r['name']:<20} {r['status']:<6} {drift:<6} {r['live_version']}")
            if r["drifted"]:
                print(f"  recorded: {r['recorded_version']}")
            if r["detail"]:
                print(f"  detail:   {r['detail']}")

    return 1 if any(r["status"] == "fail" for r in results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
