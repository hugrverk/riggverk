"""Offline contract checks. Never fetch, start a client or inspect a real profile here."""

import contextlib
import hashlib
import io
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import client_compatibility as compat  # noqa: E402
import client_probe as worker  # noqa: E402


class Releases(unittest.TestCase):
    def test_inventory_has_separate_opencode_baselines_and_no_implicit_probes(self):
        out = io.StringIO()
        with (mock.patch.object(compat.urllib.request, "urlopen", side_effect=AssertionError),
              mock.patch.object(compat, "probe", side_effect=AssertionError), contextlib.redirect_stdout(out)):
            self.assertEqual(compat.main(["--offline", "--json"]), 0)
        data = {row["client"]: row for row in json.loads(out.getvalue())}
        self.assertEqual(set(data), set(compat.CLIENTS + compat.MANUAL + ("opencode1",)))
        self.assertTrue(data["opencode1"]["checked"].startswith("1."))
        self.assertTrue(data["opencode"]["checked"].startswith("2."))
        self.assertEqual(data["cursor"]["release"], "manual")
        self.assertTrue(all(not row["checks"] for row in data.values()))

    def test_release_formats_reject_drafts_prereleases_and_extra_text(self):
        stable = {"tag_name": "rust-v0.180.0", "draft": False, "prerelease": False}
        self.assertEqual(compat.release_version("codex", stable), "0.180.0")
        for diff in [{"prerelease": True}, {"draft": True}, {"tag_name": "rust-v0.180.0-alpha.2"},
                     {"tag_name": "v0.180.0"}, {"tag_name": "rust-v0.180.0\nforeign"}]:
            with self.assertRaises(ValueError):
                compat.release_version("codex", {**stable, **diff})
        self.assertEqual(compat.release_version("antigravity", {
            "token": "antigravity-cli", "version": "1.6.3,12345",
        }), "1.6.3")

    def test_kilo_uses_stable_cli_assets_across_product_release_pages(self):
        cli = {"tag_name": "v7.11.3", "draft": False, "prerelease": False,
               "assets": [{"name": "kilo-darwin-arm64.zip"}]}
        other = {**cli, "tag_name": "jetbrains/v7.2.1", "assets": []}
        pages = [[other] * 10, [{**cli, "draft": True}, {**cli, "prerelease": True},
                                 {**cli, "tag_name": "v9.0.0", "assets": []}, cli]]
        with mock.patch.object(compat.urllib.request, "urlopen",
                               side_effect=[io.BytesIO(json.dumps(page).encode()) for page in pages]) as fetch:
            self.assertEqual(compat.latest("kilo"), "7.11.3")
        self.assertIn("page=2", fetch.call_args.args[0])

    def test_kilo_does_not_substitute_an_editor_release_when_the_cli_is_missing(self):
        with mock.patch.object(compat.urllib.request, "urlopen", return_value=io.BytesIO(b"[]")):
            with self.assertRaises(ValueError):
                compat.latest("kilo")

    def test_an_update_is_separate_from_a_failed_probe(self):
        pins = {"pi": {"version": "1.9.9"}}
        with mock.patch.object(compat, "latest", return_value="1.10.0"), mock.patch.object(
            compat, "probe", return_value={"version": "pass", "folders": "pass"}
        ) as probe:
            rows = compat.report(["pi"], pins, {"pi": "1.9.9"}, online=True, live=True, archives=None)
        probe.assert_called_once_with("pi", pins["pi"], None)
        self.assertEqual(rows[0]["release"], "newer")
        self.assertEqual(compat.exit_code(rows, False), 0)
        self.assertEqual(compat.exit_code(rows, True), 1)
        rows[0]["checks"]["folders"] = "fail"
        self.assertEqual(compat.exit_code(rows, False), 1)
        rows[0]["checks"]["folders"] = "invalid"
        self.assertEqual(compat.exit_code(rows, False), 2)

    def test_lookup_failure_preserves_other_results_and_never_echoes_the_response(self):
        with mock.patch.object(compat, "latest", side_effect=[OSError("private diagnostic"), "1.0.0"]):
            rows = compat.report(["pi", "kilo"], {}, {"pi": "1.0.0", "kilo": "1.0.0"},
                                 online=True, live=False, archives=None)
        self.assertEqual([r["release"] for r in rows], ["unavailable", "same"])
        self.assertEqual(compat.exit_code(rows, False), 2)
        self.assertNotIn("private diagnostic", json.dumps(rows) + compat.markdown(rows))

    def test_offline_probe_requires_archives(self):
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            compat.main(["--offline", "--probe"])


class Isolation(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name)
        self.archive = self.base / "archive"

    def pin(self):
        return {"sha256": hashlib.sha256(self.archive.read_bytes()).hexdigest(), "version": "1.2.3"}

    def test_bad_digest_stops_before_execution(self):
        self.archive.write_bytes(b"synthetic archive")
        with (mock.patch.object(compat.platform, "system", return_value="Darwin"),
              mock.patch.object(compat.platform, "machine", return_value="arm64"),
              mock.patch.object(compat, "run_isolated", side_effect=AssertionError),
              mock.patch.object(compat.tempfile, "TemporaryDirectory", return_value=contextlib.nullcontext(self.base / "test"))):
            (self.base / "test").mkdir()
            (self.base / "pi").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                compat.probe("pi", self.pin(), self.base)

    def test_zip_uses_only_the_named_binary(self):
        with zipfile.ZipFile(self.archive, "w") as archive:
            archive.writestr("opencode", b"fixture")
            archive.writestr("../outside", b"skip")
        folder = self.base / "bin"
        folder.mkdir()
        target = compat.install_fixture("opencode", self.pin(), self.archive, folder)
        self.assertEqual(target.read_bytes(), b"fixture")
        self.assertFalse((self.base / "outside").exists())

    def test_tar_links_are_refused(self):
        with tarfile.open(self.archive, "w:gz") as archive:
            entry = tarfile.TarInfo("claude")
            entry.type = tarfile.SYMTYPE
            entry.linkname = "outside"
            archive.addfile(entry)
        with self.assertRaises(ValueError):
            compat.install_fixture("claude", self.pin(), self.archive, self.base)

    def test_no_environment_inheritance_or_unrestricted_fallback(self):
        with mock.patch.object(subprocess, "Popen", side_effect=FileNotFoundError) as start:
            with self.assertRaises(FileNotFoundError):
                compat.run_isolated("codex", "1.2.3", self.base / "codex", self.base / "home", self.base / "work")
        self.assertEqual(start.call_count, 1)
        command = start.call_args.args[0]
        self.assertEqual(command[0], "/usr/bin/sandbox-exec")
        self.assertIn("(deny network*)", command[command.index("-p") + 1])
        self.assertEqual(set(start.call_args.kwargs["env"]), {"HOME", "PATH", "TMPDIR"})

    def test_incomplete_or_unexpected_output_cannot_be_a_pass(self):
        for result in [{}, {"version": "pass"}, {"folders": "pass"}, {"version": "pass", "folders": "raw"}]:
            with self.assertRaises(ValueError):
                compat.parse_checks("pi", json.dumps(result).encode())
        self.assertEqual(compat.parse_checks("pi", b'{"version":"fail"}'), {"version": "fail"})

    def test_first_version_wins_including_copilot_punctuation(self):
        self.assertTrue(worker.matches_version("GitHub Copilot CLI 1.0.129.\nRun update", "1.0.129"))
        self.assertTrue(worker.matches_version("v2.6.7\n", "2.6.7"))
        self.assertFalse(worker.matches_version("2.6.6\nAvailable 2.6.7", "2.6.7"))
        self.assertFalse(worker.matches_version("2.6.7-beta.1", "2.6.7"))


if __name__ == "__main__":
    unittest.main()
