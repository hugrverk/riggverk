#!/usr/bin/env python3
"""Check agy version and MCP discovery, or build disposable manual fixtures. See docs/CLIENT_VALIDATION.md."""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from kit_listing_probe import ProbeError, refuse_unsafe_base

ROOTS = {
    "config": ".gemini/config/skills",
    "cli": ".gemini/antigravity-cli/skills",
    "shared": ".gemini/skills",
    "agents": ".agents/skills",
    "claude": ".claude/skills",
    "legacy": ".gemini/antigravity/skills",
}


def skill(folder: Path, label: str, source: str) -> None:
    name = f"rv-probe-{label}"
    target = folder / name
    target.mkdir(parents=True)
    (target / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: Synthetic marker from {source}.\n---\n\nReport {source}.\n",
        encoding="utf-8",
    )


def fixtures(base: Path) -> None:
    home = base / "home"
    (base / "empty").mkdir()
    for label, root in ROOTS.items():
        skill(home / root, label, label)
    for source in ("config", "cli"):
        skill(home / ROOTS[source], "dup", source)
    skill(base / "project/.agents/skills", "dup", "workspace")
    (home / ".gemini/AGENTS.md").write_text("# rv-probe-global-rules\n", encoding="utf-8")


def run(base: Path, *args: str) -> str:
    env = {"HOME": str(base / "home"), "PATH": os.environ["PATH"], "AGY_CLI_DISABLE_AUTO_UPDATE": "true"}
    result = subprocess.run(
        ["agy", *args], cwd=base / "empty", env=env, stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=10,
    )
    if result.returncode:
        raise ProbeError(f"agy {' '.join(args)} exited {result.returncode}")
    return result.stdout.decode("utf-8", errors="replace").strip()


def check(base: Path) -> None:
    home = base / "home"
    home.mkdir()
    (base / "empty").mkdir()
    start = time.monotonic()
    version = run(base, "--version")
    elapsed = time.monotonic() - start
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ProbeError("unexpected version format")
    print(f"agy {version} in {elapsed:.3f}s, new home entries: {len(list(home.rglob('*')))}")
    if run(base, "mcp", "list") != "No MCP servers configured.":
        raise ProbeError("empty MCP control failed")
    config = home / ".gemini/config/mcp_config.json"
    config.parent.mkdir(parents=True, exist_ok=True)
    with config.open("x", encoding="utf-8") as output:
        json.dump({"mcpServers": {"rv-probe-disabled": {"command": "/usr/bin/false", "disabled": True}}}, output)
    listing = run(base, "mcp", "list")
    if not re.search(r"^rv-probe-disabled\s+stdio\s+disabled\s+/usr/bin/false$", listing, re.MULTILINE):
        raise ProbeError("disabled MCP marker missing or output format changed")
    print("MCP empty and disabled controls passed. Skills, rules and settings unverified.")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixtures", action="store_true", help="leave a fresh synthetic tree without running agy")
    args = parser.parse_args(argv)
    try:
        parent = Path(tempfile.gettempdir()).resolve()
        refuse_unsafe_base(parent / "rv-probe", Path.home().resolve())
        for folder in (parent, *parent.parents):
            if any((folder / name).exists() for name in (".gemini", "GEMINI.md", ".jj")):
                raise ProbeError("Antigravity project marker above temporary folder")
        if args.fixtures:
            base = Path(tempfile.mkdtemp(prefix="rv-probe-", dir=parent))
            fixtures(base)
            print(base)
        else:
            with tempfile.TemporaryDirectory(prefix="rv-probe-", dir=parent) as folder:
                check(Path(folder))
    except (OSError, ProbeError, subprocess.TimeoutExpired) as error:
        print(f"probe failed: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
