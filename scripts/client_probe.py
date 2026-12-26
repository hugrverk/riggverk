"""Internal worker for client_compatibility.py. Run only inside its sandbox."""

from __future__ import annotations

import contextlib
import io
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import antigravity_probe as agy  # noqa: E402
import kit_listing_probe as kit  # noqa: E402
import validate_opencode_permissions as permissions  # noqa: E402


def matches_version(raw: str, expected: str) -> bool:
    # Match the first version token, including Copilot's sentence-ending period.
    for token in raw.split():
        value = token.removeprefix("v").removesuffix(".")
        if re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+].+)?", value):
            return value == expected
    return False


def project_rules(client: str, binary: str, base: Path) -> bool:
    box = kit.Sandbox(base, "hierarchy", False, kit.KIT_SKILLS, {})
    root = box.cwd
    (root / ".git").mkdir()
    box.cwd = root / "apps/web"
    box.cwd.mkdir(parents=True)
    for i, folder in enumerate([root, root / "apps", box.cwd]):
        (folder / "AGENTS.md").write_text(f"Fixture rv-rule-{i}.\n")
    (box.cwd / "AGENTS.override.md").write_text("Fixture rv-rule-3.\n")
    if client == "codex":
        output = box.run([binary, "debug", "prompt-input", "-c", f'model="{kit.CODEX_DEFAULT_MODEL}"', "probe"])
        return re.findall(r"rv-rule-(\d)", output) == ["0", "1", "3"]

    def context() -> str:
        output = box.run([binary, "-p", "/context", "--output-format", "json", "--model", kit.CLAUDE_DEFAULT_MODELS[0]])
        kit.parse_claude_context(output, {})  # checks zero turns and zero cost
        return json.loads(output)["result"]

    fallback = context()
    claude = box.cwd / "CLAUDE.md"
    claude.write_text("Fixture.\n")
    preferred = context()
    claude.write_text("@AGENTS.md\n")
    imported = context()
    return (fallback.count("AGENTS.md") == 3 and "AGENTS.override.md" not in fallback
            and "CLAUDE.md" in preferred and "AGENTS.md" not in preferred
            and "CLAUDE.md" in imported and imported.count("AGENTS.md") == 1)


def folder_priority(client: str, binary: str, base: Path) -> bool:
    own = {"copilot": ".copilot", "pi": ".pi/agent", "kilo": ".kilo"}[client]
    args = {"copilot": ["skill", "list"], "pi": ["--mode", "rpc", "--no-session", "--no-extensions", "--no-mcp"],
            "kilo": ["debug", "skill"]}[client]

    def names(case: str, **extra: str) -> set[str]:
        box = kit.Sandbox(base, case, False, kit.KIT_SKILLS, {})
        for source, folder in [("own", own), ("agents", ".agents"), ("claude", ".claude")]:
            if case == "shared" and source == "own":
                continue
            name = "rv-" + ("same" if case in ("duplicate", "shared") else source)
            target = box.home / folder / "skills" / name
            target.mkdir(parents=True)
            (target / "SKILL.md").write_text(f"---\nname: {name}\ndescription: Check rv-origin-{source}.\n---\nFixture.\n")
        # Use a regular file for Kilo, which can truncate output on pipes.
        with tempfile.TemporaryFile() as output:
            result = subprocess.run([binary, *args], env={**box.env(), **extra}, cwd=box.cwd,
                                    input=b'{"type":"get_commands"}\n' if client == "pi" else b"",
                                    stdout=output, stderr=subprocess.DEVNULL, timeout=60)
            if result.returncode:
                raise kit.ProbeError("folder listing failed")
            output.seek(0)
            return set(re.findall(r"rv-origin-(own|agents|claude)", output.read().decode()))

    all_sources = {"agents", "own", "claude"} if client == "kilo" else {"agents", "own"}
    if names("separate") != all_sources or names("duplicate") != {"own"}:
        return False
    return client != "kilo" or (
        names("shared") == {"agents"}
        and names("no-claude", KILO_DISABLE_CLAUDE_CODE_SKILLS="true") == {"agents", "own"}
        and names("no-external", KILO_DISABLE_EXTERNAL_SKILLS="true") == {"own"}
    )


def opencode_project(binary: str, base: Path) -> bool:
    """Check nested folder priority separately from the kit's global priority control."""
    box = kit.Sandbox(base, "opencode-project", False, kit.KIT_SKILLS, {})
    root = box.cwd
    (root / ".git").mkdir()
    box.cwd = root / "apps/web"
    expected = {}
    for label, folder in [
        ("root", root / ".agents"),
        ("web", box.cwd / ".agents"),
        ("config", box.home / ".config/opencode"),
        ("native", box.cwd / ".opencode"),
    ]:
        ids = ["rv-" + label, "rv-all"]
        if label != "native":
            ids.append("rv-config-over-shared")
        if label in ("root", "web"):
            ids.append("rv-nested")
        for name in ids:
            path = folder / "skills" / name / "SKILL.md"
            path.parent.mkdir(parents=True)
            path.write_text(f"---\nname: {name}\ndescription: Check {label} priority.\n---\nFixture.\n")
            expected[name] = path
    paths = [Path(row["location"]) for row in json.loads(kit.opencode2_skills(binary, box))]
    return all([p for p in paths if p.parent.name == name] == [path] for name, path in expected.items())


def run(client: str, expected: str) -> dict[str, str]:
    base = Path(tempfile.gettempdir()).resolve()
    kit.refuse_unsafe_base(base / "fixture", Path.home().resolve())
    binary = str(base.parent / "bin" / ("agy" if client == "antigravity" else client))
    results = {}

    def record(name, check):
        try:
            results[name] = "pass" if check() else "fail"
        except (kit.ProbeError, permissions.CrossCheckError, subprocess.SubprocessError, OSError, ValueError, KeyError):
            results[name] = "invalid"

    def check_version():
        box = kit.Sandbox(base, "version", False, kit.KIT_SKILLS, {})
        raw = box.run([binary, "--version"], {"AGY_CLI_DISABLE_AUTO_UPDATE": "true"})
        return matches_version(raw, expected)

    def listing():
        report = kit.Report()
        kit.run_probe((client,), kit.KIT_SKILLS, report)
        return not report.failures

    def check_permissions():
        actual, agents = permissions.resolve_v2_agents(binary)
        errors, count = permissions.v2_crosscheck_errors(agents)
        return actual == expected and not errors and count > 0

    record("version", check_version)
    if results["version"] != "pass":
        return results
    if client in kit.HARNESSES:
        record("listing", listing)
    if client in ("claude", "codex"):
        record("rules", lambda: project_rules(client, binary, base))
    if client in ("copilot", "pi", "kilo"):
        record("folders", lambda: folder_priority(client, binary, base))
    if client == "opencode":
        record("folders", lambda: opencode_project(binary, base))
        record("permissions", check_permissions)
    if client == "antigravity":
        record("mcp", lambda: agy.main([]) == 0)
    return results


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in (*kit.HARNESSES, "pi", "copilot", "antigravity"):
        sys.exit(2)
    if sys.platform != "darwin" or not sys.flags.isolated or not Path.cwd().parent.name.startswith("rv-compat-"):
        sys.exit(2)
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        checks = run(*sys.argv[1:])
    print(json.dumps(checks))
