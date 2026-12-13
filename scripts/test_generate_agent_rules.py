#!/usr/bin/env python3
"""A harness can leave routing bullets out of its copy of the shared rules."""

from __future__ import annotations

import importlib.util
import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location("generate_agent_rules", ROOT / "scripts/generate-agent-rules.py")
assert SPEC and SPEC.loader
rules = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rules)

CORE = (
    "# Rules\n\n## Skill routing\nIntro with `docs/SKILLS.md`.\n"
    "- Bugs: `diagnose`.\n- Tests: `tdd`.\n- Red CI: `ci-triage`, which hands over to diagnosis.\n\n"
    "## Scope\n- Never `tdd` here.\n"
)


class OmitRouting(unittest.TestCase):
    def test_an_empty_list_changes_nothing(self) -> None:
        self.assertEqual(rules.omit_routing(CORE, [], "x"), CORE)

    def test_only_the_named_bullets_of_the_section_go(self) -> None:
        out = rules.omit_routing(CORE, ["diagnose", "tdd"], "x")
        self.assertNotIn("- Bugs:", out)
        self.assertNotIn("- Tests:", out)
        self.assertIn("## Skill routing\nIntro with `docs/SKILLS.md`.\n- Red CI: `ci-triage`", out)
        self.assertIn("## Scope\n- Never `tdd` here.\n", out)

    def test_an_entry_without_a_bullet_fails(self) -> None:
        with self.assertRaises(SystemExit):
            rules.omit_routing(CORE, ["handoff"], "x")

    def test_a_list_that_empties_the_section_fails(self) -> None:
        with self.assertRaises(SystemExit):
            rules.omit_routing(CORE, ["diagnose", "tdd", "ci-triage"], "x")

    def test_a_repeated_entry_fails(self) -> None:
        with self.assertRaises(SystemExit):
            rules.omit_routing(CORE, ["tdd", "tdd"], "x")


class ShippedManifest(unittest.TestCase):
    def test_only_claude_omits_and_keeps_explicit_routes(self) -> None:
        manifest = json.loads((rules.MANIFEST_PATH).read_text(encoding="utf-8"))
        omitting = [name for name, h in manifest["harnesses"].items() if h.get("omit_routing")]
        self.assertEqual(omitting, ["claude"])
        outputs = rules.generated_outputs(manifest)
        claude = outputs[rules.WS_ROOT / "templates/sync/claude-rules.md"]
        codex = outputs[rules.WS_ROOT / "templates/sync/codex-rules.md"]
        section = claude.split("## Skill routing\n", 1)[1].split("\n## ", 1)[0]
        bullets = [line for line in section.splitlines() if line.startswith("- ")]
        expected = (
            "minimal-implementation", "ci-triage", "pr-workflow", "diagnose", "zoom-out",
            "browser-qa", "journey-qa", "security-review", "current-docs", "release-check",
        )
        self.assertEqual(len(bullets), len(expected))
        for name in expected:
            self.assertIn(f"`{name}`", section)
        self.assertIn("`diagnose`", codex.split("## Skill routing\n", 1)[1].split("\n## ", 1)[0])


if __name__ == "__main__":
    unittest.main()
