"""What the two cage proofs ask of footplate's own engine for a person's
Lines view, on either system: scripts/test-view-cage-mac.py --own and
scripts/proof-view-linux.sh --own, which look at the child from outside. The
program has no self-test, so all of this drives it as anybody could.
"""
import contextlib
import json
import os
from pathlib import Path
import signal
import subprocess

OFFICE = (Path(__file__).resolve().parent.parent /
          "docs/design/2026-12-30-footplate-0xz4-own-lines-view/office.js")
SIZE = (800, 600)
BEADS = [f"w-{n}" for n in range(1, 7)]
# A child is waited for this long; it answers in well under a second.
WAIT = 20


def request(number=1):
    beads = [{"bead": bead, "tone": "none", "working": True} for bead in BEADS]
    stage = {"stage": "build", "lamp": "none", "terminal": False, "human": False,
             "group": "builders", "limit": None, "taken": len(beads), "beads": beads}
    flow = {"name": "0", "label": "default", "landings": [], "stages": [stage]}
    asked = {"api": "lines-v1", "id": number, "screen": [*SIZE, 1], "dark": False,
             "camera": [1, 0, 0], "data": {"depots": [{"name": "works", "flows": [flow]}]}}
    return json.dumps(asked).encode() + b"\n"


def script():
    return json.dumps(OFFICE.read_text()).encode() + b"\n"


@contextlib.contextmanager
def started(command, **options):
    """A process with its input held open, ended with its whole group."""
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, start_new_session=True, **options)
    try:
        yield process
    finally:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
        process.communicate()


def frame(process, number=1):
    """Reads one frame of the office, and says what it is."""
    def read(size):
        data = process.stdout.read(size)
        if len(data) != size:
            raise AssertionError(f"no whole frame: {process.stderr.read().decode().strip()}")
        return data

    signal.alarm(WAIT)
    head = json.loads(read(int.from_bytes(read(4), "little")))
    assert head.get("error") is None, head["error"]
    assert head["api"] == "lines-v1" and head["id"] == number and head["size"] == list(SIZE)
    assert sorted(bead for bead, _ in head["wagons"]) == BEADS, head["wagons"]
    pixels = read(SIZE[0] * SIZE[1] * 4)
    signal.alarm(0)
    colours = len(set(zip(*[iter(pixels)] * 4)))
    assert colours > 5, f"{colours} colours"
    return f"{SIZE[0]}x{SIZE[1]}, {len(head['wagons'])} wagons, {colours} colours"


def refused(command, words, sent, **options):
    """The command ends by itself with an error that has these words, answers
    nothing, and leaves every byte of `sent` in its input, which stays open."""
    reader, writer = os.pipe()
    with os.fdopen(reader, "rb") as left:
        with os.fdopen(writer, "wb") as pipe:
            pipe.write(sent)
            pipe.flush()
            result = subprocess.run(command, stdin=left, capture_output=True, timeout=WAIT, **options)
        said = result.stderr.decode().strip()
        assert result.returncode == 1 and words in said, (result.returncode, said)
        assert not result.stdout, result.stdout[:80]
        assert left.read() == sent, "the child read its input"
    return f"exit {result.returncode}, {len(sent)} of {len(sent)} bytes unread: {said}"


def replaced(copy, base):
    """A host whose program file is replaced while it runs starts no child.
    The script is a pipe, which holds the host between its start and that."""
    pipe = base / "office.js"
    os.mkfifo(pipe)
    with started([copy, "--view-draw-proof", pipe]) as process:
        with open(pipe, "wb") as text:
            new = base / "new"
            new.write_bytes(copy.read_bytes())
            new.chmod(0o755)
            new.rename(copy)
            text.write(OFFICE.read_bytes())
        out, said = process.communicate(timeout=WAIT)
    said = said.decode().strip()
    assert process.returncode == 1 and not out and "Restart footplate" in said, said
    print("the program replaced while the host runs:", said)
