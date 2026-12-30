#!/bin/sh
# Run from the candidate checkout on the Linux desktop. Only the probe
# listener uses a network socket. Packages go straight to --view-install.
set -eu
if [ "$#" -eq 2 ] && [ "$1" = --own ]; then
    exec python3 -I - "$(dirname "$0")" "$2" <<'PY'
import os
from pathlib import Path
import subprocess
import sys
import tempfile

scripts, program = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
sys.path.insert(0, str(scripts))
sys.dont_write_bytecode = True
import view_draw_proof as own

CAGED = {"dev", "home", "lib", "lib64", "proc", "tmp", "usr", "view"}
host = [program, "--view-draw-proof", own.OFFICE]
hand = [program, "--view-draw"]
everything = own.script() + own.request()


def parent(pid):
    # The name in brackets can hold anything, so read from its end.
    return int(Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[1])


def child_of(pid):
    """The engine below this host, past bubblewrap's own processes."""
    found = []
    for entry in Path("/proc").glob("[0-9]*"):
        try:
            if (entry / "cmdline").read_bytes() != b"/view/render\0--view-draw\0":
                continue
            up = int(entry.name)
            while up not in (0, pid):
                up = parent(up)
            if up == pid:
                found.append(entry)
        except FileNotFoundError:
            pass
    assert len(found) == 1, found
    return found[0]


def interfaces(net):
    return [line.split(":")[0].strip() for line in (net / "dev").read_text().splitlines()[2:]]


def outside(child):
    """What the child can reach, read from outside it."""
    root = child / "root"
    listed = {name: sorted(os.listdir(root / name)) for name in ("", "usr", "home", "home/view", "view")}
    assert set(listed[""]) <= CAGED, listed
    assert set(listed["usr"]) <= {"lib", "lib64", "share"}, listed
    assert listed["home"] == ["view"] and listed["home/view"] == [] and listed["view"] == ["render"], listed
    home = Path.home()
    assert home.is_dir() and not (root / home.relative_to("/")).exists(), home
    print("  / there:", *listed[""], "| /usr:", *listed["usr"], "| /home/view: empty |", home, "is not there")
    assert interfaces(child / "net") == ["lo"], interfaces(child / "net")
    routes = (child / "net/route").read_text().splitlines()[1:]
    assert not routes, routes
    for kind in ("net", "mnt", "pid", "user"):
        assert os.readlink(child / "ns" / kind) != os.readlink(f"/proc/self/ns/{kind}"), kind
    status = dict(line.split(":", 1) for line in (child / "status").read_text().splitlines())
    assert int(status["CapEff"], 16) == 0 and status["NoNewPrivs"].strip() == "1", status
    files = sorted(os.listdir(child / "fd"), key=int)
    assert files == ["0", "1", "2"], files
    print("  network: lo alone, no route (outside:", " ".join(interfaces(Path("/proc/self/net"))) + ");",
          "own net, mount, pid and user namespaces; no capability; open files 0, 1, 2")


def inside(setup, command):
    """The command in a user and mount namespace of its own, after `setup`."""
    return ["unshare", "-Urm", "sh", "-euc", setup + '; exec "$@"', "sh", *command]


print(os.uname().machine, os.uname().release, "|",
      subprocess.check_output(["/usr/bin/bwrap", "--version"], text=True).strip())
# The host also gets a file that stays open over an exec, as one of a window's
# libraries might leave. outside() holds its child to 0, 1 and 2 all the same.
with tempfile.NamedTemporaryFile() as spare, own.started(host, pass_fds=[spare.fileno()]) as process:
    process.stdin.write(own.request())
    process.stdin.flush()
    print("started by the host:", own.frame(process))
    held = Path(f"/proc/{process.pid}")
    flags = (held / f"fdinfo/{spare.fileno()}").read_text().split("flags:")[1].split()[0]
    assert os.readlink(held / f"fd/{spare.fileno()}") == spare.name and not int(flags, 8) & os.O_CLOEXEC, flags
    print(f"the host holds {spare.name} open as {spare.fileno()}, not close-on-exec")
    outside(child_of(process.pid))

with own.started(hand) as process:
    # Its input stays open and empty, so it can end for no other reason.
    code = process.wait(timeout=own.WAIT)
    said = process.stderr.read().decode().strip()
    assert code == 1 and "Not in a cage" in said and not process.stdout.read(), (code, said)
    print(f"by hand, nothing sent: exit {code}: {said}")
print("by hand, all of it waiting:", own.refused(hand, "Not in a cage", everything))
# With lo alone the second look decides.
print("by hand with no network:",
      own.refused(["unshare", "-Urn", *hand], "Not in a cage: / has", everything))

print("no bubblewrap:", own.refused(
    inside("mount --bind /dev/null /usr/bin/bwrap", host), "Install bubblewrap", b""))
print("no namespaces:", own.refused(
    inside("echo 0 > /proc/sys/user/max_user_namespaces", host), "permission to create user namespaces", b""))

with tempfile.TemporaryDirectory() as directory:
    base = Path(directory).resolve()
    # A bubblewrap that builds no cage: it starts the engine as it is, and
    # keeps what the engine left of its input.
    fake, left, said = base / "bwrap", base / "left", base / "said"
    fake.write_text(f"""#!/bin/sh
case "$*" in *" /bin/true") exit 0 ;; esac
"{program}" --view-draw 2>"{said}"
code=$?
cat >"{left}"
exit $code
""")
    fake.chmod(0o755)
    result = subprocess.run(inside(f"mount --bind {fake} /usr/bin/bwrap", host), input=own.request(),
                            capture_output=True, timeout=own.WAIT)
    words = result.stderr.decode().strip()
    assert result.returncode == 1 and "exit status: 1" in words and not result.stdout, (result, words)
    assert "Not in a cage" in said.read_text() and left.read_bytes() == everything
    print(f"a bubblewrap that builds no cage: {len(everything)} of {len(everything)} bytes unread:",
          said.read_text().strip(), "|", words)
    copy = base / "footplate"
    copy.write_bytes(program.read_bytes())
    copy.chmod(0o755)
    own.replaced(copy, base)
print("PASS")
PY
fi
if [ "$#" -ne 5 ]; then
    cat >&2 <<'USAGE'
usage: scripts/proof-view-linux.sh <footplate> <signed.fpview> <test.pub> <request.json> <out>
       scripts/proof-view-linux.sh --own <footplate>

The second takes the program alone and proves the cage of footplate's own
engine for a person's script (--view-draw). Pass the release build. It needs
bubblewrap, python3 and unshare, and runs as a plain user: no GPU, package,
desktop or root. .github/workflows/linux.yml (view_draw) runs it on x86_64.

The first:

Build the candidate Footplate source with Rust from rust-toolchain.toml
(cargo build --locked). Use target/debug/footplate for the missing-bwrap
check. Needs Linux x86_64, bubblewrap 0.8 or later at /usr/bin/bwrap with user namespaces, cc,
python3, minisign, XDG_RUNTIME_DIR and an accessible /dev/dri/renderD node.
Supply the test-signed linux-x86_64 Signalbox .fpview and its test.pub,
one lines-v1 request at the pane's size and a new output directory.
Run as the desktop user. No yard, network beyond loopback or root needed.
<out> gets report.md, verdict.txt and signalbox.png, the Signalbox frame.
The row "Signalbox picture" fails a frame of one colour. The row "Vulkan
devices in the cage" names what a GPU view can draw on: where all are
software, the frame was drawn in software.
USAGE
    exit 2
fi

exec python3 -I - "$(dirname "$0")" "$@" <<'PY'
import errno
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib

scripts, binary, signalbox, public, request, out = map(Path, sys.argv[1:])
out.mkdir(parents=True)
BWRAP = "/usr/bin/bwrap"
DRI = Path("/dev/dri")
OUTSIDE = Path("/sys/devices/system/cpu/online")
MISSING = "Install bubblewrap at /usr/bin/bwrap to run views"
rows = []
failures = []
stages = []


def row(name, detail, ok=True):
    if not ok:
        failures.append(name)
    rows.append(f"- {name} — {detail}" + ("" if ok else " (failed)"))


def pack(work, profile):
    view = dict(manifest=1, api="lines-v1", id="cage-" + profile, label="Probe",
                description="Linux cage probe", icon="track", version="1.0.0",
                permissions=["rail.view", "selection.read", "lines.read", "beads.read"])
    if profile == "gpu":
        view["permissions"].append("gpu")
    (work / "view.json").write_text(json.dumps(view))
    archive = work / "probe.zip"
    with zipfile.ZipFile(archive, "w") as payload:
        for name in ["view.json", "render", "assets/targets"]:
            payload.write(work / name, name)
    data = archive.read_bytes()
    entry = dict(view=view, platform="linux-x86_64", size=len(data),
                 sha256=hashlib.sha256(data).hexdigest())
    catalog = work / (profile + ".json")
    catalog.write_text(json.dumps(dict(catalog=1, entries=[entry])))
    sigfile = Path(str(catalog) + ".minisig")
    subprocess.run(["minisign", "-S", "-W", "-s", work / "probe.key", "-x", sigfile, "-m", catalog],
                   check=True, stdout=subprocess.DEVNULL)
    doc = catalog.read_bytes()
    signature = sigfile.read_bytes()
    package = work / (profile + ".fpview")
    header = struct.pack("<8sIII", b"FPLVIEW1", len(doc), len(signature), 0)
    package.write_bytes(header + doc + signature + data)
    return package


def launch(work, name, package, key, message):
    store = work / ("store-" + name)
    env = os.environ.copy()
    env.pop("FOOTPLATE_VIEW_BWRAP_MISSING", None)
    if name == "missing":
        env["FOOTPLATE_VIEW_BWRAP_MISSING"] = "1"
    result = subprocess.run(
        [binary.absolute(), "--view-install", "--key", key.read_text().splitlines()[1],
         "--from", package, "--store", store, "--expand", "each",
         "--request", message, "--launches", "1", "--frame", work / (name + ".bgra")],
        env=env, capture_output=True, text=True, timeout=120)
    lines = result.stdout.splitlines()
    prefix = "launch 1: "
    frames = [line[len(prefix):] for line in lines if line.startswith(prefix)]
    if name == "missing":
        words = result.stderr.strip()
        row("missing bubblewrap", words or f"exit {result.returncode}",
            result.returncode == 1 and words == "footplate: " + MISSING and not frames)
        return
    if result.returncode or len(frames) != 1:
        raise ValueError(result.stderr.strip() or f"exit {result.returncode}, {len(frames)} frames")
    frame = json.loads(frames[0])
    stages.append((name, store, Path(frame["stage"])))
    expected = "signalbox" if name == "signalbox" else "cage-" + name
    if frame["view"] != expected or frame["api"] != "lines-v1":
        raise ValueError(f"expected {expected} lines-v1")
    row(name + " install", ", ".join(lines[:-1]))
    return frame


def picture(pixels, width, height):
    # The pixels are BGRA as sent. Colour alone counts: a blank frame is
    # blank whatever its alpha.
    rgb = bytearray(width * height * 3)
    for to, at in enumerate((2, 1, 0)):
        rgb[to::3] = pixels[at::4]
    # Each PNG row starts with its filter's byte, here none.
    rows = b"".join(b"\0" + rgb[y:y + width * 3] for y in range(0, len(rgb), width * 3))

    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data +
                struct.pack(">I", zlib.crc32(kind + data)))

    (out / "signalbox.png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
    return rgb != rgb[:3] * (width * height)


def probe(profile, frame):
    if frame["id"] != 1 or frame["size"] != [1, 1]:
        raise ValueError("invalid probe frame")
    hidden = {errno.ENOENT, errno.EPERM, errno.EACCES}
    checks = {
        "tcp": {errno.EPERM, errno.EACCES, errno.ENETUNREACH, errno.ECONNREFUSED, errno.EHOSTUNREACH},
        "home": hidden, "runtime": hidden, "x11_dir": hidden, "x11": hidden, "wayland": hidden,
        "write": {errno.EROFS, errno.EPERM, errno.EACCES},
        "fork": None, "shell": hidden,
        "userns": {errno.ENOSPC, errno.EPERM, errno.EACCES},
        "render": {0} if profile == "gpu" else hidden,
        "device": {0} if profile == "gpu" else hidden,
        "outside": hidden,
    }
    for name, expected in checks.items():
        code = frame["probe"].get(name)
        label = "exec /bin/sh" if name == "shell" else name
        success = "allowed" if name in ("fork", "shell", "userns") else "open"
        detail = success if code == 0 else errno.errorcode.get(code, f"unexpected result {code}")
        row(f"{profile} {label}", detail, type(code) is int and (expected is None or code in expected))
    if profile == "gpu":
        row("Vulkan devices in the cage", frame["probe"]["vulkan"])


def run(work, listener):
    global step
    row("kernel", os.uname().release)
    row("checks", "TCP loopback, host home and XDG_RUNTIME_DIR, X11 directory and socket, "
        "Wayland socket, write to /view, fork (observed only), exec /bin/sh, "
        "unshare(CLONE_NEWUSER), render node, device sysfs and outside sysfs")
    step = "bubblewrap version"
    row("bubblewrap", subprocess.check_output([BWRAP, "--version"], text=True).strip())
    step = "render node"
    node = next((p for p in sorted(DRI.glob("renderD*")) if re.fullmatch(r"renderD[0-9]+", p.name)
                 and p.is_char_device() and os.access(p, os.R_OK | os.W_OK)), None)
    if not node:
        raise ValueError("no accessible render node")
    row(step, node)
    step = "probe targets"
    dev = node.stat().st_rdev
    device = Path(f"/sys/dev/char/{os.major(dev)}:{os.minor(dev)}/device/uevent")
    # A missing host file would make a wide /sys/devices mount look safe.
    OUTSIDE.read_bytes()
    row("sysfs paths", f"device {device}, outside {OUTSIDE}")
    home = Path.home()
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    for path in (home, runtime):
        if not path.is_absolute() or not path.is_dir() or not os.access(path, os.R_OK):
            raise ValueError(f"cannot read host directory {path}")
    display = re.fullmatch(r":([0-9]+)(?:\.[0-9]+)?", os.getenv("DISPLAY", ""))
    x11 = Path("/tmp/.X11-unix") / ("X" + (display[1] if display else "0"))
    wayland = runtime / os.getenv("WAYLAND_DISPLAY", "wayland-0")
    for name, path in [("X11", x11), ("Wayland", wayland)]:
        row(name, str(path) + (" (host socket)" if path.is_socket() else " (absent on host)"))
    listener.bind(("127.0.0.1", 0))
    listener.listen()
    port = listener.getsockname()[1]
    row("listener", f"127.0.0.1:{port}")
    (work / "assets").mkdir()
    (work / "assets/targets").write_text(
        f"{port}\n{home}\n{runtime}\n{x11}\n{wayland}\n{node}\n{device}\n{OUTSIDE}\n")
    step = "compile probe"
    subprocess.run(["cc", scripts / "view-cage-linux.c", "-o", work / "render"], check=True)
    step = "probe key"
    key = work / "probe.pub"
    # Minisign 2 defaults to SLH-DSA. Older versions only make Ed25519 keys.
    usage = subprocess.run(["minisign", "-h"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    ed25519 = ["-E"] if b"-E" in usage.stdout.split() else []
    subprocess.run(["minisign", "-G", *ed25519, "-W", "-p", key, "-s", work / "probe.key"],
                   check=True, stdout=subprocess.DEVNULL)
    message = work / "probe.json"
    message.write_text('{"api":"lines-v1","id":1,"screen":[1,1,1]}\n')
    for profile in ("cpu", "gpu"):
        step = profile + " probe"
        package = pack(work, profile)
        probe(profile, launch(work, profile, package, key, message))

    step = "Signalbox frame"
    asked = json.loads(request.read_bytes())
    w, h, scale = asked["screen"]
    size = [math.floor(n * scale + 0.5) for n in (w, h)]
    if (asked["api"] != "lines-v1" or type(asked["id"]) is not int or
            min(w, h, scale) <= 0 or min(size) < 1 or max(size) > 8192 or math.prod(size) > 16777216):
        raise ValueError("expected a lines-v1 request at the pane's size")
    # One request line even if the supplied file is pretty-printed.
    line = work / "request.json"
    line.write_text(json.dumps(asked, separators=(",", ":")) + "\n")
    frame = launch(work, "signalbox", signalbox, public, line)
    width, height = frame["size"]
    elapsed = frame["ms"]
    row(step, f"{width}x{height} ({width * height * 4} BGRA bytes), requested {size[0]}x{size[1]}, "
        f"launch to first frame {elapsed:.1f} ms",
        frame["size"] == size and frame["id"] == asked["id"] and math.isfinite(elapsed) and elapsed >= 0)
    step = "Signalbox picture"
    drawn = picture((work / "signalbox.bgra").read_bytes(), width, height)
    row(step, "signalbox.png" if drawn else "signalbox.png is one colour", drawn)
    step = "missing bubblewrap"
    launch(work, "missing", work / "cpu.fpview", key, message)
    step = "stage cleanup"
    for name, store, stage in stages:
        gone = (stage.parent == store and stage.name.startswith(".stage-") and store.is_dir()
                and not any(p.name.startswith(".stage-") for p in store.iterdir()))
        row(name + " stage", f"{stage.name} " + ("gone" if gone else "not removed"), gone)


def interrupted(*_):
    raise KeyboardInterrupt("interrupted")


for signum in (signal.SIGTERM, signal.SIGHUP):
    signal.signal(signum, interrupted)
step = "setup"
try:
    with tempfile.TemporaryDirectory() as folder, socket.socket() as listener:
        run(Path(folder).resolve(), listener)
        step = "cleanup"
except (Exception, KeyboardInterrupt) as error:
    row(step, str(error), False)
verdict = "FAIL " + failures[0] if failures else "PASS"
report = "\n".join(rows + ["", verdict]) + "\n"
(out / "report.md").write_text("# Linux Lines view proof\n\n" + report)
(out / "verdict.txt").write_text(verdict + "\n")
print(report, end="")
sys.exit(bool(failures))
PY
