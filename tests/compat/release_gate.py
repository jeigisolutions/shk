# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = ["tiktoken==0.14.0"]
# ///
"""Prepare, verify, or replay a reviewed SHK release compatibility snapshot."""

from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import json
import platform
import re
import shutil
import sys
import tempfile
from pathlib import Path
from urllib.parse import urlparse

from release_cases import ENCODING, inventory, scenarios, suite
from release_tools import (
    HERE,
    LANES,
    STORED_LOCKS,
    TOOLS,
    check_latest,
    digest,
    provision,
    require,
    resolve,
    run,
)

BASE = HERE / "baselines"
WORK = HERE.parents[1] / "target" / "release-checks"
SNAPSHOT = "snapshot.json"
LOCKS = tuple(STORED_LOCKS.values())
LEGACY_LOCKS = {
    "package-lock.json": STORED_LOCKS["npm"],
    "requirements.txt": STORED_LOCKS["pypi"],
}


def canonical(value):
    """Provide one stable serialization for comparisons."""
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def public_results(rows):
    """Never export raw tool text, local paths, command arguments, or environment data."""
    return {
        name: {
            "exit": d["exit"],
            "tokens": d["tokens"],
            "sha256": hashlib.sha256(
                canonical([d["output"], d["stderr"]]).encode()
            ).hexdigest(),
        }
        for name, d in rows.items()
    }


def portable(data):
    """Block machine paths, credentials and non-public package sources in review files."""
    text = data.replace("\\\\", "\\")
    require(
        not re.search(
            r"(?i)(?:/(?:Users|home|private|var/folders|tmp|opt/hostedtoolcache|runner)/|(?<![a-z])[a-z]:[\\/]|file:|localhost:|127\.0\.0\.1:|_authToken|BEGIN .*PRIVATE KEY)",
            text,
        ),
        "Private or local information in review data",
    )
    for link in re.findall(r'https?://[^\s"<>]+', text):
        url = urlparse(link)
        require(
            not url.username
            and not url.password
            and url.query in ("", "mode=json", "sponsor=1"),
            "Unexpected URL credentials or query",
        )


def save(path, data):
    """Write a review candidate only into a new scratch directory."""
    text = json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    portable(text)
    with path.open("x", encoding="utf-8") as file:
        file.write(text)


def load(path, lane, allow_legacy=False):
    """Verify all review files before using their contents for a replay."""
    data = json.loads((path / SNAPSHOT).read_text(encoding="utf-8"))
    require(data["lane"] == lane, "Incorrect baseline platform")
    valid = (
        (
            {frozenset(LOCKS), frozenset(LEGACY_LOCKS)}
            if allow_legacy
            else {frozenset(LOCKS)}
        )
        if lane == "linux"
        else {frozenset()}
    )
    actual = frozenset(data["locks"])
    require(actual in valid, "Incomplete package locks")
    for name in sorted(actual):
        require(digest(path / name) == data["locks"][name], f"Hash mismatch for {name}")
        portable((path / name).read_text(encoding="utf-8"))
    portable(canonical(data))
    return data


def compare(actual, expected):
    """Require the reviewed set of scenarios, versions, stable outputs and token counts."""
    for key in ("lane", "conditions", "tools", "locks"):
        require(actual[key] == expected[key], f"Review required for {key}")
    a, b = actual["results"], expected["results"]
    require(a and a.keys() == b.keys(), "Missing or additional test results")
    changed = [name for name in a if a[name] != b[name]]
    require(not changed, "Review output or token changes in " + ", ".join(changed))


def conditions(lane):
    """Keep only reproducible, portable test inputs in the reviewed snapshot."""
    return {
        "encoding": ENCODING,
        "tiktoken": importlib.metadata.version("tiktoken"),
        "python": platform.python_version(),
        "runner": {
            "linux": "ubuntu-24.04",
            "windows": "windows-2025",
            "macos": "xcode-27",
        }[lane],
        "locale": "en_US.UTF-8" if lane == "macos" else "C.UTF-8",
        "timezone": "UTC",
        "uv": run(["uv", "--version"], HERE).split()[1],
        "tool_inventory": digest(HERE.parents[1] / "integrations/tools.json"),
        "files": {
            p.name: digest(p)
            for p in sorted(HERE.glob("release_*.*"))
            if p.suffix in (".py", ".json", ".lock")
        },
    }


def execute(args):
    """Run on fresh and prior locks. Only the candidate can satisfy release contracts."""
    inventory()
    lane = args.lane
    require(
        {"linux": "linux", "win32": "windows", "darwin": "macos"}.get(sys.platform)
        == lane,
        "Wrong platform",
    )
    cases = scenarios(lane)
    required = {name for name, t in TOOLS.items() if lane in t["lanes"]}
    require(required and cases, "Empty matrix")
    baseline = BASE / lane
    reviewed = load(baseline, lane) if args.mode != "prepare" else None
    private = Path(tempfile.mkdtemp(dir=WORK, prefix=lane + "-"))
    print(
        "Private evidence under ignored target/release-checks/" + private.name,
        flush=True,
    )
    latest = None
    if args.mode != "replay":
        latest = resolve(lane, private / "sources")
        if reviewed:
            check_latest(reviewed["tools"], latest)
    previous = args.previous
    previous_path = args.previous_baselines / lane if args.previous_baselines else None
    previous_snapshot = (
        load(previous_path, lane, allow_legacy=True)
        if previous_path and (previous_path / SNAPSHOT).exists()
        else None
    )
    if previous_path and not previous_snapshot:
        require(args.bootstrap, "Previous release has no approved baseline")
        print(
            "Initial adoption: no prior tool lock. Comparing both SHK binaries on the current tools."
        )
    stages = [("latest", reviewed, baseline)]
    if previous_snapshot and args.mode != "replay":
        stages.append(("previous", previous_snapshot, previous_path))
    failures = []
    current = None
    for stage, reference, inputs in stages:
        root = private / stage
        root.mkdir()
        locked = reference["tools"] if reference else latest
        require(
            set(locked) == required if stage == "latest" else bool(locked),
            "Incomplete tool lock",
        )
        (root / "locks").mkdir()
        if reference:
            for name in reference["locks"]:
                shutil.copyfile(
                    inputs / name, root / "locks" / LEGACY_LOCKS.get(name, name)
                )
        env, versions = provision(root, locked, not reference)
        (root / "versions.json").write_text(
            json.dumps(versions, indent=2), encoding="utf-8"
        )
        selected = [c for c in cases if c["tool"] in locked]
        for kind, binary in (("candidate", args.shk), ("previous", previous)):
            if not binary:
                continue
            rows, errors = suite(selected, binary, env, root, root / (kind + ".json"))
            print(
                f"{kind} SHK × {stage} tools: {len(rows)} accepted, {len(errors)} mismatches"
            )
            results = public_results(rows)
            (root / (kind + "-results.json")).write_text(
                canonical(results), encoding="utf-8"
            )
            if kind == "previous":
                # Newly supported commands can fail on the older binary by design.
                if stage == "previous":
                    drift = [
                        key
                        for key, prior in reference["results"].items()
                        if results.get(key) != prior
                    ]
                    require(
                        not drift,
                        "Previous baseline failed to reproduce: " + ", ".join(drift),
                    )
                continue
            failures.extend(errors)
            require(
                len(rows) + len(errors) == 2 * len(selected), "Incomplete execution"
            )
            if stage == "latest":
                current = {
                    "lane": lane,
                    "conditions": conditions(lane),
                    "tools": locked,
                    "locks": {p.name: digest(p) for p in (root / "locks").iterdir()},
                    "results": results,
                }
    require(not failures, "Failed contracts: " + ", ".join(failures))
    require(
        current and len(current["results"]) == 2 * len(cases),
        "Incomplete release matrix",
    )
    if reviewed:
        compare(current, reviewed)
    else:
        if (baseline / SNAPSHOT).exists():
            before = load(baseline, lane)
            for name, result in current["results"].items():
                old = before["results"].get(name)
                if old != result:
                    print(
                        f"Review {name} ({old['tokens'] if old else 'new'} → {result['tokens']} normalized tokens)"
                    )
        export = WORK / "review" / lane
        require(
            not export.exists(),
            "Review destination already exists. Move it before preparing another snapshot.",
        )
        for path in (private / "latest" / "locks").iterdir():
            portable(path.read_text(encoding="utf-8"))
        export.mkdir(parents=True)
        for path in (private / "latest" / "locks").iterdir():
            shutil.copyfile(path, export / path.name)
        save(export / SNAPSHOT, current)
        print(
            f"Review {lane} snapshot before committing it to tests/compat/baselines/{lane}/"
        )


def main():
    """Never overwrite the approved baseline or publish raw output to CI logs."""
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("mode", choices=("prepare", "verify", "replay"))
    p.add_argument("--lane", choices=LANES, required=True)
    p.add_argument("--shk", type=Path, required=True)
    p.add_argument("--previous", type=Path)
    p.add_argument("--previous-baselines", type=Path)
    p.add_argument(
        "--bootstrap",
        action="store_true",
        help="Only for the first release after v0.1.3",
    )
    args = p.parse_args()
    args.shk = args.shk.resolve(strict=True)
    if args.mode != "replay":
        require(
            args.previous and args.previous_baselines, "Previous release is required"
        )
        args.previous = args.previous.resolve(strict=True)
    WORK.mkdir(parents=True, exist_ok=True)
    execute(args)


if __name__ == "__main__":
    if sys.argv[1:] == ["test"]:
        import unittest

        unittest.main(module="test_release", argv=[sys.argv[0]])
    else:
        main()
