#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Real Open-Source Corpus Battle-Test & Benchmark Runner for Shrink (shk).

Reads all suites from tests/corpus/corpus.json, shallow-clones real public OSS
repositories into a temporary directory, runs clean PASS and injected FAIL cases
comparing raw CLI output vs. `shk`, validates JSON contracts + exit codes, and
prints a complete benchmark + verification table.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

DEFAULT_CORPUS = Path(__file__).with_name("corpus.json")


def run_timed(cmd: list[str], cwd: Path, timeout: int = 300) -> tuple[subprocess.CompletedProcess[str], float]:
    t0 = time.perf_counter()
    res = subprocess.run(
        cmd,
        cwd=str(cwd),
        env=os.environ.copy(),
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    ms = (time.perf_counter() - t0) * 1000.0
    return res, ms


def run_case_command(
    case: dict[str, Any], cmd: list[str], work: Path
) -> tuple[subprocess.CompletedProcess[str], float]:
    """Give stateful commands a private copy of the initialized fixture, outside the timer."""
    if not case.get("isolate_runs"):
        return run_timed(cmd, work)
    with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
        isolated = shutil.copytree(work, Path(tmp) / work.name)
        return run_timed(cmd, isolated)


def tok_count(text: str) -> int:
    return math.ceil(len(text) / 4)


def parse_json(text: str) -> dict[str, Any] | None:
    s = text.strip()
    if not s:
        return None
    try:
        v = json.loads(s)
        return v if isinstance(v, dict) else None
    except json.JSONDecodeError:
        return None


def docker_is_up() -> bool:
    if not shutil.which("docker"):
        return False
    res = subprocess.run(["docker", "info"], capture_output=True, timeout=10, check=False)
    return res.returncode == 0


def k8s_is_up() -> bool:
    if not shutil.which("kubectl"):
        return False
    res = subprocess.run(
        ["kubectl", "cluster-info", "--request-timeout=3s"],
        capture_output=True,
        timeout=10,
        check=False,
    )
    return res.returncode == 0


def run_suite(suite: dict[str, Any], shk: str, tmp_root: Path) -> list[dict[str, Any]]:
    sid = suite["id"]
    eco = suite["ecosystem"]
    binary = suite["binary"]

    if not shutil.which(binary):
        return [{"suite": sid, "case": sid, "status": "skip", "detail": f"`{binary}` not installed"}]
    if suite.get("requires_docker") and not docker_is_up():
        return [{"suite": sid, "case": sid, "status": "skip", "detail": "docker daemon not running"}]
    if suite.get("requires_k8s") and not k8s_is_up():
        return [{"suite": sid, "case": sid, "status": "skip", "detail": "no reachable k8s cluster"}]

    work = tmp_root / sid
    work.mkdir(parents=True, exist_ok=True)

    if "repo" in suite:
        clone = subprocess.run(
            ["git", "clone", "--depth", "1", "-q", suite["repo"], str(work)],
            capture_output=True,
            text=True,
            timeout=180,
            check=False,
        )
        if clone.returncode != 0:
            return [{"suite": sid, "case": sid, "status": "fail", "detail": f"clone failed: {clone.stderr[:200]}"}]

    for rel, content in suite.get("inline_files", {}).items():
        p = work / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")

    for scmd in suite.get("setup_cmds", []):
        r = subprocess.run(scmd, cwd=str(work), capture_output=True, text=True, timeout=300, check=False)
        if r.returncode != 0:
            return [{"suite": sid, "case": sid, "status": "fail", "detail": f"setup {scmd} failed: {r.stderr[:200]}"}]

    results: list[dict[str, Any]] = []
    try:
        for case in suite["cases"]:
            cname = case["name"]
            for scmd in case.get("setup_cmds", []):
                subprocess.run(scmd, cwd=str(work), capture_output=True, text=True, timeout=120, check=False)

            # 1. PASS run (raw vs shk)
            p_raw, p_raw_ms = run_case_command(case, case["pass_cmd"], work)
            p_shk, p_shk_ms = run_case_command(case, [shk, *case["pass_cmd"]], work)
            p_data = parse_json(p_shk.stdout)
            pass_keys = case.get("pass_keys")
            if case.get("silent_pass") and not (p_raw.stdout or p_raw.stderr):
                p_ok = p_shk.returncode == 0 and not p_shk.stdout and not p_shk.stderr
            elif case.get("diagnostic") and p_shk.stdout == "OK\n":
                p_ok = p_shk.returncode == 0
            elif case.get("silent_pass") and p_data and p_data.get("warnings"):
                p_ok = p_shk.returncode == 0 and not p_data.get("errors") and p_data.get("status", "pass") == "pass"
            elif pass_keys:
                p_ok = p_shk.returncode == 0 and bool(p_data and all(k in p_data for k in pass_keys))
            else:
                p_ok = p_shk.returncode == 0 and bool(p_data and p_data.get("status") == "pass")
            p_raw_txt = p_raw.stdout + p_raw.stderr
            raw_matches = case.get("pass_raw_contains", "") in p_raw_txt
            if expected := case.get("pass_totals"):
                totals = (p_data or {}).get("totals", {})
                p_ok = p_ok and all(totals.get(key) == value for key, value in expected.items())
            p_rc_match = p_raw.returncode == p_shk.returncode

            p_raw_tok = tok_count(p_raw_txt)
            p_shk_tok = tok_count(p_shk.stdout)
            p_sav = ((p_raw_tok - p_shk_tok) / p_raw_tok * 100.0) if p_raw_tok > 0 else 0.0

            # 2. Optional failure injection (save original to restore right after)
            injected_path: Path | None = None
            original_content: str | None = None
            if "inject_append" in case:
                inj = case["inject_append"]
                injected_path = work / inj["file"]
                original_content = injected_path.read_text(encoding="utf-8")
                injected_path.write_text(original_content + inj["text"], encoding="utf-8")

            # 3. FAIL run (raw vs shk)
            try:
                f_raw, f_raw_ms = run_case_command(case, case["fail_cmd"], work)
                for bcmd in case.get("between_fail_cmds", []):
                    subprocess.run(bcmd, cwd=str(work), capture_output=True, text=True, timeout=60, check=False)
                f_shk, f_shk_ms = run_case_command(case, [shk, *case["fail_cmd"]], work)
                for bcmd in case.get("between_fail_cmds", []):
                    subprocess.run(bcmd, cwd=str(work), capture_output=True, text=True, timeout=60, check=False)
            finally:
                if injected_path is not None and original_content is not None:
                    injected_path.write_text(original_content, encoding="utf-8")

            f_data = parse_json(f_shk.stdout)
            fail_keys = case.get("fail_keys", ["errors", "failures", "files", "error", "msg"])
            expect_zero = bool(case.get("fail_expect_exit_zero", False))
            if expect_zero:
                f_ok = f_shk.returncode == 0 and bool(f_data and any(k in f_data for k in fail_keys))
            else:
                f_ok = (
                    f_shk.returncode != 0
                    and bool(f_data and (f_data.get("status") == "fail" or any(bool(f_data.get(k)) for k in fail_keys)))
                    and any(bool(f_data.get(k)) for k in fail_keys)
                )
            f_rc_match = f_raw.returncode == f_shk.returncode

            f_raw_txt = f_raw.stdout + f_raw.stderr
            f_raw_tok = tok_count(f_raw_txt)
            f_shk_tok = tok_count(f_shk.stdout)
            f_sav = ((f_raw_tok - f_shk_tok) / f_raw_tok * 100.0) if f_raw_tok > 0 else 0.0

            ok = p_ok and raw_matches and p_rc_match and f_ok and f_rc_match
            details = []
            if not raw_matches:
                details.append(f"PASS native output missing {case['pass_raw_contains']!r}")
            if not p_ok or not p_rc_match:
                details.append(f"PASS err (raw_rc={p_raw.returncode}, shk_rc={p_shk.returncode}): {p_shk.stdout[:180]}")
            if not f_ok or not f_rc_match:
                details.append(f"FAIL err (raw_rc={f_raw.returncode}, shk_rc={f_shk.returncode}): {f_shk.stdout[:180]}")

            results.append(
                {
                    "suite": sid,
                    "ecosystem": eco,
                    "case": cname,
                    "status": "pass" if ok else "fail",
                    "pass_raw_tok": p_raw_tok,
                    "pass_shk_tok": p_shk_tok,
                    "pass_savings_pct": round(p_sav, 1),
                    "pass_ms": [round(p_raw_ms, 1), round(p_shk_ms, 1)],
                    "fail_raw_tok": f_raw_tok,
                    "fail_shk_tok": f_shk_tok,
                    "fail_savings_pct": round(f_sav, 1),
                    "fail_ms": [round(f_raw_ms, 1), round(f_shk_ms, 1)],
                    "fail_sample": f_shk.stdout.strip()[:220],
                    "detail": "; ".join(details),
                }
            )
    finally:
        for tcmd in suite.get("teardown_cmds", []):
            subprocess.run(tcmd, cwd=str(work), capture_output=True, text=True, timeout=60, check=False)

    return results


def main() -> int:
    parser = argparse.ArgumentParser(description="Real OSS corpus battle-test runner for shk")
    parser.add_argument("--corpus", type=Path, default=DEFAULT_CORPUS, help="Path to corpus.json")
    parser.add_argument("--shk", default=shutil.which("shk") or "shk", help="Path to shk binary")
    parser.add_argument("--only", help="Comma-separated suite IDs to run")
    parser.add_argument("--json", action="store_true", help="Print JSON results")
    parser.add_argument("--out", type=Path, help="Write JSON results to file")
    args = parser.parse_args()

    cfg = json.loads(args.corpus.read_text(encoding="utf-8"))
    suites = cfg["suites"]
    only_set = {x.strip() for x in args.only.split(",") if x.strip()} if args.only else None

    all_results: list[dict[str, Any]] = []
    with tempfile.TemporaryDirectory(prefix="shk-corpus-") as td:
        tmp_root = Path(td)
        for s in suites:
            if only_set and s["id"] not in only_set:
                continue
            print(f"==> Running suite: {s['id']} ({s['ecosystem']})...", file=sys.stderr, flush=True)
            all_results.extend(run_suite(s, args.shk, tmp_root))

    if args.out:
        args.out.write_text(json.dumps(all_results, indent=2) + "\n", encoding="utf-8")

    if args.json:
        print(json.dumps(all_results, indent=2))
    else:
        print(f"{'Case':<44} {'St':<5} {'Pass (raw->shk)':<22} {'Fail (raw->shk)'}")
        print("-" * 100)
        for r in all_results:
            st = r["status"]
            if st == "skip":
                print(f"{r['case']:<44} {st:<5} {r['detail']}")
                continue
            p_str = f"{r['pass_raw_tok']}->{r['pass_shk_tok']} ({r['pass_savings_pct']:+.1f}%)"
            f_str = f"{r['fail_raw_tok']}->{r['fail_shk_tok']} ({r['fail_savings_pct']:+.1f}%)"
            print(f"{r['case']:<44} {st:<5} {p_str:<22} {f_str}")
            if r.get("detail"):
                print(f"  !! {r['detail']}")

    return 1 if any(r["status"] == "fail" for r in all_results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
