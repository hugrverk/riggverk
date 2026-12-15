"""Check the Antigravity fixtures and controls without starting a client."""

import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import antigravity_probe as probe  # noqa: E402


class AntigravityProbeTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name)

    def test_distinct_locations_and_collision(self):
        probe.fixtures(self.base)
        home = self.base / "home"
        for label, root in probe.ROOTS.items():
            marker = home / root / f"rv-probe-{label}/SKILL.md"
            self.assertIn(f"name: rv-probe-{label}\n", marker.read_text())
        descriptions = {path.read_text().splitlines()[2] for path in self.base.rglob("rv-probe-dup/SKILL.md")}
        self.assertEqual(descriptions, {f"description: Synthetic marker from {s}." for s in ("config", "cli", "workspace")})
        self.assertTrue((home / ".gemini/AGENTS.md").exists())
        self.assertEqual(list((self.base / "empty").iterdir()), [])

    def test_uses_only_synthetic_home_and_no_prompt(self):
        def fake_run(argv, **kwargs):
            self.assertEqual(kwargs["cwd"], self.base / "empty")
            self.assertEqual(kwargs["env"], {
                "HOME": str(self.base / "home"), "PATH": os.environ["PATH"], "AGY_CLI_DISABLE_AUTO_UPDATE": "true",
            })
            if argv == ["agy", "--version"]:
                data = b"1.5.30"
            else:
                self.assertEqual(argv, ["agy", "mcp", "list"])
                path = self.base / "home/.gemini/config/mcp_config.json"
                data = b"rv-probe-disabled stdio disabled /usr/bin/false" if path.exists() else b"No MCP servers configured."
            return subprocess.CompletedProcess(argv, 0, stdout=data)

        with mock.patch.object(subprocess, "run", side_effect=fake_run) as run, contextlib.redirect_stdout(io.StringIO()):
            probe.check(self.base)
        self.assertEqual(run.call_count, 3)

    def test_rejects_unexpected_or_missing_marker_without_echoing_output(self):
        responses = ["1.5.30", "No MCP servers configured.", "unexpected"]
        with (
            mock.patch.object(probe, "run", side_effect=responses),
            contextlib.redirect_stdout(io.StringIO()),
            self.assertRaisesRegex(probe.ProbeError, "^disabled MCP marker missing or output format changed$"),
        ):
            probe.check(self.base)


if __name__ == "__main__":
    unittest.main()
