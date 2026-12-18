#!/usr/bin/env python3
"""Tests for tools/sign-macos.sh's signing-requirement gate.

Published releases must never ship unsigned or unnotarized, while
local/test builds may. Synthetic bundle directories and mocked signing
tools exercise the gate and notarization outcomes without credentials.

Mirrors usdRig's packaging/test_sign_macos.py. Run on macOS:
    python3 tools/test_sign_macos.py
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "sign-macos.sh"


def run_sign(bundle: Path, **env_overrides):
    env = dict(os.environ)
    for key in ("MACOS_SIGNING_IDENTITY", "AC_API_KEY_ID",
                "AC_API_ISSUER_ID", "AC_API_KEY_PATH",
                "OVRIG_REQUIRE_NOTARIZATION"):
        env.pop(key, None)
    env.update(env_overrides)
    return subprocess.run(["bash", str(SCRIPT), str(bundle)],
                          capture_output=True, text=True, env=env)


@unittest.skipUnless(sys.platform == "darwin", "sign-macos.sh is macOS-only")
class SignMacosGateTest(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.bundle = Path(self._tmp.name) / "bundle"
        (self.bundle / "ovRig.app").mkdir(parents=True)

    def tearDown(self):
        self._tmp.cleanup()

    def test_unsigned_allowed_for_test_builds(self):
        proc = run_sign(self.bundle)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("UNSIGNED", proc.stderr)

    def test_unsigned_refused_when_notarization_required(self):
        proc = run_sign(self.bundle, OVRIG_REQUIRE_NOTARIZATION="1")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("refusing to publish an UNSIGNED bundle",
                      proc.stderr)

    def test_bogus_identity_fails(self):
        proc = run_sign(self.bundle, OVRIG_REQUIRE_NOTARIZATION="1",
                        MACOS_SIGNING_IDENTITY="Developer ID Application: X (TEAM)")
        self.assertEqual(proc.returncode, 1)

    def test_macho_symlink_escaping_bundle_is_refused(self):
        outside = Path(self._tmp.name) / "outside-binary"
        outside.write_bytes(Path("/usr/bin/true").read_bytes()
                            if Path("/usr/bin/true").exists()
                            else Path("/bin/true").read_bytes())
        link = self.bundle / "ovRig.app" / "Contents" / "MacOS" / "escape"
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(outside)
        proc = run_sign(self.bundle,
                        MACOS_SIGNING_IDENTITY="Developer ID Application: X (TEAM)")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("escapes the bundle", proc.stderr)

    def _mock_notarization(self, status, submit_exit="0", malformed=False,
                           relative_bundle=False):
        tools = Path(self._tmp.name) / "mock-tools"
        tools.mkdir()
        calls = Path(self._tmp.name) / "calls.jsonl"
        mock = """#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys

name = Path(sys.argv[0]).name
args = sys.argv[1:]
with open(os.environ["MOCK_CALLS"], "a", encoding="utf-8") as stream:
    stream.write(json.dumps([name] + args) + "\\n")
if name == "xcrun" and args[:2] == ["notarytool", "submit"]:
    if os.environ["MOCK_MALFORMED"] == "1":
        print("unavailable response")
    else:
        print(json.dumps({"id": "test-submission", "status": os.environ["MOCK_STATUS"]}))
    sys.exit(int(os.environ["MOCK_SUBMIT_EXIT"]))
if name == "xcrun" and args[:2] == ["notarytool", "log"]:
    print('{"issues": [{"message": "test notarization diagnostic"}]}')
"""
        for name in ("codesign", "ditto", "xcrun", "spctl"):
            tool = tools / name
            tool.write_text(mock, encoding="utf-8")
            tool.chmod(0o755)
        bundle_arg = Path(os.path.relpath(self.bundle)) if relative_bundle else self.bundle
        proc = run_sign(
            bundle_arg, PATH=str(tools) + os.pathsep + os.environ["PATH"],
            MOCK_CALLS=str(calls), MOCK_STATUS=status,
            MOCK_SUBMIT_EXIT=submit_exit, MOCK_MALFORMED="1" if malformed else "0",
            MACOS_SIGNING_IDENTITY="test identity", AC_API_KEY_ID="test-key",
            AC_API_ISSUER_ID="test-issuer", AC_API_KEY_PATH="test-key.p8",
            OVRIG_REQUIRE_NOTARIZATION="1")
        return proc, [json.loads(line) for line in calls.read_text().splitlines()]

    def _layout(self):
        app = self.bundle / "ovRig.app"
        launcher = app / "Contents" / "MacOS" / "ovRig"
        exe = app / "Contents" / "Resources" / "bin" / "ovrig"
        lib = app / "Contents" / "Resources" / "usd" / "lib" / "libusd_tf.dylib"
        for path in (launcher, exe, lib):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(Path("/usr/bin/true").read_bytes())
        # A versioned library name, as OpenUSD's TBB installs it.
        (lib.parent / "libusd_tf.1.dylib").symlink_to(lib.name)
        return app, launcher, exe, lib

    def test_ovrig_and_app_have_entitlements_but_libraries_do_not(self):
        app, launcher, exe, lib = self._layout()
        proc, calls = self._mock_notarization("Accepted")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        for path, entitled in ((lib, False), (exe, True), (app, True)):
            signing = [call for call in calls if call[0] == "codesign" and
                       "--sign" in call and Path(call[-1]).resolve() == path.resolve()]
            self.assertEqual(len(signing), 1, signing)
            self.assertEqual("--entitlements" in signing[0], entitled)
            self.assertIn("--timestamp", signing[0])

    def test_nested_code_is_signed_before_the_app(self):
        app, launcher, exe, lib = self._layout()
        proc, calls = self._mock_notarization("Accepted", relative_bundle=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        targets = [Path(call[-1]).resolve() for call in calls
                   if call[0] == "codesign" and "--sign" in call]
        self.assertEqual(targets[-1], app.resolve())
        for path in (launcher, exe, lib):
            self.assertLess(targets.index(path.resolve()), len(targets) - 1)

    def test_ad_hoc_signs_without_timestamp_or_notarization(self):
        app, launcher, exe, lib = self._layout()
        tools = Path(self._tmp.name) / "mock-adhoc"
        tools.mkdir()
        calls = Path(self._tmp.name) / "adhoc.jsonl"
        mock = ("#!/usr/bin/env python3\nimport json, os, sys\n"
                "from pathlib import Path\n"
                "open(os.environ['MOCK_CALLS'], 'a').write(json.dumps("
                "[Path(sys.argv[0]).name] + sys.argv[1:]) + '\\n')\n")
        for name in ("codesign", "ditto", "xcrun", "spctl"):
            (tools / name).write_text(mock)
            (tools / name).chmod(0o755)
        proc = run_sign(self.bundle, PATH=str(tools) + os.pathsep + os.environ["PATH"],
                        MOCK_CALLS=str(calls), MACOS_SIGNING_IDENTITY="-",
                        AC_API_KEY_ID="k", AC_API_ISSUER_ID="i", AC_API_KEY_PATH="p")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        logged = [json.loads(line) for line in calls.read_text().splitlines()]
        self.assertTrue(all("--timestamp=none" in c for c in logged
                            if c[0] == "codesign" and "--sign" in c))
        self.assertFalse(any(c[0] in ("xcrun", "ditto") for c in logged))

    def test_ad_hoc_refused_when_notarization_required(self):
        proc = run_sign(self.bundle, MACOS_SIGNING_IDENTITY="-",
                        OVRIG_REQUIRE_NOTARIZATION="1")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("ad hoc", proc.stderr)

    def test_accepted_notarization_staples_and_validates(self):
        proc, calls = self._mock_notarization("Accepted")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertTrue(any(call[:3] == ["xcrun", "stapler", "staple"]
                            for call in calls))
        self.assertTrue(any(call[:3] == ["xcrun", "stapler", "validate"]
                            for call in calls))
        self.assertFalse(any(call[:3] == ["xcrun", "notarytool", "log"]
                             for call in calls))

    def test_invalid_notarization_fetches_log_without_stapling(self):
        proc, calls = self._mock_notarization("Invalid")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("test notarization diagnostic", proc.stdout)
        self.assertIn("status: Invalid", proc.stderr)
        self.assertFalse(any(call[:2] == ["xcrun", "stapler"] for call in calls))

    def test_submit_error_fetches_available_log_without_stapling(self):
        proc, calls = self._mock_notarization("In Progress", submit_exit="75")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("test notarization diagnostic", proc.stdout)
        self.assertIn("submit exit: 75", proc.stderr)
        self.assertFalse(any(call[:2] == ["xcrun", "stapler"] for call in calls))

    def test_malformed_response_fails_without_stapling(self):
        proc, calls = self._mock_notarization("", malformed=True)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("notarization not accepted", proc.stderr)
        self.assertFalse(any(call[:2] == ["xcrun", "stapler"] for call in calls))
        self.assertFalse(any(call[:3] == ["xcrun", "notarytool", "log"]
                             for call in calls))

    def test_missing_app_is_an_error(self):
        empty = Path(self._tmp.name) / "empty"
        empty.mkdir()
        proc = run_sign(empty,
                        MACOS_SIGNING_IDENTITY="Developer ID Application: X (TEAM)")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("no ovRig.app", proc.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
