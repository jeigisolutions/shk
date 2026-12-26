"""Run native and wrapped commands from identical inputs and preserve both streams."""

from __future__ import annotations

import json
import re
import subprocess
import tempfile
from pathlib import Path

import tiktoken
from release_services import local_service
from release_tools import HERE, LANES, TOOLS, executable, require, run

SUITE = json.loads((HERE / "release_cases.json").read_text())
ENCODING = "o200k_base"


def inventory():
    """Reject uncovered adapters and empty or duplicate scenarios."""
    tools = json.loads((HERE.parents[1] / "integrations/tools.json").read_text())[
        "tools"
    ]
    required = {b for group in tools for b in group["binaries"]}
    require(required <= TOOLS.keys(), f"Missing providers: {required - TOOLS.keys()}")
    cases = SUITE["cases"]
    require(len({c["id"] for c in cases}) == len(cases), "Duplicate scenario")
    for c in cases:
        require(c["cmd"][0] in required and c["fixture"] in SUITE["fixtures"], c["id"])
        require(c["pass"]["shape"] and c["fail"]["shape"], c["id"])
    covered = {name for c in cases for name in [c["tool"], *c.get("also", [])]}
    require(
        covered == TOOLS.keys(), f"Provider/case mismatch: {covered ^ TOOLS.keys()}"
    )
    for name, t in TOOLS.items():
        require(t["lanes"] and set(t["lanes"]) <= set(LANES), name)


def scenarios(lane):
    """Return all required tests for one supported runner."""
    return [c for c in SUITE["cases"] if lane in TOOLS[c["tool"]]["lanes"]]


def init(work, case, mode, env):
    """Materialize inputs and check setup before introducing failures."""
    data = SUITE["fixtures"][case["fixture"]]
    for phase in (data, case, case[mode]):
        for file, text in phase.get("files", {}).items():
            path = work / file
            require(path.resolve().is_relative_to(work), file)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
        for cmd in phase.get("setup", []):
            run(cmd, work, env)


def invoke(work, argv, env, enc):
    """Capture streams separately and count exactly the text an agent receives."""
    p = subprocess.run(
        executable(argv, env),
        cwd=work,
        env=env,
        capture_output=True,
        timeout=300,
        check=False,
    )
    out, err = p.stdout.decode(), p.stderr.decode()
    return {
        "exit": p.returncode,
        "stdout": out,
        "stderr": err,
        "tokens": len(enc.encode_ordinary(out + err)),
    }


def normalized(value, work):
    """Replace only volatile paths, timing fields, local API ports and generated IDs."""
    if isinstance(value, dict):
        return {
            k: (
                "<image>"
                if k == "image" and isinstance(v, str) and v.startswith("sha256:")
                else normalized(v, work)
            )
            if k not in ("duration_s", "elapsed_s")
            else 0
            for k, v in value.items()
        }
    if isinstance(value, list):
        return [normalized(v, work) for v in value]
    if isinstance(value, str):
        text = value.replace(str(work), "<work>").replace(str(work.parent), "<scratch>")
        text = re.sub(r"\b[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}\b", "<uuid>", text)
        text = re.sub(r"checksum of ref [^ ]+: ", "checksum of ref <ref>: ", text)
        return re.sub(r"127\.0\.0\.1:\d+", "127.0.0.1:<port>", text)
    return value


def validate(rule, native, wrapped):
    """Check semantic markers and leaf values in addition to exit parity."""
    require(native["exit"] == wrapped["exit"], "Exit mismatch")
    out = wrapped["stdout"]
    shape = rule["shape"]
    if shape == "native":
        require(
            all(native[k] == wrapped[k] for k in ("stdout", "stderr")),
            "Changed passthrough",
        )
        return out
    if shape == "silent":
        require(not out and not wrapped["stderr"], "Expected silence")
        return out
    if shape == "ok":
        require(out.strip() == "OK", "Expected OK")
        return out
    require(shape == "json", "Unknown contract")
    parsed = json.loads(out)
    require(isinstance(parsed, dict) and parsed, "Empty JSON")
    require(not wrapped["exit"] or parsed.get("status") != "pass", "False pass")
    for marker in rule.get("contains", []):
        require(marker in out, f"Missing {marker}")
    for key, expected in rule.get("equals", {}).items():
        value = parsed
        for part in key.split("."):
            value = value[int(part)] if isinstance(value, list) else value[part]
        require(value == expected, f"{key} expected {expected}, got {value}")
    return parsed


def exercise(case, mode, shk, env, root, enc, record):
    """Run each command with fresh state. Keep even mismatching evidence for review."""
    argv = case.get("failCmd", case["cmd"]) if mode == "fail" else case["cmd"]
    record.update(command=argv)
    for name, prefix in (("native", []), ("shk", [str(shk)])):
        with tempfile.TemporaryDirectory(dir=root, prefix="probe-") as tmp:
            work = Path(tmp)
            if case.get("api") == "npm":
                # npm uses the project directory name in its Depended by column.
                work = work / "probe"
                work.mkdir()
            local = dict(
                env,
                GIT_AUTHOR_NAME="Fixture",
                GIT_AUTHOR_EMAIL="test@example.org",
                GIT_COMMITTER_NAME="Fixture",
                GIT_COMMITTER_EMAIL="test@example.org",
                GIT_AUTHOR_DATE="2025-01-01T00:00:00Z",
                GIT_COMMITTER_DATE="2025-01-01T00:00:00Z",
                CARGO_NET_OFFLINE="true",
                GOPROXY="off",
                TF_IN_AUTOMATION="1",
                TF_INPUT="0",
                ANSIBLE_NOCOLOR="1",
                ANSIBLE_LOCAL_TEMP=str(work / ".ansible-tmp"),
            )
            init(work, case, mode, local)
            with local_service(case.get("api"), work, local, mode == "fail"):
                record[name] = invoke(work, prefix + argv, local, enc)
            record[name]["normalized"] = normalized(
                {k: record[name][k] for k in ("stdout", "stderr")}, work
            )
    native, wrapped = record["native"], record["shk"]
    expected = 0 if mode == "pass" else case.get("failExit")
    require(
        native["exit"] == expected if expected is not None else native["exit"] > 0,
        f"Unexpected native exit {native['exit']}",
    )
    parsed = validate(case[mode], native, wrapped)
    clean = normalized(parsed, work)
    return {
        "exit": wrapped["exit"],
        "output": clean,
        "stderr": wrapped["normalized"]["stderr"],
        "tokens": len(
            enc.encode_ordinary(
                (
                    clean
                    if isinstance(clean, str)
                    else json.dumps(
                        clean, sort_keys=True, ensure_ascii=False, separators=(",", ":")
                    )
                    + "\n"
                )
                + wrapped["normalized"]["stderr"]
            )
        ),
    }


def suite(cases, shk, env, root, evidence):
    """Collect all failures instead of allowing a green run with skipped cases."""
    enc = tiktoken.get_encoding(ENCODING)
    results, failures, records = {}, {}, {}
    for case in cases:
        for mode in ("pass", "fail"):
            key = case["id"] + "." + mode
            record = records[key] = {}
            try:
                results[key] = exercise(case, mode, shk, env, root, enc, record)
            except (
                ValueError,
                TypeError,
                KeyError,
                IndexError,
                OSError,
                subprocess.SubprocessError,
            ) as e:
                failures[key] = record["failure"] = str(e)
                print(f"Contract failed: {key}", flush=True)
    evidence.write_text(
        json.dumps(records, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return results, failures
