#!/usr/bin/env python3
"""Compare public releases to checked versions. Only --probe runs pinned macOS arm64 clients."""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import platform
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PINS = ROOT / "scripts/client-pins.json"
CASK = "https://formulae.brew.sh/api/cask/antigravity-cli.json"
# Fixed upstreams and archive members. Release metadata never selects a program or a URL.
GITHUB = {
    "claude": ("anthropics/claude-code", "claude-darwin-arm64.tar.gz", "claude"),
    "codex": ("openai/codex", "codex-aarch64-apple-darwin.tar.gz", "codex-aarch64-apple-darwin"),
    "opencode": ("anomalyco/opencode", "opencode-darwin-arm64.zip", "opencode"),
    "copilot": ("github/copilot-cli", "copilot-darwin-arm64.tar.gz", "copilot"),
    "pi": ("earendil-works/pi", "pi-darwin-arm64.tar.gz", "pi/pi"),
    "kilo": ("Kilo-Org/kilocode", "kilo-darwin-arm64.zip", "kilo"),
}
CLIENTS = (*GITHUB, "antigravity")
MANUAL = ("cursor", "grok")
LABELS = {
    "claude": "Claude Code", "codex": "Codex CLI", "opencode": "OpenCode 2",
    "opencode1": "OpenCode 1", "cursor": "Grok Build desktop", "grok": "Grok Build CLI",
    "pi": "Pi", "kilo": "Kilo", "copilot": "Copilot CLI", "antigravity": "Antigravity CLI",
}
MAX_ARCHIVE = 256 * 1024 * 1024
MAX_BINARY = 512 * 1024 * 1024
CHECKS = ("version", "listing", "folders", "rules", "permissions", "mcp")
EXPECTED = {
    "claude": {"listing", "rules"},
    "codex": {"listing", "rules"},
    "opencode": {"listing", "folders", "permissions"},
    "copilot": {"folders"},
    "pi": {"folders"},
    "kilo": {"listing", "folders"},
    "antigravity": {"mcp"},
}


def version(value: str) -> tuple[int, ...]:
    if not isinstance(value, str) or not re.fullmatch(r"[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}", value):
        raise ValueError("invalid stable version")
    return tuple(map(int, value.split(".")))


def baselines() -> dict[str, str | None]:
    data = json.loads((ROOT / "resources/default-workspace/metadata/harness-versions.json").read_text())
    checked = {k: v.get("checked_version") for k, v in data["harnesses"].items()}
    if data["version"] != 1 or set(checked) != set(CLIENTS + MANUAL):
        raise ValueError("update client coverage for the harness registry")
    # OpenCode 1 and 2 have independent compatibility contracts.
    source = (ROOT / "src-tauri/src/commands/opencode_cli.rs").read_text()
    [tested] = re.findall(r'const TESTED_V2_VERSION: &str = "([^"]+)"', source)
    checked["opencode1"] = checked["opencode"]
    checked["opencode"] = tested
    for name, value in checked.items():
        if name not in MANUAL or value is not None:
            version(value)
    return checked


def release_version(client: str, data: dict) -> str:
    if client == "antigravity":
        if data["token"] != "antigravity-cli" or data.get("disabled"):
            raise ValueError("unexpected cask")
        value = data["version"].split(",")[0]
    else:
        if data["draft"] is not False or data["prerelease"] is not False:
            raise ValueError("not a stable release")
        prefix = "rust-v" if client == "codex" else "v"
        if not data["tag_name"].startswith(prefix):
            raise ValueError("unexpected release tag")
        value = data["tag_name"].removeprefix(prefix)
    version(value)
    return value


def release_metadata(url: str) -> dict | list:
    with urllib.request.urlopen(url, timeout=15) as response:
        raw = response.read(2_000_001)
    if len(raw) > 2_000_000:
        raise ValueError("oversized release metadata")
    return json.loads(raw)


def latest(client: str) -> str:
    if client == "antigravity":
        return release_version(client, release_metadata(CASK))
    repo, archive, _ = GITHUB[client]
    url = f"https://api.github.com/repos/{repo}/releases"
    if client != "kilo":
        return release_version(client, release_metadata(f"{url}/latest"))

    # Kilo publishes JetBrains and CLI releases together. Bound the search and
    # require the expected CLI artifact, never a download URL from the response.
    for page in range(1, 6):
        releases = release_metadata(f"{url}?per_page=10&page={page}")
        if not isinstance(releases, list):
            raise ValueError("unexpected Kilo releases")
        for release in releases:
            try:
                candidate = release_version(client, release)
            except ValueError:
                continue
            if any(asset["name"] == archive for asset in release["assets"]):
                return candidate
        if len(releases) < 10:
            break
    raise ValueError("no stable Kilo CLI release found")


def archive_url(client: str, pin: dict) -> str:
    v = pin["version"]
    version(v)
    if not re.fullmatch("[0-9a-f]{64}", pin["sha256"]):
        raise ValueError("invalid archive digest")
    if client == "antigravity":
        build = pin["build"]
        if not re.fullmatch("[0-9]{1,20}", build):
            raise ValueError("invalid build")
        return f"https://storage.googleapis.com/antigravity-public/antigravity-cli/{v}-{build}/darwin-arm/cli_mac_arm64.tar.gz"
    repo, file, _ = GITHUB[client]
    tag = ("rust-v" if client == "codex" else "v") + v
    return f"https://github.com/{repo}/releases/download/{tag}/{file}"


def install_fixture(client: str, pin: dict, archive: Path, folder: Path) -> Path:
    """Copy only the expected regular files from a verified archive to a fresh directory."""
    if archive.is_symlink() or not archive.is_file() or archive.stat().st_size > MAX_ARCHIVE:
        raise ValueError("invalid archive")
    target = folder / ("agy" if client == "antigravity" else client)
    member = "antigravity" if client == "antigravity" else GITHUB[client][2]
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != pin["sha256"]:
            raise ValueError("archive digest mismatch")
        stream.seek(0)
        if client in ("kilo", "opencode"):
            with zipfile.ZipFile(stream) as package:
                info = package.getinfo(member)
                mode = (info.external_attr >> 16) & 0o170000
                if not 0 < info.file_size <= MAX_BINARY or mode not in (0, 0o100000):
                    raise ValueError("unexpected zip entry")
                with package.open(info) as src, target.open("xb") as dst:
                    shutil.copyfileobj(src, dst)
        else:
            with tarfile.open(fileobj=stream, mode="r:gz") as package:
                files = {member: target}
                if client == "pi":
                    files["pi/package.json"] = folder / "package.json"
                for name, path in files.items():
                    entry = package.getmember(name)
                    if not entry.isfile() or not 0 < entry.size <= MAX_BINARY:
                        raise ValueError("unexpected tar entry")
                    with package.extractfile(entry) as src, path.open("xb") as dst:
                        shutil.copyfileobj(src, dst)
    target.chmod(0o700)
    return target


def probe(client: str, pin: dict, archives: Path | None) -> dict:
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        return {"setup": "unsupported-platform"}
    with tempfile.TemporaryDirectory(prefix="rv-compat-", dir="/private/tmp") as tmp:
        base = Path(tmp)
        local = base / "bin"
        home = base / "home"
        work = base / "work"
        for path in (local, home, work):
            path.mkdir()
        archive = (archives or base) / client
        if not archives:
            try:
                with urllib.request.urlopen(archive_url(client, pin), timeout=90) as src, archive.open("xb") as dst:
                    while chunk := src.read(1024 * 1024):
                        if dst.tell() + len(chunk) > MAX_ARCHIVE:
                            raise ValueError("archive too large")
                        dst.write(chunk)
            except (OSError, http.client.HTTPException):
                return {"setup": "download-error"}
        binary = install_fixture(client, pin, archive, local)
        return run_isolated(client, pin["version"], binary, home, work)


def run_isolated(client: str, expected: str, binary: Path, home: Path, work: Path) -> dict:
    # Keep the real home out of the sandbox except for the read-only probe inputs.
    # OpenCode's existing discovery probe talks to its local skill-list server.
    loopback = '(allow network* (local ip "localhost:*") (remote ip "localhost:*"))' if client == "opencode" else ""
    profile = f"""(version 1)(allow default)(deny network*){loopback}
        (deny file-write*)(allow file-write* (subpath (param "WORK")) (subpath (param "HOME")) (literal "/dev/null"))
        (deny file-read* (subpath (param "REALHOME")) (subpath "/Users"))
        (deny file-read-data (subpath "/private/tmp"))
        (allow file-read-data (subpath (param "FIXTURE")))
        (allow file-read* (subpath (param "SCRIPTS")) (subpath (param "KIT")) (literal (param "CATALOG")))"""
    command = ["/usr/bin/sandbox-exec"]
    for key, path in {"WORK": work, "HOME": home, "REALHOME": Path.home().resolve(), "FIXTURE": work.parent,
                      "SCRIPTS": ROOT / "scripts", "KIT": ROOT / "resources/default-workspace",
                      "CATALOG": ROOT / "src/lib/skillPackages.json"}.items():
        command.extend(["-D", f"{key}={path}"])
    command += ["-p", profile, sys.executable, "-IB", str(ROOT / "scripts/client_probe.py"), client, expected]
    env = {"HOME": str(home), "TMPDIR": str(work), "PATH": f"{binary.parent}:/usr/bin:/bin"}
    with subprocess.Popen(command, env=env, cwd=work, start_new_session=True, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        try:
            stdout, _ = child.communicate(timeout=480)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()
            return {"setup": "timeout"}
    if child.returncode:
        return {"setup": "isolation-or-worker-error"}
    return parse_checks(client, stdout)


def parse_checks(client: str, stdout: bytes) -> dict:
    checks = json.loads(stdout)
    if not isinstance(checks, dict) or any(v not in ("pass", "fail", "invalid") for v in checks.values()):
        raise ValueError("invalid worker report")
    required = {"version"}
    if checks.get("version") == "pass":
        required.update(EXPECTED[client])
    if set(checks) != required:
        raise ValueError("incomplete worker report")
    return checks


def report(clients, pins, checked, *, online, live, archives):
    rows = []
    for client in clients:
        baseline = checked[client]
        current = None
        checks = {}
        pin = pins.get(client)
        state = "manual" if client not in CLIENTS else "offline"
        if client in CLIENTS:
            if online:
                try:
                    current = latest(client)
                    state = ("newer" if version(current) > version(baseline)
                             else "older" if version(current) < version(baseline) else "same")
                except (OSError, http.client.HTTPException, ValueError, TypeError, KeyError, AttributeError):
                    state = "unavailable"
            if live:
                try:
                    checks = probe(client, pin, archives)
                except (OSError, http.client.HTTPException, ValueError, KeyError, EOFError, tarfile.TarError, zipfile.BadZipFile):
                    checks = {"setup": "archive-or-probe-error"}
        rows.append({"client": client, "checked": baseline, "latest": current, "release": state,
                     "pinned": pin["version"] if pin else None, "checks": checks})
    return rows


def exit_code(rows, strict: bool) -> int:
    if any(row["release"] == "unavailable" or set(row["checks"].values()) - {"pass", "fail"} for row in rows):
        return 2
    if any("fail" in row["checks"].values() or strict and row["release"] in ("newer", "older") for row in rows):
        return 1
    return 0


def markdown(rows) -> str:
    lines = ["| Client | Checked | Latest | Release | Pin | " + " | ".join("MCP" if x == "mcp" else x.title() for x in CHECKS) + " |",
             "|" + " --- |" * (5 + len(CHECKS))]
    for row in rows:
        values = [LABELS[row["client"]], row["checked"], row["latest"], row["release"], row["pinned"]]
        values += [row["checks"].get(check) for check in CHECKS]
        lines.append("| " + " | ".join(v or "—" for v in values) + " |")
    lines += ["", "Checks apply to the pinned binary. A dash means untested. Newer releases need review."]
    for row in rows:
        if row["latest"] and row["pinned"] != row["latest"]:
            lines.append(f"- {LABELS[row['client']]} {row['latest']} differs from the pin. Review the release before changing the pin.")
        if "setup" in row["checks"]:
            lines.append(f"- {row['client']} probe unavailable ({row['checks']['setup']}).")
    return "\n".join(lines)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", choices=CLIENTS, action="append", help="limit to one client, repeatable")
    parser.add_argument("--probe", action="store_true", help="run checksum-pinned clients in disposable macOS arm64 sandboxes")
    parser.add_argument("--archives", type=Path, help="use pre-downloaded archives named by client ID")
    parser.add_argument("--offline", action="store_true", help="skip public release requests, require local archives for probes")
    parser.add_argument("--strict", action="store_true", help="also fail on a release version difference")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    if args.archives and not args.probe:
        parser.error("--archives needs --probe")
    if args.offline and args.probe and not args.archives:
        parser.error("--offline --probe needs --archives")
    try:
        checked = baselines()
        pins = json.loads(PINS.read_text())
        if not isinstance(pins, dict) or set(pins) != set(CLIENTS):
            raise ValueError("incomplete pins")
        for client, pin in pins.items():
            archive_url(client, pin)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        print("Invalid client baselines or pins.", file=sys.stderr)
        return 2
    clients = list(dict.fromkeys(args.client or checked))
    rows = report(clients, pins, checked, online=not args.offline, live=args.probe, archives=args.archives)
    print(json.dumps(rows, indent=2) if args.json else markdown(rows))
    return exit_code(rows, args.strict)


if __name__ == "__main__":
    sys.exit(main())
