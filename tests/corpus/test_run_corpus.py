"""Exercise OpenTofu state isolation without requiring an installed provider or CLI."""

import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run_corpus


class ApplyTest(unittest.TestCase):
    """Use a state-writing stand-in for the actual corpus apply fixture."""

    def check_apply(self, no_op: str | None = None) -> str:
        """Run the real case with a simulated no-op or a full apply."""
        suites = json.loads(run_corpus.DEFAULT_CORPUS.read_text())["suites"]
        suite = next(s for s in suites if s["id"] == "tofu-multimodule")
        suite["cases"] = [c for c in suite["cases"] if "apply" in c["pass_cmd"]]
        self.assertEqual(len(suite["cases"]), 1)
        suite["setup_cmds"] = []
        starts = []

        def apply(cmd, cwd):
            """Model a local state file and the injected configuration failure."""
            state = cwd / "terraform.tfstate"
            starts.append(state.exists())
            failing = "nonexistent" in (cwd / "main.tf").read_text()
            if failing:
                output = '{"status":"fail","errors":["invalid path"]}'
            else:
                added = 0 if state.exists() or cmd[0] == no_op else 16
                state.touch()
                output = f"Apply complete! Resources: {added} added, 0 changed, 0 destroyed."
                if cmd[0] == "shk":
                    totals = {"add": added, "change": 0, "destroy": 0}
                    output = json.dumps({"status": "pass", "totals": totals})
            return subprocess.CompletedProcess(cmd, int(failing), output, ""), 1.0

        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.object(run_corpus.shutil, "which", return_value="tofu"),
            patch.object(run_corpus, "run_timed", apply),
        ):
            result = run_corpus.run_suite(suite, "shk", Path(tmp))
        self.assertEqual(starts, [False] * 4)
        return result[0]["status"]

    def test_apply_starts_each_run_with_independent_state(self):
        """Neither native nor wrapped runs can inherit an earlier apply."""
        self.assertEqual(self.check_apply(), "pass")

    def test_successful_no_op_is_rejected(self):
        """Exit code zero cannot hide a missing resource creation."""
        for tool in ("tofu", "shk"):
            with self.subTest(tool=tool):
                self.assertEqual(self.check_apply(tool), "fail")
