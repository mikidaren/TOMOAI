"""Isolation must fail closed even when a platform feature is unavailable."""

import os
import shutil
import sys
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import Mock, patch

import execution
import psutil


class ExecutionTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name)
        self.work = base / "work dir"
        self.work.mkdir()
        self.logs = base / "logs"
        self.argv = [str(self.work / "tool"), "a & b"]

    def run_one(self, **options):
        return execution.run(
            self.argv,
            self.work,
            self.logs,
            **{"timeout": 2, "memory_mb": 64, **options},
        )

    def test_clean_environment_no_proxy_or_credentials(self):
        with patch.dict(
            os.environ,
            {
                "ToMo_Private": "must not leak",
                "ALL_PROXY": "not permitted",
                "https_proxy": "not permitted",
                "GITHUB_TOKEN": "not permitted",
                "PATH": "parent path",
            },
        ):
            env = execution._environment(self.work)
        for key in ("HOME", "TMP", "TEMP", "TMPDIR"):
            self.assertEqual(env[key], str(self.work))
        if sys.platform == "win32":
            for key in ("LOCALAPPDATA", "APPDATA", "USERPROFILE"):
                self.assertEqual(env[key], str(self.work))
        self.assertFalse(
            any(
                k.lower()
                in ("tomo_private", "all_proxy", "https_proxy", "github_token")
                for k in env
            )
        )
        self.assertNotEqual(env["PATH"], "parent path")

    def test_tree_sample_sums_children_and_allows_exits(self):
        root, child, gone = Mock(), Mock(), Mock()
        root.children.return_value = [child, gone]
        gone.memory_info.side_effect = psutil.NoSuchProcess(3)
        root.memory_info.return_value.rss = 123
        child.memory_info.return_value.rss = 321
        with patch("execution.psutil.Process", return_value=root):
            self.assertEqual(execution._rss(1), 444)
        root.children.assert_called_once_with(recursive=True)

    def mock_launch(self, process, verified=True):
        @contextmanager
        def launch(argv, cwd, env, out, err):
            self.assertEqual(argv, self.argv)
            self.assertEqual(cwd, self.work)
            out.write(b"\x00stdout")
            err.write(b"stderr")
            yield process, "isolated test double", lambda: verified

        return patch("execution._launch", launch)

    def test_crash_retains_logs_and_next_command_can_succeed(self):
        for code in (3, 0):
            self.logs = self.logs.parent / str(code)
            process = Mock()
            process.poll.return_value = process.wait.return_value = code
            with self.mock_launch(process):
                row = self.run_one()
            self.assertEqual(row["exit_code"], code)
            self.assertEqual((self.logs / "stdout.bin").read_bytes(), b"\0stdout")
            self.assertEqual((self.logs / "stderr.bin").read_bytes(), b"stderr")
            self.assertFalse(row["timed_out"])
            self.assertFalse(row["memory_exceeded"])

    def test_failed_launch_and_no_fallback(self):
        with (
            patch("execution._launch", side_effect=OSError("unavailable")) as launch,
            patch("execution.subprocess.Popen") as popen,
        ):
            result = self.run_one()
        self.assertIsNone(result["exit_code"])
        self.assertEqual(result["isolation"], "unavailable")
        launch.assert_called_once()
        popen.assert_not_called()

    def test_unconfirmed_launcher_exit_zero_not_accepted(self):
        process = Mock()
        process.poll.return_value = 0
        with self.mock_launch(process, False):
            row = self.run_one()
        self.assertIsNone(row["exit_code"])
        self.assertIn("error", row)

    def test_watchdog_terminates_tree(self):
        for flag, time_s, rss in (
            ("timed_out", 0.001, 9),
            ("memory_exceeded", 10, 65 * 1024**2),
        ):
            self.logs = self.logs.parent / flag
            process = Mock()
            process.poll.return_value = None
            process.wait.return_value = 1
            with (
                self.mock_launch(process),
                patch("execution._rss", return_value=rss),
                patch("execution._stop") as stop,
            ):
                row = self.run_one(timeout=time_s)
            stop.assert_called_once_with(process)
            self.assertTrue(row[flag])
            self.assertEqual(row["peak_rss_bytes"], rss)

    def test_invalid_limits_and_paths(self):
        for timeout in [0, -1, float("nan"), float("inf")]:
            with self.assertRaises(ValueError):
                self.run_one(timeout=timeout)
        with self.assertRaises(ValueError):
            self.run_one(memory_mb=-1)
        self.logs = self.work
        with self.assertRaises(ValueError):
            self.run_one()

    def test_deadline_includes_launch(self):
        process = Mock()
        process.poll.return_value = process.wait.return_value = 0
        with (
            self.mock_launch(process),
            patch("execution.monotonic", side_effect=[0, 3, 3]),
        ):
            self.assertTrue(self.run_one(timeout=2)["timed_out"])

    @unittest.skipUnless(sys.platform == "win32", "AppContainer only")
    def test_windows_watchdog_or_fail_closed(self):
        exe = shutil.copy(
            Path(os.environ["SystemRoot"]) / "System32" / "cmd.exe", self.work
        )
        # No network, files or subcommands. A bounded loop keeps cmd alive
        # long enough to exercise the real clock and RSS watchdogs.
        self.argv = [str(exe), "/d", "/c", "for /L %i in (1,1,50000000) do @rem"]
        for flag, timeout, memory in (
            ("timed_out", 1, 256),
            ("memory_exceeded", 10, 1),
        ):
            self.logs = self.logs.parent / flag
            row = self.run_one(timeout=timeout, memory_mb=memory)
            if row["isolation"] == "unavailable":
                self.assertIsNone(row["exit_code"])
                self.assertIn("error", row)
                continue
            self.assertTrue(row[flag], row)
            self.assertGreater(row["peak_rss_bytes"], 0)
            self.assertNotEqual(row["exit_code"], 0)

    @unittest.skipUnless(sys.platform == "linux", "Linux namespaces only")
    def test_linux_new_namespace_or_fail_closed(self):
        self.argv = [
            sys.executable,
            "-I",
            "-c",
            "import os;print(os.readlink('/proc/self/ns/net'))",
        ]
        row = self.run_one()
        output = (self.logs / "stdout.bin").read_text().strip()
        if row["isolation"] == "unavailable":
            self.assertIsNone(row["exit_code"])
            self.assertEqual(output, "")
            self.assertIn("error", row)
        else:
            self.assertEqual(row["exit_code"], 0)
            self.assertTrue(output.startswith("net:["))
            self.assertNotEqual(output, os.readlink("/proc/self/ns/net"))
