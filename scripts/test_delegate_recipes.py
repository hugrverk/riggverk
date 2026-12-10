#!/usr/bin/env python3
"""Text checks on the bundled delegate recipe's Codex commands."""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SKILLS = REPO_ROOT / "resources" / "default-workspace" / "skills"
RECIPES = SKILLS / "delegate" / "delegate-recipes.md"
# Every file with a Codex command that may write: the delegate recipes and the two Codex implementers.
WRITE_COMMAND_FILES = (
    RECIPES,
    SKILLS / "adversarial-implementation" / "SKILL.md",
    SKILLS / "adversarial-test" / "SKILL.md",
)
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

    def test_every_codex_write_command_has_its_own_temp_folder(self) -> None:
        # The workspace-write sandbox otherwise lets the run write everywhere under $TMPDIR and /tmp, which is where
        # the other slices' worktrees and the lead's briefs and proof scripts are.
        for path in WRITE_COMMAND_FILES:
            blocks = [
                block
                for block in FENCED_SH.findall(path.read_text(encoding="utf-8"))
                if "codex exec" in block and "workspace-write" in block
            ]
            self.assertTrue(blocks, path.name)
            for block in blocks:
                with self.subTest(file=str(path.relative_to(SKILLS)), block=block.splitlines()[0]):
                    self.assertIn('TMPDIR="<T>/tmp"', block)
                    self.assertIn("-c 'sandbox_workspace_write.exclude_slash_tmp=true'", block)

    def test_the_antigravity_command_never_runs_unattended_modes(self) -> None:
        # `auto` and the skip flag approve what the settings file would refuse, and without the agent's tool list the
        # run keeps its subagents, web and MCP tools.
        text = RECIPES.read_text(encoding="utf-8")
        blocks = [block for block in FENCED_SH.findall(text) if "agy " in block]
        self.assertEqual(len(blocks), 1)
        block = blocks[0]
        self.assertIn("--agent delegate-worker", block)
        self.assertIn("--mode accept-edits", block)
        self.assertIn('--settings "<T>/settings.json"', block)
        self.assertIn("< /dev/null", block)
        self.assertNotIn("--mode auto", block)
        self.assertNotIn("--dangerously-skip-permissions", block)
        settings = text.split("`<T>/settings.json`, the settings for this run only:", 1)[1].split("```sh", 1)[0]
        for rule in ('"mcp(*)"', '"command(git commit)"', '"write_file(.agents)"', '"useG1Credits":false'):
            self.assertIn(rule, settings)
        self.assertNotIn('"command(git diff)"', settings)

    def test_the_codex_critic_refuses_work_that_carries_codex_config(self) -> None:
        text = (SKILLS / "adversarial-review" / "critic-recipes.md").read_text(encoding="utf-8")
        self.assertIn('git -C "<repo-root>" diff --name-only <base> -- .codex', text)
        self.assertIn('git -C "<repo-root>" status --porcelain -- .codex', text)


if __name__ == "__main__":
    unittest.main()
