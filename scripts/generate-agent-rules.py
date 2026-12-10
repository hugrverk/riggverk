#!/usr/bin/env python3
"""Compose harness rule sync files from shared core + harness appendices.

Option B: templates/global-agent-rules.md remains the editable shared core.
Harness-specific text lives in templates/rules/<harness>.md only.
A harness may also leave out routing bullets of the core (omit_routing in the manifest).

Usage:
  python3 scripts/generate-agent-rules.py --check
  python3 scripts/generate-agent-rules.py --write
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WS_ROOT = REPO_ROOT / "resources" / "default-workspace"
MANIFEST_PATH = WS_ROOT / "metadata" / "rules-adapters.json"


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    sys.exit(1)


def load_manifest() -> dict:
    if not MANIFEST_PATH.is_file():
        fail(f"missing manifest: {MANIFEST_PATH}")
    return json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))


def read_text(path: Path) -> str:
    if not path.is_file():
        fail(f"missing file: {path}")
    return path.read_text(encoding="utf-8")


def strip_leading_title(markdown: str) -> str:
    lines = markdown.splitlines()
    if lines and lines[0].startswith("# "):
        lines = lines[1:]
        while lines and not lines[0].strip():
            lines = lines[1:]
    return "\n".join(lines).strip()


def compose_shared(core: str, appendix: str) -> str:
    core_text = core.rstrip() + "\n"
    appendix_text = appendix.strip()
    if not appendix_text:
        return core_text if core_text.endswith("\n") else core_text + "\n"
    return core_text + "\n" + appendix_text + "\n"


def compose_cursor(core: str, appendix: str, title: str) -> str:
    body = strip_leading_title(core)
    appendix_text = appendix.strip()
    parts = [f"# {title}", "", appendix_text, "", body]
    return "\n".join(parts).rstrip() + "\n"


ROUTING_HEADING = "## Skill routing"
BACKTICK_NAME_RE = re.compile(r"`([a-z0-9][a-z0-9-]*)`")


def omit_routing(core: str, omit: list[str], harness_name: str) -> str:
    """`core` without the `## Skill routing` bullets that name a skill in `omit`.

    A harness whose own skill descriptions already route as well as the bullet does (measured, see
    the manifest's note for that harness) leaves the bullet out. The heading, the intro paragraph
    and every other bullet stay, so the app's pack-routing splice and disabled-skill filter find
    the section as before. An entry that matches no bullet, or a list that empties the section,
    fails the run.
    """
    if not omit:
        return core
    if len(set(omit)) != len(omit):
        fail(f"{harness_name}: omit_routing lists a skill twice")
    lines = core.split("\n")
    starts = [index for index, line in enumerate(lines) if line.rstrip() == ROUTING_HEADING]
    if len(starts) != 1:
        fail(f"core: expected one '{ROUTING_HEADING}' section, found {len(starts)}")
    end = len(lines)
    for index in range(starts[0] + 1, len(lines)):
        if lines[index].startswith("#"):
            end = index
            break
    wanted = set(omit)
    matched: set[str] = set()
    kept: list[str] = []
    bullets_left = 0
    for index, line in enumerate(lines):
        if starts[0] < index < end and line.startswith("- "):
            named = wanted.intersection(BACKTICK_NAME_RE.findall(line))
            if named:
                matched.update(named)
                continue
            bullets_left += 1
        kept.append(line)
    missing = sorted(wanted - matched)
    if missing:
        fail(f"{harness_name}: omit_routing names no '{ROUTING_HEADING}' bullet: {', '.join(missing)}")
    if not bullets_left:
        fail(f"{harness_name}: omit_routing leaves '{ROUTING_HEADING}' without bullets")
    return "\n".join(kept)


def generated_outputs(manifest: dict) -> dict[Path, str]:
    core_rel = manifest.get("core")
    if not core_rel:
        fail("manifest missing core path")
    core = read_text(WS_ROOT / core_rel)
    outputs: dict[Path, str] = {}
    harnesses = manifest.get("harnesses", {})
    for harness_name, harness in harnesses.items():
        appendix = read_text(WS_ROOT / harness["appendix"])
        out = WS_ROOT / harness["output"]
        title = harness.get("title")
        harness_core = omit_routing(core, harness.get("omit_routing", []), harness_name)
        if harness_name == "cursor" and title:
            content = compose_cursor(harness_core, appendix, title)
        else:
            content = compose_shared(harness_core, appendix)
        outputs[out] = content
    return outputs


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--check", action="store_true")
    group.add_argument("--write", action="store_true")
    args = parser.parse_args()

    manifest = load_manifest()
    outputs = generated_outputs(manifest)
    stale: list[str] = []

    for path, expected in sorted(outputs.items()):
        rel = path.relative_to(REPO_ROOT)
        if not path.exists():
            stale.append(f"missing {rel}")
            continue
        actual = path.read_text(encoding="utf-8")
        if actual != expected:
            stale.append(f"stale {rel}")

    if args.write:
        for path, content in outputs.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8", newline="\n")
        print(f"wrote {len(outputs)} composed rule files")
        if stale:
            print("updated:", ", ".join(stale))
        sys.exit(0)

    if stale:
        print("FAIL: composed rule files are stale:", file=sys.stderr)
        for item in stale:
            print(f"  - {item}", file=sys.stderr)
        print("Run: python3 scripts/generate-agent-rules.py --write", file=sys.stderr)
        sys.exit(1)

    print(f"PASS: {len(outputs)} composed rule files are current")


if __name__ == "__main__":
    main()
