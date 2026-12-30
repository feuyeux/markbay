"""End-to-end check: real Chromium extension -> MarkBay loopback live bridge.

Build the harness first:
    cargo build --locked -p markbay-core --example live_bridge_harness

Then run with a Python that has Playwright installed (the CLI's Python 3.14).
"""

import json
import os
import queue
import subprocess
import threading
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
HARNESS = ROOT / "target/debug/examples/live_bridge_harness"
if os.name == "nt":
    HARNESS = HARNESS.with_suffix(".exe")


def harness_output(stream):
    # Windows select() only accepts sockets. Use one reader so buffered lines
    # remain available across successive waits for harness milestones.
    lines = queue.Queue()

    def read_lines():
        try:
            for line in stream:
                lines.put(line)
        finally:
            lines.put(None)

    threading.Thread(target=read_lines, daemon=True).start()
    return lines


def read_until(lines, needle, timeout=45):
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(f"timed out waiting for {needle!r}")
        try:
            line = lines.get(timeout=remaining)
        except queue.Empty as err:
            raise TimeoutError(f"timed out waiting for {needle!r}") from err
        if not line:
            raise RuntimeError(f"harness exited before {needle!r}")
        print("harness:", line.rstrip())
        if needle in line:
            return line


def bar_children(page):
    return page.evaluate(
        """async () => {
          const [root] = await chrome.bookmarks.getTree();
          const bar = root.children.find(n => n.folderType === 'bookmarks-bar' || n.id === '1');
          return (bar?.children ?? []).map(n => ({title: n.title, children: (n.children ?? []).map(c => c.title)}));
        }"""
    )


def test_live_bridge():
    with sync_playwright() as pw, TemporaryDirectory() as temp:
        root = Path(temp)
        data_dir = root / "data"
        user_data_dir = root / "profile"
        # Playwright uses `user_data_dir` as Chrome's User Data root; its
        # default profile directory is `Default`.
        profile_dir = user_data_dir / "Default"
        browser = subprocess.Popen(
            [str(HARNESS), str(data_dir), str(profile_dir)],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        context = None
        try:
            lines = harness_output(browser.stdout)
            read_until(lines, "READY")
            ext = data_dir / "MarkBay-Bridge"
            assert (ext / "manifest.json").is_file()
            assert (ext / "bridge.json").is_file()

            def launch():
                return pw.chromium.launch_persistent_context(
                    str(user_data_dir),
                    channel="chromium",
                    executable_path=os.environ.get("MARKBAY_TEST_CHROMIUM"),
                    headless=True,
                    args=[
                        f"--disable-extensions-except={ext}",
                        f"--load-extension={ext}",
                    ],
                )

            context = launch()
            worker = (
                context.service_workers
                or [context.wait_for_event("serviceworker", timeout=15000)]
            )[0]
            page = context.new_page()
            page.goto(worker.url.replace("background.js", "popup.html"))
            read_until(lines, "CONNECTED")

            # Seed a bookmark after connect. The extension reports this tree
            # change over the socket; the harness then pushes a full replacement.
            page.evaluate(
                """async () => {
                  const [root] = await chrome.bookmarks.getTree();
                  const bar = root.children.find(n => n.folderType === 'bookmarks-bar' || n.id === '1');
                  await chrome.bookmarks.create({parentId: bar.id, title: 'Old link', url: 'https://old.example/'});
                }"""
            )
            assert "Old link" in str(bar_children(page))
            read_until(lines, "APPLIED")

            # Exercise the old 250 ms suppression window before any disk wait.
            acknowledged = time.monotonic()
            page.evaluate(
                """async () => {
                  const [root] = await chrome.bookmarks.getTree();
                  const bar = root.children.find(n => n.folderType === 'bookmarks-bar' || n.id === '1');
                  await chrome.bookmarks.create({parentId: bar.id, title: 'Concurrent edit', url: 'https://concurrent.example/'});
                }"""
            )
            print(f"Browser edit after ACK: {(time.monotonic() - acknowledged) * 1000:.1f} ms")
            read_until(lines, "VERIFIED")
            deadline = time.monotonic() + 8
            disk_ok = False
            while time.monotonic() < deadline:
                disk = profile_dir / "Bookmarks"
                if disk.is_file():
                    roots = json.loads(disk.read_text(encoding="utf-8"))["roots"]
                    folders = roots["bookmark_bar"]["children"]
                    if (len(folders) == 9 and folders[0]["name"] == "MarkBay verified"
                            and folders[-1]["url"] == "https://concurrent.example/"
                            and sum(len(n.get("children", [])) for n in folders) == 134):
                        disk_ok = True
                        break
                time.sleep(0.1)
            assert disk_ok, "Chrome did not persist the applied tree to Bookmarks"

            children = bar_children(page)
            titles = [row["title"] for row in children]
            assert "MarkBay verified" in titles and "Concurrent edit" in titles, titles
            assert "Old link" not in titles, titles
            assert children[0]["children"] == ["Live link"]
            assert len(children) == 9
            assert sum(len(row["children"]) for row in children) == 134
            assert browser.wait(timeout=10) == 0
            context.close()
            context = launch()
            worker = (context.service_workers or [
                context.wait_for_event("serviceworker", timeout=15000)
            ])[0]
            page = context.new_page()
            page.goto(worker.url.replace("background.js", "popup.html"))
            assert bar_children(page) == children, "reopened profile differs from browser readback"
            # This disposable profile only has a local tree. An account-scoped
            # replacement must fail before touching any of the local links.
            rejected = worker.evaluate("""async () => {
              try { await applyDesiredScope("account", [[], [], []]); return false; }
              catch { return true; }
            }""")
            assert rejected and bar_children(page) == children
            print("Verified 134 links in 8 folders plus the immediate browser edit, "
                  "stale-write rejection, scope protection, disk persistence and restart.")
        finally:
            if context is not None:
                context.close()
            if browser.poll() is None:
                browser.kill()
                browser.wait()


if __name__ == "__main__":
    test_live_bridge()
