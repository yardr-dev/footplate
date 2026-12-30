"""Close the normal debug app, first without a page and then with one.

FOOTPLATE_SHOT opens Pages against the loopback fixture. Only a real
WebView2 navigation counts. The cage proof has a different exit path.
Each launch says when its window went, and what was in front and had the
keyboard as it was asked to close; one that has not exited in two seconds
fails with that, so that a window that never closed is told from a late exit.
"""

import ctypes as c
from ctypes import wintypes as w
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time

html = b"<!doctype html><title>Close check</title><p>Kept page</p>"
digest = hashlib.sha256(html).hexdigest()
user = dict(name="jo", cursor=5, notification_cursor=0)
at = "2026-12-10T16:05:00Z"
row = dict(id="pg-weekly", title="Weekly summary", originator="jo", version=1,
           published_at=at, author="yardmaster", shared=True)
file = dict(hash=digest, type="text/html; charset=utf-8", bytes=len(html), name="index.html")
note = dict(seq=6, kind="note", author="yardmaster", text="Summary", at=at, files=[file])
answers = dict(
    Head=20, Crew=[dict(name="yardmaster", enabled=True, state="running", status="idle")],
    Users=[user], GetUser=user, Peers=[], Settings=dict(operator="jo"),
    UserInbox=dict(mail=[], unread=0, last=0, **{"from": []}),
    UserNotifications=dict(notifications=[], unread=0, last=0),
    UserOpenAsks=dict(open=[], decided=[]), UserAsks=dict(open=[], decided=[]),
    Flows=dict(travelling=0, depots=[], unassigned=[]), Pages=[row],
    Bead=dict(id=row["id"], title=row["title"], stage="published", status="open",
              page_from="footplate-1wmf", notes=[note]),
)
stop = threading.Event()
loaded = threading.Event()


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path.startswith("/user/events"):
            self.send_response(200)
            self.send_header("Content-Type", "application/x-ndjson")
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            stop.wait()
        elif self.path == "/user/me":
            self.reply(b'{"user":"jo","said_by":"laptop","yard":"south"}')
        elif self.path == "/user/blobs/" + digest:
            self.reply(html, "text/html")
        else:
            self.send_error(404)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        key = self.path.split("/")[-1]
        self.reply(json.dumps(dict(result=answers.get(key, []))).encode())
        if key == "Routes":
            loaded.set()

    def reply(self, data, mime="application/json"):
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("X-Yardr-Revision", "fake")
        self.send_header("X-Yardr-Pid", "1")
        self.end_headers()
        self.wfile.write(data)


def footplate_window(pid):
    """Find this launch's visible footplate window."""
    ui = c.windll.user32
    found = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def visit(hwnd, _):
        owner = w.DWORD()
        ui.GetWindowThreadProcessId(w.HWND(hwnd), c.byref(owner))
        if owner.value == pid and ui.IsWindowVisible(w.HWND(hwnd)):
            title = c.create_unicode_buffer(512)
            ui.GetWindowTextW(w.HWND(hwnd), title, len(title))
            if title.value.lower() == "footplate":
                found.append(w.HWND(hwnd))
        return True

    ui.EnumWindows(visit, 0)
    if len(found) != 1:
        raise RuntimeError(f"Expected one footplate window for {pid}, found {found}")
    return found[0]


class GUITHREADINFO(c.Structure):
    _fields_ = [("cbSize", w.DWORD), ("flags", w.DWORD),
                ("hwndActive", w.HWND), ("hwndFocus", w.HWND),
                ("hwndCapture", w.HWND), ("hwndMenuOwner", w.HWND),
                ("hwndMoveSize", w.HWND), ("hwndCaret", w.HWND),
                ("rcCaret", w.RECT)]


def window_name(hwnd, own):
    """A window as its class and handle, footplate's own marked."""
    if not hwnd:
        return "no window"
    kind = c.create_unicode_buffer(256)
    c.windll.user32.GetClassNameW(w.HWND(hwnd), kind, len(kind))
    mark = " (footplate)" if hwnd == own else ""
    return f"{kind.value} {hwnd:#x}{mark}"


def front_window():
    """The window in front, as an int."""
    ui = c.windll.user32
    ui.GetForegroundWindow.restype = w.HWND
    return ui.GetForegroundWindow()


def keyboard(hwnd, thread):
    """What is in front, and what has the keyboard in footplate's thread."""
    ui = c.windll.user32
    front = window_name(front_window(), hwnd.value)
    info = GUITHREADINFO(cbSize=c.sizeof(GUITHREADINFO))
    if not ui.GetGUIThreadInfo(thread, c.byref(info)):
        return f"in front {front}, footplate's thread unreadable"
    return (f"in front {front}, "
            f"active {window_name(info.hwndActive, hwnd.value)}, "
            f"keyboard {window_name(info.hwndFocus, hwnd.value)}")


def close_window(hwnd, thread):
    """Post WM_CLOSE only to this launch's footplate window."""
    before = keyboard(hwnd, thread)
    if not c.windll.user32.PostMessageW(hwnd, 0x0010, 0, 0):
        raise c.WinError()
    return before


def quit_app(hwnd, thread):
    """Send the app's Windows Ctrl+Q action to this launch."""
    ui = c.windll.user32
    ui.ShowWindow(hwnd, 9)  # SW_RESTORE
    if not ui.SetForegroundWindow(hwnd) and front_window() != hwnd.value:
        raise RuntimeError(f"Could not focus footplate window {hwnd}")
    before = keyboard(hwnd, thread)
    ui.keybd_event(0x11, 0, 0, 0)  # VK_CONTROL down
    ui.keybd_event(ord("Q"), 0, 0, 0)
    ui.keybd_event(ord("Q"), 0, 2, 0)  # KEYEVENTF_KEYUP
    ui.keybd_event(0x11, 0, 2, 0)
    return before


def wait_to_exit(app, hwnd, start):
    """Wait up to 2 s from `start` for the exit, noting when the window went.

    Returns the exit status, None where it is still running, and the seconds
    after `start` at which footplate's window was gone, None where it stands.
    """
    ui = c.windll.user32
    gone = None
    while True:
        if gone is None and not ui.IsWindow(hwnd):
            gone = time.monotonic() - start
        left = start + 2 - time.monotonic()
        try:
            status = app.wait(timeout=max(0, min(left, 0.01)))
        except subprocess.TimeoutExpired:
            if left <= 0:
                return None, gone
            continue
        # An exit between two looks took the window with it.
        return status, time.monotonic() - start if gone is None else gone


def run(home, port, dwell, quit_action=False):
    pages = dwell is not None
    close_by = "Ctrl+Q" if quit_action else "WM_CLOSE"
    print("No page" if not pages else f"Pages open for {dwell}s after navigation, then {close_by}")
    address = f"http://127.0.0.1:{port}"
    config = home / "footplate"
    config.mkdir()
    token = config / "yard.token"
    token.write_text("yardr-dev-fake\n" + address + "\n")
    yard = dict(name="south", address=address, token_file=token.name, web_view=address)
    (config / "settings.json").write_text(json.dumps(dict(open="south", yards=[yard])))
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR", "PATH")}
    env.update(HOME=str(home), USERPROFILE=str(home), APPDATA=str(home),
               LOCALAPPDATA=str(home), TEMP=str(home), TMP=str(home))
    if pages:
        env["FOOTPLATE_SHOT"] = "pages"
    log = home / "output.txt"
    with log.open("wb") as out:
        app = subprocess.Popen(["target/debug/footplate.exe"], env=env,
                               stdout=out, stderr=subprocess.STDOUT)
        profile = config / "WebView2" / f"process-{app.pid}"
        try:
            until = time.monotonic() + 90
            while True:
                if app.poll() is not None or time.monotonic() > until:
                    raise RuntimeError("Window did not load")
                if pages:
                    output = log.read_bytes()
                    if b"WebView2 unavailable for kept pages" in output:
                        print("::notice::Skipping page launches on an unproved runtime")
                        pages = False
                    elif b"WebView2 navigation completed: success true" in output:
                        if not profile.is_dir():
                            raise RuntimeError(f"Missing profile at navigation: {profile}")
                        break
                if not pages and loaded.is_set():
                    break
                time.sleep(0.05)

            if pages and dwell:
                time.sleep(dwell)
            hwnd = footplate_window(app.pid)
            thread = c.windll.user32.GetWindowThreadProcessId(hwnd, None)
            send = quit_app if quit_action else close_window
            before = send(hwnd, thread)
            start = time.monotonic()
            after = keyboard(hwnd, thread)
            status, gone = wait_to_exit(app, hwnd, start)
            took = time.monotonic() - start
            window = "still open" if gone is None else f"gone after {gone:.3f}s"
            seen = f"window {window}; before the send: {before}; after it: {after}"
            if status is None:
                raise RuntimeError(
                    f"{close_by}: still running 2 s after the send; {seen}; "
                    f"at 2 s: {keyboard(hwnd, thread)}"
                )
            print(f"{close_by} to exit {status} in {took:.3f}s; {seen}")
            if status != 0:
                raise RuntimeError(f"Exit status {status}")
            if profile.exists():
                waited_line = (
                    "WebView2's browser process had not exited 1.25 s after "
                    f"the window closed; its folder {profile} is left for the next run"
                )
                output = log.read_text(errors="replace")
                if waited_line not in output:
                    raise RuntimeError(
                        f"WebView2 left {profile} without the quit-wait log line"
                    )
                removed_at_close = False
                print("left by the quit wait")
            else:
                removed_at_close = True
                print("clean close")
            if not removed_at_close:
                until = time.monotonic() + 10
                while True:
                    try:
                        shutil.rmtree(profile)
                        break
                    except FileNotFoundError:
                        break
                    except OSError as why:
                        if time.monotonic() >= until:
                            raise RuntimeError(
                                f"Browser process is still holding WebView2 folder "
                                f"{profile}: {why}"
                            )
                        time.sleep(0.2)
            return pages, removed_at_close
        finally:
            if app.poll() is None:
                app.kill()
                app.wait()
            print(log.read_text(errors="replace"))


with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    page_launches = 0
    removed_at_close = False
    try:
        for dwell, quit_action in ((None, False), (0, False), (0, False), (10, False), (0, True)):
            loaded.clear()
            # A failed launch may leave the browser holding its folder; the
            # error stands last in the log.
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
                drew, removed = run(Path(folder), server.server_port, dwell, quit_action)
                if dwell is not None and drew:
                    page_launches += 1
                    removed_at_close = removed_at_close or removed
                if dwell is not None and not drew:
                    break
        if page_launches and not removed_at_close:
            raise RuntimeError(
                "no page launch removed its WebView2 folder at close"
            )
    finally:
        stop.set()
        server.shutdown()
