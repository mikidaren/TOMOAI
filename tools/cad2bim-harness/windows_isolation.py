"""Run a trusted local tool in a fresh Windows 10+ AppContainer.

The caller owns and removes the disposable work tree. Never pass a live
project or installed program tree: the work tree gets a low integrity label.
No firewall, registry policy, proxy, or loopback exemption changes.
"""

import ctypes as c
import os
import stat
import subprocess
import uuid
from contextlib import ExitStack, contextmanager
from ctypes import (
    byref,
    sizeof,
)
from ctypes import c_size_t as Z
from ctypes import c_uint32 as D
from ctypes import c_void_p as P
from ctypes import c_wchar_p as W
from pathlib import Path


class Startup(c.Structure):
    _fields_ = [
        ("cb", D),
        ("reserved", P),
        ("desktop", P),
        ("title", P),
        ("dimensions", D * 7),
        ("flags", D),
        ("show", c.c_uint16),
        ("reserved_size", c.c_uint16),
        ("reserved_data", P),
        ("stdin", P),
        ("stdout", P),
        ("stderr", P),
        ("attributes", P),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [("process", P), ("thread", P), ("pid", D), ("tid", D)]


class Capabilities(c.Structure):
    _fields_ = [("sid", P), ("groups", P), ("count", D), ("reserved", D)]


class BasicLimits(c.Structure):
    _fields_ = [
        ("per_process", c.c_int64),
        ("per_job", c.c_int64),
        ("flags", D),
        ("min_ws", Z),
        ("max_ws", Z),
        ("active", D),
        ("affinity", Z),
        ("priority", D),
        ("scheduling", D),
    ]


class Limits(c.Structure):
    _fields_ = [("basic", BasicLimits), ("io", c.c_uint64 * 6), ("memory", Z * 4)]


def _bind(lib, name, ret, *args):
    f = getattr(lib, name)
    f.argtypes = args
    f.restype = ret
    return f


def _ok(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


def _profile_result(status):
    if status != 0:
        raise OSError(f"AppContainer profile HRESULT 0x{status:08x}")


def _check_copies(cwd, exe):
    if (
        not cwd.is_absolute()
        or cwd.parent == cwd
        or not exe.is_absolute()
        or not exe.is_file()
    ):
        raise ValueError("absolute private directory and copied executable required")
    if not exe.resolve(strict=True).is_relative_to(cwd.resolve(strict=True)):
        raise ValueError("executable must be copied inside the disposable case")
    for entry in (cwd, *cwd.rglob("*")):
        info = entry.lstat()
        if info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT or (
            stat.S_ISREG(info.st_mode) and info.st_nlink != 1
        ):
            raise ValueError("links are not allowed in the disposable case")


def _grant(k, adv, sid, cwd):
    text = W()
    _ok(_bind(adv, "ConvertSidToStringSidW", D, P, P)(sid, byref(text)))
    try:
        trustee = "*" + text.value
    finally:
        _bind(k, "LocalFree", P, P)(text)
    path = c.create_unicode_buffer(32768)
    _ok(_bind(k, "GetSystemDirectoryW", D, W, D)(path, len(path)))
    tool = Path(path.value) / "icacls.exe"
    for action, arg in (
        ("/grant", trustee + ":(OI)(CI)M"),
        ("/setintegritylevel", "(OI)(CI)L"),
    ):
        result = subprocess.run(
            [tool, cwd, action, arg, "/Q"],
            capture_output=True,
            check=False,
            creationflags=subprocess.CREATE_NO_WINDOW,
            timeout=30,
        )
        if result.returncode:
            raise OSError(f"private directory {action} failed: {result.stderr[:240]!r}")


def _verify(adv, process, sid, close):
    token = P()
    _ok(
        _bind(adv, "OpenProcessToken", D, P, D, P)(process, 8, byref(token))
    )  # TOKEN_QUERY
    try:
        query = _bind(adv, "GetTokenInformation", D, P, D, P, D, P)

        def info(kind):
            # TokenIsAppContainer, TokenCapabilities and TokenAppContainerSid
            # only need a short buffer with a zero-capability profile.
            data = c.create_string_buffer(512)
            _ok(query(token, kind, data, sizeof(data), byref(D())))
            return data

        if D.from_buffer(info(29)).value != 1 or D.from_buffer(info(30)).value != 0:
            raise PermissionError("not a zero-capability AppContainer")
        container = info(31)
        actual = P.from_buffer(container)
        if not actual or not _bind(adv, "EqualSid", D, P, P)(actual, sid):
            raise PermissionError("unexpected application container SID")
    finally:
        close(token)


class Process:
    def __init__(self, k, job, pi, argv):
        self.pid = pi.pid
        self._argv = argv
        self._process = pi.process
        self._job = job
        self._wait = _bind(k, "WaitForSingleObject", D, P, D)
        self._code = _bind(k, "GetExitCodeProcess", D, P, P)
        self._stop = _bind(k, "TerminateJobObject", D, P, D)

    def poll(self):
        return self._status(0)

    def wait(self, timeout=None):
        ms = (
            0xFFFFFFFF
            if timeout is None
            else min(0xFFFFFFFE, max(0, int(timeout * 1000)))
        )
        code = self._status(ms)
        if code is None:
            raise subprocess.TimeoutExpired(self._argv, timeout)
        return code

    def _status(self, ms):
        status = self._wait(self._process, ms)
        if status == 258:
            return None
        if status != 0:
            raise c.WinError(c.get_last_error())
        code = D()
        _ok(self._code(self._process, byref(code)))
        return code.value

    def kill(self):
        _ok(self._stop(self._job, 1))


@contextmanager
def start(argv, cwd, env, stdout, stderr):
    """Refuse to run unless token checks succeed before any child code runs."""
    if os.name != "nt":
        raise OSError("AppContainer requires Windows")
    import msvcrt

    cwd = Path(cwd)
    exe = Path(argv[0])
    _check_copies(cwd, exe)
    if any("\0" in str(arg) for arg in argv) or any(
        not k or "=" in k or "\0" in k + v for k, v in env.items()
    ):
        raise ValueError("invalid arguments or environment")
    k = c.WinDLL("kernel32", use_last_error=True)
    adv = c.WinDLL("advapi32", use_last_error=True)
    user = c.WinDLL("userenv", use_last_error=True)
    close = _bind(k, "CloseHandle", D, P)
    with ExitStack() as life:

        def own(handle):
            life.callback(close, _ok(handle))
            return handle

        name = "TomoEval." + uuid.uuid4().hex
        sid = P()
        create = _bind(user, "CreateAppContainerProfile", D, W, W, W, P, D, P)
        delete = _bind(user, "DeleteAppContainerProfile", D, W)
        _profile_result(create(name, name, name, None, 0, byref(sid)))
        life.callback(lambda: _profile_result(delete(name)))
        life.callback(_bind(adv, "FreeSid", P, P), sid)
        _grant(k, adv, sid, cwd)
        job = own(_bind(k, "CreateJobObjectW", P, P, W)(None, None))
        limits = Limits()
        limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        _ok(
            _bind(k, "SetInformationJobObject", D, P, D, P, D)(
                job, 9, byref(limits), sizeof(limits)
            )
        )
        with ExitStack() as launch:
            current = _bind(k, "GetCurrentProcess", P)()
            duplicate = _bind(k, "DuplicateHandle", D, P, P, P, P, D, D, D)

            def inherit(file):
                copied = P()
                _ok(
                    duplicate(
                        current,
                        msvcrt.get_osfhandle(file.fileno()),
                        current,
                        byref(copied),
                        0,
                        1,
                        2,
                    )
                )
                launch.callback(close, copied)
                return copied.value

            stdin = launch.enter_context(open(os.devnull, "rb"))
            handles = (P * 3)(inherit(stdin), inherit(stdout), inherit(stderr))
            attributes = [
                (0x20009, Capabilities(sid, None, 0, 0)),  # SECURITY_CAPABILITIES
                (0x20002, handles),  # HANDLE_LIST
                (0x2000D, (P * 1)(job)),  # JOB_LIST assigns before creation returns
            ]
            init = _bind(k, "InitializeProcThreadAttributeList", D, P, D, D, P)
            size = Z()
            init(None, len(attributes), 0, byref(size))
            attrs = c.create_string_buffer(size.value)
            _ok(init(attrs, len(attributes), 0, byref(size)))
            launch.callback(_bind(k, "DeleteProcThreadAttributeList", None, P), attrs)
            update = _bind(k, "UpdateProcThreadAttribute", D, P, D, Z, P, Z, P, P)
            for key, value in attributes:
                _ok(update(attrs, 0, key, byref(value), sizeof(value), None, None))
            si = Startup(cb=sizeof(Startup), flags=0x100, attributes=c.addressof(attrs))
            si.stdin, si.stdout, si.stderr = handles
            pi = ProcessInfo()
            command = c.create_unicode_buffer(subprocess.list2cmdline(argv))
            block = c.create_unicode_buffer(
                "".join(f"{key}={env[key]}\0" for key in sorted(env, key=str.upper))
                + "\0"
            )
            spawn = _bind(k, "CreateProcessW", D, W, W, P, P, D, D, P, W, P, P)
            # Extended startup, CREATE_SUSPENDED, Unicode environment and no console.
            flags = 0x80000 | 4 | 0x400 | subprocess.CREATE_NO_WINDOW
            _ok(
                spawn(
                    str(exe),
                    command,
                    None,
                    None,
                    True,
                    flags,
                    block,
                    str(cwd),
                    byref(si),
                    byref(pi),
                )
            )
            own(pi.process)
            own(pi.thread)
            child = Process(k, job, pi, argv)
        try:
            _verify(adv, pi.process, sid, close)
            if _bind(k, "ResumeThread", D, P)(pi.thread) != 1:
                raise OSError("failed to resume isolated process")
            yield child
        finally:
            child.kill()
            child.wait(10)
