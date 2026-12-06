#!/usr/bin/env python3
"""Text checks on the bundled delegate recipe's Codex commands."""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
RECIPES = REPO_ROOT / "resources" / "default-workspace" / "skills" / "delegate" / "delegate-recipes.md"
FENCED_SH = re.compile(r"```sh\n(.*?)```", re.DOTALL)


class CodexCommandsTest(unittest.TestCase):
    def test_every_codex_command_disables_the_users_mcp_servers(self) -> None:
        # "MCP tools run outside every sandbox ... so a delegate never gets one": the per-server
        # override is per invocation, so the resume command needs it as much as the first run.
        blocks = [block for block in FENCED_SH.findall(RECIPES.read_text(encoding="utf-8")) if "codex exec" in block]
        self.assertGreaterEqual(len(blocks), 2)
        for block in blocks:
            command = next(line.strip() for line in block.splitlines() if "codex exec" in line)
            with self.subTest(command=command):
                self.assertIn("-c 'mcp_servers.<name>.enabled=false'", block)


if __name__ == "__main__":
    unittest.main()
