"""End-to-end check: real Chromium extension -> MarkBay loopback live bridge.

Build the harness first:
    cargo build --locked -p markbay-core --example live_bridge_harness

Then run with a Python that has Playwright installed (the CLI's Python 3.14).
"""

import select
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
HARNESS = ROOT / "target/debug/examples/live_bridge_harness"


def read_until(proc, needle, timeout=45):
    deadline = time.monotonic() + timeout
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(f"timed out waiting for {needle!r}")
        ready, _, _ = select.select([proc.stdout], [], [], remaining)
        if not ready:
            raise TimeoutError(f"timed out waiting for {needle!r}")
        line = proc.stdout.readline()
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
            bufsize=1,
        )
        context = None
        try:
            read_until(browser, "READY")
            ext = data_dir / "MarkBay-Bridge"
            assert (ext / "manifest.json").is_file()
            assert (ext / "bridge.json").is_file()

            context = pw.chromium.launch_persistent_context(
                str(user_data_dir),
                channel="chromium",
                headless=True,
                args=[
                    f"--disable-extensions-except={ext}",
                    f"--load-extension={ext}",
                ],
            )
            worker = (
                context.service_workers
                or [context.wait_for_event("serviceworker", timeout=15000)]
            )[0]
            page = context.new_page()
            page.goto(worker.url.replace("background.js", "popup.html"))
            read_until(browser, "CONNECTED")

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
            read_until(browser, "APPLIED")

            deadline = time.monotonic() + 8
            disk_ok = False
            while time.monotonic() < deadline:
                disk = profile_dir / "Bookmarks"
                if disk.is_file() and "MarkBay Live" in disk.read_text(errors="ignore"):
                    disk_ok = True
                    break
                time.sleep(0.1)
            assert disk_ok, "Chrome did not persist the applied tree to Bookmarks"

            children = bar_children(page)
            titles = [row["title"] for row in children]
            assert "MarkBay Live" in titles, titles
            assert "Old link" not in titles, titles
            live_folder = next(row for row in children if row["title"] == "MarkBay Live")
            assert live_folder["children"] == ["Live link"], live_folder

            # Wait beyond the extension's self-event suppression, change the
            # browser tree externally, then let the harness save the app's
            # current tree again. The app's save must win.
            time.sleep(1)
            page.evaluate(
                """async () => {
                  const [root] = await chrome.bookmarks.getTree();
                  const bar = root.children.find(n => n.folderType === 'bookmarks-bar' || n.id === '1');
                  await chrome.bookmarks.create({parentId: bar.id, title: 'Concurrent edit', url: 'https://concurrent.example/'});
                }"""
            )
            read_until(browser, "OVERWROTE")
            assert not any(row["title"] == "Concurrent edit" for row in bar_children(page))
            page.close()
            context.close()
            context = None
            assert browser.wait(timeout=10) == 0
            print("Verified live sync, browser readback, and app-wins overwrite.")
        finally:
            if context is not None:
                context.close()
            if browser.poll() is None:
                browser.kill()
                browser.wait()


if __name__ == "__main__":
    test_live_bridge()
