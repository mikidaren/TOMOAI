"""Run a staged, trusted CAD command in a new, offline process tree.

Environment and process containment are per invocation. This is not a general
filesystem sandbox: on Linux an isolated process can still read host files
allowed by its UID. Never pass untrusted executables or paths to private answers.
"""

import math
import os
import signal
import subprocess
import sys
from contextlib import contextmanager, suppress
from pathlib import Path
from time import monotonic, sleep

import psutil

INTERVAL = 0.025


def _environment(cwd):
    # Construct a new environment, not a denylist of known provider keys.
    env = {key: str(cwd) for key in ("HOME", "TMPDIR", "TMP", "TEMP")}
    if sys.platform == "win32":
        root = os.environ["SystemRoot"]
        env.update(
            SystemRoot=root,
            WINDIR=root,
            USERPROFILE=str(cwd),
            # AppContainer creation requires LOCALAPPDATA (WinError 203).
            LOCALAPPDATA=str(cwd),
            APPDATA=str(cwd),
            PATH=str(Path(root) / "System32"),
        )
    else:
        env.update(PATH="/usr/bin:/bin", LANG="C.UTF-8", LC_ALL="C.UTF-8")
    return env


# Use a private descriptor, not stdout or an exit-code convention. An
# unavailable namespace must not be confused with a CAD command returning 1.
_EXEC = """
import os,sys
fd = int(sys.argv[1])
if os.readlink('/proc/self/ns/net') == sys.argv[2]:
    raise RuntimeError('network namespace did not change')
os.write(fd,b'1')
os.close(fd)
os.execv(sys.argv[3],sys.argv[3:])
"""


def _stop(process):
    if sys.platform == "linux":
        with suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
    else:
        process.kill()
    process.wait(timeout=10)


@contextmanager
def _launch(argv, cwd, env, out, err):
    if sys.platform == "win32":
        from windows_isolation import start

        with start(argv, cwd, env, out, err) as process:
            yield (
                process,
                "Windows AppContainer (zero capabilities, token-verified)",
                lambda: True,
            )
        return
    if sys.platform != "linux":
        raise OSError("No offline launcher for this platform")

    tool = next(
        (p for p in ("/usr/bin/unshare", "/bin/unshare") if os.access(p, os.X_OK)), None
    )
    if not tool:
        raise OSError("Linux requires util-linux unshare")
    net = os.readlink("/proc/self/ns/net")
    read, write = os.pipe()
    with os.fdopen(read, "rb") as gate:
        with os.fdopen(write, "wb"):
            args = [
                tool,
                "--user",
                "--map-root-user",
                "--net",
                "--pid",
                "--fork",
                "--kill-child=KILL",
                "--",
                sys.executable,
                "-I",
                "-S",
                "-c",
                _EXEC,
                str(write),
                net,
                *argv,
            ]
            process = subprocess.Popen(
                args,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                cwd=cwd,
                env=env,
                pass_fds=(write,),
                start_new_session=True,
            )
        try:
            os.set_blocking(read, False)
            yield (
                process,
                "Linux unshare (user, net, PID; namespace-verified)",
                lambda: gate.read(1) == b"1",
            )
        finally:
            if process.poll() is None:
                _stop(process)


def _rss(pid):
    try:
        root = psutil.Process(pid)
        processes = [root, *root.children(recursive=True)]
    except psutil.NoSuchProcess:
        return 0
    total = 0
    for p in processes:
        with suppress(psutil.NoSuchProcess):
            total += p.memory_info().rss
    return total


def run(argv: list[str], cwd: Path, logs: Path, timeout: float, memory_mb: int) -> dict:
    """Protect one command. Report sampled aggregate RSS, not private bytes.

    timeout is seconds including launch time. memory_mb is a sampled MiB
    threshold, not a kernel-level memory quota. An unavailable isolation or
    monitoring facility fails closed; callers must discard any partial files.
    """
    if not argv or not Path(argv[0]).is_absolute():
        raise ValueError("Expected an absolute executable")
    if (
        not math.isfinite(timeout)
        or timeout <= 0
        or not isinstance(memory_mb, int)
        or memory_mb <= 0
    ):
        raise ValueError("Timeout and memory budget must be positive")
    cwd = Path(cwd).absolute()
    logs = Path(logs)
    if logs.resolve().is_relative_to(cwd.resolve()):
        raise ValueError("Keep logs outside the staged working directory")
    logs.mkdir(parents=True, exist_ok=True)
    start = monotonic()
    deadline = start + timeout
    result = {
        "exit_code": None,
        "timed_out": False,
        "memory_exceeded": False,
        "peak_rss_bytes": 0,
        "isolation": "unavailable",
    }
    with (
        (logs / "stdout.bin").open("xb") as out,
        (logs / "stderr.bin").open("xb") as err,
    ):
        try:
            with _launch(argv, cwd, _environment(cwd), out, err) as (
                process,
                label,
                verified,
            ):
                while process.poll() is None:
                    rss = _rss(process.pid)
                    result["peak_rss_bytes"] = max(result["peak_rss_bytes"], rss)
                    remaining = deadline - monotonic()
                    if remaining <= 0 or rss > memory_mb * 1024**2:
                        result["timed_out"] = remaining <= 0
                        result["memory_exceeded"] = rss > memory_mb * 1024**2
                        _stop(process)
                        break
                    sleep(min(INTERVAL, remaining))
                else:
                    # Include launch overhead even for a command that exited
                    # before the first poll or just after the last sample.
                    result["timed_out"] = monotonic() >= deadline
                if verified():
                    result["isolation"] = label
                    result["exit_code"] = process.wait(timeout=10)
                elif not (result["timed_out"] or result["memory_exceeded"]):
                    result["error"] = "Offline isolation unavailable; see stderr.bin"
        except (
            OSError,
            ValueError,
            ImportError,
            psutil.Error,
            subprocess.SubprocessError,
        ) as exc:
            result["error"] = f"{type(exc).__name__}: {exc}"
            result["exit_code"] = None
    result["elapsed_ms"] = round(1000 * (monotonic() - start), 3)
    return result
