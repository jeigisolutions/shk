"""Offline release gate regressions. No network, credentials or installed adapters needed."""

import json
import os
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from release_cases import SUITE, inventory, normalized, scenarios, validate
from release_gate import compare, load, portable, public_results, save
from release_tools import TOOLS, check_latest, resolve_one


class ReleaseTests(unittest.TestCase):
    """Cover source selection, deterministic replay, contracts, privacy and publication."""

    def test_compose_project_name(self):
        """A probe-_xxx or probe-xxx_ directory must never supply the image name."""
        case = next(c for c in scenarios("linux") if c["id"] == "docker-compose")
        compose = SUITE["fixtures"][case["fixture"]]["files"]["compose.yaml"]
        self.assertRegex(compose, r"(?m)^name: [a-z][a-z0-9]*$")

    def test_cmake_shares_the_ctest_lock(self):
        """Resolve the CMake distribution once, including its eventual archive digest."""
        from release_tools import resolve

        tools = {name: TOOLS[name] for name in ("cmake", "ctest")}
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("release_tools.TOOLS", tools),
            patch("release_tools.fetch", side_effect=lambda url, p: p.write_text("{}")) as fetch,
            patch("release_tools.resolve_one", return_value={"version": "4.2.3"}),
        ):
            locked = resolve("linux", Path(tmp) / "sources")
            fetch.assert_called_once()
            locked["ctest"]["sha256"] = "digest"
            self.assertEqual(locked["cmake"], locked["ctest"])

    def test_ctest_uses_distribution_bin_directory(self):
        """A completion script named ctest must never be selected as the runner."""
        import tarfile
        from release_tools import archive

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for folder in ("bin", "share/bash-completion/completions"):
                path = root / "cmake" / folder / "ctest"
                path.parent.mkdir(parents=True)
                path.write_text(folder)

            def fixture(url, dest):
                """Build a local CMake-style archive in place of a network response."""
                with tarfile.open(dest, "w:gz") as bundle:
                    bundle.add(root / "cmake", arcname="cmake")

            env = {"PATH": ""}
            with patch("release_tools.fetch", side_effect=fixture):
                archive(root, env, "ctest", {"url": "cmake.tar.gz"}, True)
            self.assertEqual(
                Path(env["PATH"].split(os.pathsep)[0]), root / "ctest/cmake/bin"
            )

    def test_gradle_release_checksum(self):
        """Keep the upstream checksum and reject snapshots."""
        data = {
            "current": True, "released": True, "snapshot": False,
            "broken": False, "rcFor": "", "version": "9.1.0",
            "downloadUrl": "https://services.gradle.org/distributions/gradle-9.1.0-bin.zip",
            "checksum": "a" * 64,
        }
        row = resolve_one(TOOLS["gradle"], json.dumps(data), "linux")
        self.assertEqual(row["sha256"], data["checksum"])
        data["snapshot"] = True
        with self.assertRaises(ValueError):
            resolve_one(TOOLS["gradle"], json.dumps(data), "linux")

    def test_jdk_and_maven_sources(self):
        """Resolve the Linux JDK and only final Maven releases."""
        data = {
            "prerelease": False,
            "draft": False,
            "tag_name": "jdk-21.0.8+9",
            "assets": [{
                "name": "OpenJDK21U-jdk_x64_linux_hotspot_21.0.8_9.tar.gz",
                "browser_download_url": "https://example.org/jdk.tar.gz",
            }],
        }
        jdk = resolve_one(TOOLS["java"], json.dumps(data), "linux")
        self.assertEqual(jdk["version"], "21.0.8")
        data["tag_name"] = "jdk-21.0.13.1+2"
        patch = resolve_one(TOOLS["java"], json.dumps(data), "linux")
        self.assertEqual(patch["version"], "21.0.13.1")
        for tag in ("jdk-21.0.13-ea+2", "jdk-21.0.13.1.1+2", "jdk-22.0.1+2"):
            data["tag_name"] = tag
            with self.assertRaises(ValueError):
                resolve_one(TOOLS["java"], json.dumps(data), "linux")
        xml = "<version>3.9.9</version><version>4.0.0-rc-3</version>"
        self.assertEqual(resolve_one(TOOLS["mvn"], xml, "linux")["version"], "3.9.9")

    def test_setup_errors_keep_paths_private(self):
        """Only report the dependency category, never the build directory or command output."""
        from release_tools import setup_hint

        self.assertEqual(
            setup_hint(
                "private-path: fatal error: curl/curl.h: No such file or directory"
            ),
            "libcurl headers",
        )
        self.assertNotIn("private-path", setup_hint("failure at private-path"))

    def test_inventory(self):
        """Every tool has a platform and both paths. Removing coverage fails."""
        inventory()
        for lane in ["linux", "macos", "windows"]:
            self.assertTrue(scenarios(lane))
        with (
            patch.dict(
                SUITE, {"cases": [c for c in SUITE["cases"] if c["tool"] != "tsc"]}
            ),
            self.assertRaises(ValueError),
        ):
            inventory()

    def test_feed_order_and_prereleases(self):
        """Ensure feed order, prerelease labels and short Apple versions cannot select the wrong build."""
        data = [
            {"version": "v" + v, "files": ["linux-x64"]}
            for v in ("27.0.0-alpha.1", "26.10.0", "26.9.9")
        ]
        for items in (data, data[::-1]):
            self.assertEqual(
                resolve_one(TOOLS["node"], json.dumps(items), "linux")["version"],
                "26.10.0",
            )
        rss = "<title>Xcode 25 (A12)</title><title>Xcode 25.1 beta (B1)</title><title>Xcode 25.1 (C2)</title>"
        self.assertEqual(resolve_one(TOOLS["xcodebuild"], rss, "macos")["build"], "C2")
        with self.assertRaises(ValueError):
            resolve_one(
                TOOLS["tsc"],
                '{"version":"6.2.0-rc","dist":{"integrity":"x","tarball":"x"}}',
                "linux",
            )

    def test_assets_and_drift(self):
        """Fail on missing assets, changed checksums and disappeared providers."""
        with self.assertRaises(ValueError):
            resolve_one(
                TOOLS["gh"],
                json.dumps(
                    {
                        "tag_name": "v3.2.1",
                        "draft": False,
                        "prerelease": False,
                        "assets": [],
                    }
                ),
                "linux",
            )
        provider = {"go": {"version": "1.0.0", "sha256": "abc"}}
        check_latest(provider, provider)
        for actual in ({}, {"go": {"version": "1.0.1"}}, {"go": {"sha256": "xyz"}}):
            with self.assertRaises(ValueError):
                check_latest(provider, actual)

    def test_contract(self):
        """An empty error array, changed exit, lost message or false pass must block."""
        rule = {
            "shape": "json",
            "equals": {"errors.0.code": "TS123"},
            "contains": ["price"],
        }
        raw = {"exit": 2, "stdout": "price", "stderr": ""}
        good = {**raw, "stdout": '{"errors":[{"code":"TS123","msg":"price"}]}'}
        validate(rule, raw, good)
        for bad in [
            {**good, "exit": 1},
            {**raw, "stdout": '{"status":"pass"}'},
            {**raw, "stdout": '{"errors":[]}'},
            {**raw, "stdout": '{"errors":[{"code":"TS123"}]}'},
        ]:
            with self.assertRaises(ValueError):
                validate(rule, raw, bad)
        with self.assertRaises(ValueError):
            validate({"shape": "native"}, raw, good)
        with self.assertRaises(ValueError):
            validate({"shape": "silent"}, raw, good)

    def test_review(self):
        """All cases, stable output digests and normalized token counts are required."""
        expected = {
            "lane": "linux",
            "conditions": {},
            "tools": {"abc": "1"},
            "locks": {},
            "results": {"sample": {"tokens": 4, "sha256": "x", "exit": 0}},
        }
        compare(deepcopy(expected), expected)
        for key in ("tokens", "sha256", "exit"):
            changed = deepcopy(expected)
            changed["results"]["sample"][key] = "different"
            with self.assertRaises(ValueError):
                compare(changed, expected)
        with self.assertRaises(ValueError):
            compare({**expected, "results": {}}, expected)

    def test_privacy(self):
        """Raw messages and paths must never be embedded in the portable result."""
        row = {
            "exit": 1,
            "output": {"message": "private sentinel"},
            "stderr": "local text",
            "tokens": 25,
        }
        result = public_results({"case": row})
        self.assertEqual(set(result["case"]), {"exit", "tokens", "sha256"})
        self.assertNotIn("private", json.dumps(result))
        for value in (
            "/home/example/a",
            "/Users/example/b",
            r"C:\Users\example\x",
            "file:///local",
            "https://example.org/file?secret=x",
            "https://name:password@example.org",
        ):
            with self.assertRaises(ValueError):
                portable(json.dumps(value))
        portable(json.dumps(TOOLS))

    def test_replay_does_not_replace_baselines(self):
        """The review file is create-only and lockfiles are mandatory when applicable."""
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            path = folder / "snapshot.json"
            save(path, {"lane": "linux", "locks": {}})
            with self.assertRaises(FileExistsError):
                save(path, {})
            with self.assertRaises(ValueError):
                load(folder, "linux")

    def test_lockfiles_avoid_dependency_graph_names_and_accept_legacy_prior(self):
        """Current Linux baselines require non-manifest lock names; prior tags accept v0.1.5 names."""
        from release_tools import digest

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            current = root / "current"
            current.mkdir()
            for name, body in (
                ("npm-tools.lock", '{"lockfileVersion": 3}\n'),
                ("pypi-wheels.lock", "ruff==0.15.0 --hash=sha256:abc\n"),
            ):
                (current / name).write_text(body, encoding="utf-8")
            save(
                current / "snapshot.json",
                {
                    "lane": "linux",
                    "locks": {
                        name: digest(current / name)
                        for name in ("npm-tools.lock", "pypi-wheels.lock")
                    },
                },
            )
            self.assertEqual(
                set(load(current, "linux")["locks"]),
                {"npm-tools.lock", "pypi-wheels.lock"},
            )

            legacy = root / "legacy"
            legacy.mkdir()
            for name, body in (
                ("package-lock.json", '{"lockfileVersion": 3}\n'),
                ("requirements.txt", "ruff==0.15.0 --hash=sha256:abc\n"),
            ):
                (legacy / name).write_text(body, encoding="utf-8")
            save(
                legacy / "snapshot.json",
                {
                    "lane": "linux",
                    "locks": {
                        name: digest(legacy / name)
                        for name in ("package-lock.json", "requirements.txt")
                    },
                },
            )
            with self.assertRaisesRegex(ValueError, "Incomplete package locks"):
                load(legacy, "linux")
            self.assertEqual(
                set(load(legacy, "linux", allow_legacy=True)["locks"]),
                {"package-lock.json", "requirements.txt"},
            )
            if os.name != "nt":
                from release_gate import BASE

                self.assertEqual(
                    set(load(BASE / "linux", "linux")["locks"]),
                    {"npm-tools.lock", "pypi-wheels.lock"},
                )

    def test_normalization(self):
        """Keep line numbers, source IDs and messages while removing volatile values."""
        work = Path("scratch") / "probe"
        row = {
            "file": str(work) + "/a.ts",
            "line": 42,
            "duration_s": 1.2,
            "msg": "41 != 42",
        }
        self.assertEqual(
            normalized(row, work),
            {"file": "<work>/a.ts", "line": 42, "duration_s": 0, "msg": "41 != 42"},
        )

    def test_publication_is_gated(self):
        """The publish job cannot proceed on a build alone or merge arbitrary evidence."""
        release = (
            Path(__file__).resolve().parents[2] / ".github/workflows/release.yml"
        ).read_text()
        self.assertIn("needs: [build, compatibility]", release)
        self.assertIn("uses: ./.github/workflows/compat.yml", release)
        self.assertIn("pattern: shk-*", release)

    @unittest.skipIf(os.name == "nt", "npm provisioning runs on Linux")
    def test_select_npm(self):
        """Both distributions can claim pyright, so check the declared binary under each owner."""
        from release_tools import select_npm

        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for name in ("pyright", "basedpyright"):
                pkg = root / "node_modules" / name
                pkg.mkdir(parents=True)
                (pkg / "index.js").write_text(name)
                (pkg / "package.json").write_text(
                    json.dumps(
                        {
                            "name": name,
                            "version": "1.0.0",
                            "bin": {"pyright": "index.js", name: "index.js"},
                        }
                    )
                )
            selected = select_npm(
                root,
                {name: {"version": "1.0.0"} for name in ("pyright", "basedpyright")},
            )
            for name in ("pyright", "basedpyright"):
                self.assertEqual((selected / name).read_text(), name)

    def test_prepare_verify_and_locked_replay(self):
        """Exercise all gate phases with isolated workspaces and check that drift fails before installation."""
        import argparse

        import release_gate as gate

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            args = argparse.Namespace(
                lane="windows",
                mode="prepare",
                previous_baselines=root / "prior",
                previous="old",
                shk="new",
                bootstrap=True,
            )
            data = {"go": {"version": "1.27.0", "sha256": "abc"}}
            accepted = {
                "pass": {"exit": 0, "tokens": 1, "output": "OK", "stderr": ""},
                "fail": {"exit": 2, "tokens": 2, "output": "oops", "stderr": ""},
            }
            with (
                patch.object(gate, "WORK", root),
                patch.object(gate, "BASE", root / "review"),
                patch.object(gate.sys, "platform", "win32"),
                patch.object(gate, "scenarios", return_value=[{"tool": "go"}]),
                patch.object(gate, "resolve", return_value=data) as resolver,
                patch.object(gate, "provision", return_value=({}, {})) as installer,
                patch.object(gate, "suite", return_value=(accepted, {})) as runner,
            ):
                gate.execute(args)
                args.mode = "verify"
                args.previous_baselines = root / "review"
                args.bootstrap = False
                runner.reset_mock()
                gate.execute(args)
                self.assertEqual(runner.call_count, 4)
                args.mode = "replay"
                args.previous = None
                resolver.reset_mock()
                gate.execute(args)
                resolver.assert_not_called()
                args.mode = "verify"
                args.previous = "old"
                installer.reset_mock()
                resolver.return_value = {"go": {"version": "1.27.1"}}
                with self.assertRaisesRegex(ValueError, "Upstream drift"):
                    gate.execute(args)
                installer.assert_not_called()
