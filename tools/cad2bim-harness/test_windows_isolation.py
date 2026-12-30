"""Windows AppContainer must be verified before resuming any staged tool."""

import os
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import execution
import windows_isolation as win


@unittest.skipUnless(os.name == "nt", "Windows only")
class WindowsIsolation(unittest.TestCase):
    def setUp(self):
        base = tempfile.TemporaryDirectory()
        self.addCleanup(base.cleanup)
        self.cwd = Path(base.name) / "private work"
        self.cwd.mkdir()
        self.tool = self.cwd / "cmd.exe"
        shutil.copyfile(
            Path(os.environ["SystemRoot"]) / "System32" / "cmd.exe", self.tool
        )
        self.logs = self.cwd.parent / "logs"

    def test_refuse_external_executable_or_link(self):
        source = self.cwd.parent / "outside"
        source.write_text("outside")
        with self.assertRaises(ValueError):
            win._check_copies(self.cwd, source)
        try:
            (self.cwd / "link").hardlink_to(source)
        except PermissionError:
            if os.environ.get("TOMO_REQUIRE_APPCONTAINER"):
                raise
            self.skipTest("host sandbox forbids creating test hard links")
        with self.assertRaises(ValueError):
            win._check_copies(self.cwd, self.tool)

    def run_cmd(self, command, timeout=10):
        return execution.run(
            [str(self.tool), "/d", "/c", command], self.cwd, self.logs, timeout, 256
        )

    def test_staging_or_fail_closed(self):
        row = self.run_cmd("echo staged>out.txt")
        if row["isolation"] == "unavailable" and not os.environ.get(
            "TOMO_REQUIRE_APPCONTAINER"
        ):
            self.assertIsNone(row["exit_code"])
            self.assertIn("error", row)
            self.assertFalse((self.cwd / "out.txt").exists())
            return
        self.assertEqual(row["exit_code"], 0, row)
        self.assertIn("token-verified", row["isolation"])
        self.assertEqual((self.cwd / "out.txt").read_text().strip(), "staged")

    def test_unverified_child_never_resumed(self):
        with patch.object(
            win, "_verify", side_effect=PermissionError("unexpected token")
        ) as verify:
            row = self.run_cmd("echo should-not-execute>out.txt")
        self.assertIsNone(row["exit_code"])
        self.assertFalse((self.cwd / "out.txt").exists())
        if os.environ.get("TOMO_REQUIRE_APPCONTAINER"):
            verify.assert_called_once()

    @unittest.skipUnless(
        os.environ.get("TOMO_REQUIRE_APPCONTAINER"),
        "opt in to native Windows watchdog test",
    )
    def test_timeout(self):
        row = self.run_cmd("for /l %i in (1,1,99999999) do @rem wait", 0.5)
        self.assertTrue(row["timed_out"], row)
        self.assertIn("token-verified", row["isolation"])
