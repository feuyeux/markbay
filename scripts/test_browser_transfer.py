"""Exercise the browser helper in an isolated Playwright Chromium profile."""
import hashlib
import json
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright, expect

ASSETS = Path(__file__).resolve().parents[1] / "crates/markbay-core/browser-transfer"
OLD = [[["Old", [["Before", "https://before.example/"]]]], [], []]
NEW = [
    [["AI", [["新书签", "https://test.example/"], ["Empty", []],
             ["Duplicate", "https://test.example/"]]]],
    [["Other", "https://test.example/#part"]], []
]


def write_task(ext, before, after):
    raw = json.dumps(before, ensure_ascii=False, separators=(",", ":")).encode()
    digest = hashlib.sha256(raw).hexdigest()
    task = {"source": "Source", "roots": after,
            "targets": [{"browser": "Chrome", "digest": digest, "label": "Test"}]}
    (ext / "task.json").write_text(json.dumps(task), encoding="utf-8")


def launch(pw, root, ext):
    context = pw.chromium.launch_persistent_context(
        str(root / "profile"), channel="chromium", headless=True,
        args=[f"--disable-extensions-except={ext}", f"--load-extension={ext}"])
    worker = (context.service_workers or [context.wait_for_event("serviceworker", timeout=12000)])[0]
    page = context.new_page()
    page.goto(worker.url.replace("open.js", "review.html"))
    return context, page


def click_apply(page):
    page.locator("#agree").check(timeout=4000)
    page.locator("#apply").click()
    expect(page.locator("#heading")).to_contain_text("替换并回读验证", timeout=8000)


def read_tree(page):
    return page.evaluate("async () => tree((await groups())[0])")


def test_transfer():
    with sync_playwright() as pw, TemporaryDirectory() as temp:
        root = Path(temp)
        ext = root / "ext"
        shutil.copytree(ASSETS, ext)
        write_task(ext, OLD, NEW)
        ctx, page = launch(pw, root, ext)
        expect(page.locator("#message")).to_contain_text("与预览不符")
        expect(page.locator("#apply")).to_be_hidden()
        page.evaluate("async nodes => insert((await groups())[0].roots[0].id, nodes)", OLD[0][0])
        page.reload()
        expect(page.locator("#agree")).to_be_enabled()
        expect(page.locator("#apply")).to_be_disabled()
        # Check for an external write between preview and confirmation.
        extra = page.evaluate("""async () => (await chrome.bookmarks.create({
          parentId:(await groups())[0].roots[0].id, title:"Concurrent"})).id""")
        page.locator("#agree").check()
        page.locator("#apply").click()
        expect(page.locator("#message")).to_contain_text("发生了变化")
        page.evaluate("id => chrome.bookmarks.remove(id)", extra)
        assert read_tree(page) == OLD
        write_task(ext, OLD, [[["Temp", []], ["Invalid", "invalid url"]], [], []])
        page.reload()
        page.locator("#agree").check()
        page.locator("#apply").click()
        expect(page.locator("#heading")).to_contain_text("替换未完成")
        assert read_tree(page) == OLD
        write_task(ext, OLD, NEW)
        page.reload()
        click_apply(page)
        assert read_tree(page) == NEW
        ctx.close()
        ctx, page = launch(pw, root, ext)
        assert read_tree(page) == NEW
        page.locator("#restore").click()
        click_apply(page)
        assert read_tree(page) == OLD
        ctx.close()


if __name__ == "__main__":
    test_transfer()
    print("Verified replacement, restart, backup restore and failure guards.")
