#!/usr/bin/env python3
"""Pass footplate, signalbox-view and its assets directory. For the kernel
record run /usr/bin/log stream --predicate 'sender=="Sandbox"' alongside
and match render(pid) to the host's pre-request checks.

    scripts/test-view-cage-mac.py --own <footplate>

takes the program alone and proves the cage of footplate's own engine for a
person's script (--view-draw). Pass the release build.
"""
import ctypes
import fcntl
import json
import os
from pathlib import Path
import plistlib
import pwd
import shutil
import socket
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import view_draw_proof as own

home = pwd.getpwuid(os.getuid()).pw_dir


def denials(pid):
    """What the kernel says of a process: 1 is held, or denied."""
    check = ctypes.CDLL(None).sandbox_check
    # Only the fixed arguments: the path after them is variadic.
    check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
    asked = {"sandboxed": check(pid, None, 0),
             "network-outbound": check(pid, b"network-outbound", 0),
             "process-fork": check(pid, b"process-fork", 0)}
    for operation, path in [("file-read-data", home), ("file-read-data", home + "/Library"),
                            ("file-read-data", "/etc/hosts"), ("file-write-data", "/private/tmp"),
                            ("process-exec*", "/bin/echo")]:
        asked[f"{operation} {path}"] = check(pid, operation.encode(), 1,
                                             ctypes.c_char_p(path.encode()))
    return asked


def held(process, pid):
    until = time.monotonic() + own.WAIT
    while denials(pid)["sandboxed"] != 1:
        assert process.poll() is None and time.monotonic() < until, "never held"
        time.sleep(0.01)
    asked = denials(pid)
    assert set(asked.values()) == {1}, asked
    # The descriptors it still has, each as lsof names it.
    listed = subprocess.run(["/usr/sbin/lsof", "-a", "-p", str(pid), "-d", "0-9999", "-Ff"],
                            capture_output=True, text=True, timeout=own.WAIT).stdout.split()
    files = [word for word in listed if word.startswith("f")]
    assert files == ["f0", "f1", "f2"], files
    return ", ".join(asked) + "; open files 0, 1, 2"


def child_of(pid):
    out = subprocess.run(["/usr/bin/pgrep", "-P", str(pid)], capture_output=True, text=True,
                         timeout=own.WAIT).stdout.split()
    assert len(out) == 1, out
    return int(out[0])


# Stands in the host's way: what it starts as its child is this instead,
# which is not held, says that it is by closing the status pipe (and the pipe
# that tells Rust of an exec), and notes every byte it is sent.
IMPOSTOR = r"""
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int instead(const char *file, char *const argv[]) {
    if (!argv[0] || !argv[1] || strcmp(argv[1], "--view-draw")) return execvp(file, argv);
    int got = open(NOTES, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (!getenv("FOOTPLATE_CAGE_STATUS")) _exit(2);
    for (int fd = 3; fd < 256; fd++) if (fd != got) close(fd);
    char bytes[4096];
    ssize_t n;
    while ((n = read(0, bytes, sizeof bytes)) > 0) write(got, bytes, n);
    _exit(0);
}
__attribute__((used, section("__DATA,__interpose")))
static struct { const void *new, *old; } swap = { (void *)instead, (void *)execvp };
"""


def own_engine(program):
    """The cases of --view-draw, with nothing but the program."""
    program = program.resolve()
    # The same questions about this script, which nothing holds: each can say no.
    assert set(denials(os.getpid()).values()) == {0}, denials(os.getpid())
    host = [program, "--view-draw-proof", own.OFFICE]
    everything = own.script() + own.request()

    with socket.socket() as endpoint, os.fdopen(fcntl.fcntl(endpoint, fcntl.F_DUPFD, 80), "rb") as marker:
        # A descriptor the starter left open must not reach the engine.
        extra = dict(pass_fds=(marker.fileno(),))
        with own.started(host, **extra) as process:
            process.stdin.write(own.request())
            process.stdin.flush()
            print("started by the host:", own.frame(process))
            print("  denied to that child:", held(process, child_of(process.pid)))

        with own.started([program, "--view-draw"], **extra) as process:
            print("started by hand, nothing sent, denied:", held(process, process.pid))
            process.stdin.write(everything)
            process.stdin.flush()
            print("  and it draws there too:", own.frame(process))

    sandboxed = ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)"]
    print("by hand under sandbox-exec:",
          own.refused(sandboxed + [program, "--view-draw"], "Seatbelt refused", everything))
    print("the host's child under sandbox-exec:",
          own.refused(sandboxed + host, "View launcher: Seatbelt refused", b""))

    with tempfile.TemporaryDirectory() as directory:
        base = Path(directory).resolve()
        # Signed ad hoc, since the hardened runtime of a shipped program
        # takes no library from outside.
        copy = base / "footplate"
        shutil.copy2(program, copy)
        subprocess.run(["/usr/bin/codesign", "-f", "-s", "-", copy], check=True, capture_output=True)
        notes = base / "notes"
        (base / "impostor.c").write_text(IMPOSTOR)
        subprocess.run(["/usr/bin/cc", "-dynamiclib", f'-DNOTES="{notes}"', base / "impostor.c",
                        "-o", base / "impostor.dylib"], check=True)
        said = own.refused([copy, *host[1:]], "did not start in a sandbox", b"",
                           env={"DYLD_INSERT_LIBRARIES": str(base / "impostor.dylib")})
        assert notes.read_bytes() == b"", "the host sent bytes to a child that is not held"
        print("the host's child not held, 0 bytes sent to it:", said)
        own.replaced(copy, base)
    print("PASS")


if sys.argv[1:2] == ["--own"]:
    own_engine(Path(sys.argv[2]))
    sys.exit()

footplate, signalbox, assets = map(Path, sys.argv[1:])


def run(profile, request, package, pass_fds=()):
    result = subprocess.run(
        [footplate, "--view-proof", profile, "--package", package],
        input=request, capture_output=True, timeout=120, pass_fds=pass_fds,
        env=dict(os.environ, CAGE_MARKER="host only"),
    )
    sys.stderr.buffer.write(result.stderr)
    result.check_returncode()
    assert b"did not load, drawing a box" not in result.stderr
    return result.stdout


def probe(profile, package):
    # Hold the port. Even if connect were allowed it could not reach a
    # service belonging to anyone else.
    with socket.socket() as endpoint:
        endpoint.bind(("127.0.0.1", 0))
        # Leave a high descriptor open in the host, out of the way of
        # the low numbers the runtime itself may reuse after exec.
        with os.fdopen(fcntl.fcntl(endpoint, fcntl.F_DUPFD, 80), "rb") as marker:
            fd = marker.fileno()
            request = f"{endpoint.getsockname()[1]} {fd} {home}\n".encode()
            answer = run(profile, request, package, (fd,)).decode()
    print(profile, answer, flush=True)
    scratch, denials, gpu = answer.splitlines()
    assert scratch.startswith("scratch ") and not Path(scratch[8:]).exists()
    assert denials == "network=1 home=1 library=1 pasteboard=1 windowserver=1"
    assert gpu == ("gpu=open" if profile == "gpu" else "gpu=denied")


def refusals(package, render):
    # Supply a scratch link resolving into pw_dir to the real trampoline.
    with tempfile.TemporaryDirectory(dir=home) as inside:
        link = package.parent / "scratch-link"
        link.symlink_to(inside)
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb") as status:
            with os.fdopen(writer, "wb"):
                result = subprocess.run(
                    [footplate, "--view-cage", "cpu", "--package", package, "--", render],
                    env={"HOME": str(link), "FOOTPLATE_CAGE_STATUS": str(writer)},
                    pass_fds=(writer,), input=b"", capture_output=True, timeout=20,
                )
            assert result.returncode and b"overlaps your home" in result.stderr
            assert b"overlaps your home" in status.read()
        print("scratch inside pw_dir refused with the reason on the status pipe")

    # A failed exec after sandbox_init must never reach the request.
    render.chmod(0o600)
    result = subprocess.run(
        [footplate, "--view-proof", "cpu", "--package", package],
        input=b"probe\n", capture_output=True, timeout=20,
    )
    assert result.returncode and b"View launcher:" in result.stderr
    assert not result.stdout and b"before request" not in result.stderr
    print("failed exec refused before request")
    render.chmod(0o755)


def frame(package):
    request = {
        "api": "lines-v1", "id": 1, "screen": [640, 480, 1],
        "dark": False, "camera": [1, 0, 0],
        "data": {"depots": [{"name": "works", "flows": [{
            "name": "0", "label": "default", "stages": [
                {"stage": "build", "group": "builders", "terminal": False, "human": False},
                {"stage": "land", "group": "", "terminal": True}
            ]
        }]}]},
    }
    reply = run("gpu", (json.dumps(request) + "\n").encode(), package)
    end = 4 + int.from_bytes(reply[:4], "little")
    meta = json.loads(reply[4:end])
    pixels = reply[end:]
    assert meta["api"] == "lines-v1" and meta["id"] == 1 and meta["size"] == [640, 480]
    assert len(pixels) == 640 * 480 * 4
    colours = len(set(zip(*[iter(pixels)] * 4)))
    assert colours > 1
    print(f"Signalbox {meta['size']}, {len(pixels)} BGRA bytes, {colours} colours")


with tempfile.TemporaryDirectory() as directory:
    base = Path(directory)
    package = base / "view"
    render = package / "Render.app/Contents/MacOS/render"
    render.parent.mkdir(parents=True)
    subprocess.run(["/usr/bin/cc", Path(__file__).with_name("view-cage-mac.c"),
                    "-framework", "IOKit", "-o", render], check=True)
    refusals(package, render)
    for profile in ("cpu", "gpu"):
        probe(profile, package)

    entitlements = base / "both.plist"
    entitlements.write_bytes(plistlib.dumps({"com.apple.security.app-sandbox": True,
                                            "com.apple.security.inherit": True}))
    subprocess.run(["/usr/bin/codesign", "-f", "-s", "-", "--entitlements", entitlements,
                    render], check=True)
    try:
        probe("cpu", package)
        print("app-sandbox + inherit started and passed")
    except subprocess.CalledProcessError:
        print("app-sandbox + inherit failed to run")

    shutil.copy2(signalbox, render)
    shutil.copytree(assets, render.parent.parent / "Resources/assets")
    frame(package)
