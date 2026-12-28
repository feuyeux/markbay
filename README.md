# MarkBay

**MarkBay is a local-first, open-source bookmark manager for Google Chrome and Microsoft Edge** on macOS, Windows, and Linux, built with **Rust** and **Dioxus**. Clean up duplicate bookmarks, remove empty folders, and move or copy links between work and personal browser profiles. It needs no MarkBay account or separate sync service, and it works alongside the cloud sync your browser already provides. With the optional local bridge extension loaded once per browser profile, a save in MarkBay is applied immediately through the browser's own bookmarks API — no quitting the browser and no manual replacement.

## Features

- **Cross-profile bookmark transfer:** Copy selected bookmarks with their folder paths or replace a whole bookmark tree across profiles, including Chrome to Edge and Edge to Chrome. On synced accounts, **Replace in browser** uses the browser API so deleted bookmarks do not merge back from the cloud.
- **Live browser sync:** After a one-time extension load, saves go over a token-authenticated loopback connection to the open Chrome / Edge profile and take effect immediately. Repeated saves keep working without reopening the browser.
- **Duplicate bookmark finder:** Groups duplicate URLs ignoring fragments (`#section`) but keeping query parameters, so you can review and batch-delete safely.
- **Empty folder cleanup:** Find and delete empty bookmark folders in a couple of clicks.
- **Batch editing & multi-select:** Drag-and-drop, batch move, rename, 40-step undo/redo—all staged in memory and reviewed before touching disk.
- **Real account avatars:** Shows the cached Google / Microsoft account picture from the browser profile, with a colored initial fallback when a profile uses a default avatar.
- **Browser cloud sync:** Detects Chrome Sync / Edge Sync for bookmarks and Chrome's account-scoped `AccountBookmarks` tree, shows each account's status, and preserves Chromium `sync_metadata` on save. MarkBay itself makes no network requests.
- **Privacy-first & local:** Reads local bookmark files and cached profile pictures directly without accessing cookies, passwords, or sync tokens. Never uploads bookmarks to a third-party server.
- **Safe writes & automatic backups:** SHA-256 change detection, browser-process checks before replacing files, read-back verification, and one-click backup restore.

## FAQ

- **Is MarkBay a Chrome or Edge extension?** No. It is a cross-platform desktop app. For live sync, MarkBay provisions an unpacked local bridge extension (`MarkBay-Bridge`) in its data directory. Load it once from each browser profile's extensions page. It asks only for bookmarks, storage, offscreen and alarm permissions, connects only to `127.0.0.1`, and is not distributed through a store.
- **Does MarkBay upload my bookmarks?** No. MarkBay itself makes no network requests; reading, deduplication, and editing happen locally. Changes reach other devices only when your browser's own Chrome Sync / Edge Sync uploads the saved files.
- **How do I use cloud sync with MarkBay?** Sign in and enable bookmark sync in Chrome or Edge. For immediate changes, connect live sync once in that profile (see below) and press **Save changes** in MarkBay. Without a live connection, quit the browser first and save the local file, then reopen it. To load changes downloaded from another device, rescan accounts. Open **Cloud sync** (sidebar footer or the More menu) to see which accounts have sync enabled or live-connected. MarkBay does not read credentials or trigger uploads itself.
- **Why did replaced bookmarks come back after reopening Chrome or Edge?** Browser sync does not treat an external file replacement as a sync deletion, so it can merge the old cloud bookmarks back in. Connect live sync first and save again: the bridge deletes and recreates the tree through the browser API, which produces proper sync changes. A rescan only reloads local files and cannot fix the remote copy.
- **Can it overwrite bookmarks changed by my browser?** Yes. With live sync connected, **Save changes** applies MarkBay's current tree through `chrome.bookmarks` and wins over changes made in the browser. Without live sync, the local-file path compares SHA-256 hashes and stops if titles, URLs, or folder structure changed externally.

## Run from source

Requires Rust 1.95+ (enforced in [Cargo.toml](Cargo.toml) and [CI](.github/workflows/rust.yml)) and the platform webview:

- **Windows:** WebView2
- **macOS:** system WebKit
- **Linux:** WebKitGTK 4.1 and GTK 3 development packages

The `desktop` feature is enabled by default, so the Dioxus CLI is not needed:

```sh
cargo run --locked -p markbay
```

> **Before your first save, make a manual copy of your browser bookmarks.** Test saving and restoring on a disposable test profile first, especially if browser sync is enabled.

## Build distribution packages

The release script runs on macOS, Windows, and Linux and uses Dioxus's native bundlers. It cannot cross-package, so run it once on each target operating system (or let [release.yml](.github/workflows/release.yml) run the matrix for you):

```sh
cargo install --locked dioxus-cli --version 0.7.10
python3 scripts/build_dist.py
```

On Windows, invoke it as `python scripts\build_dist.py` (or `py -3 scripts\build_dist.py`). It requires Python 3.9+, the Rust toolchain and desktop dependencies listed above, and a Dioxus CLI that matches the version recorded for `dioxus` in [Cargo.lock](Cargo.lock). Pass the executable with `--dx PATH` if `dx` is not on `PATH`.

On Ubuntu/Debian, install the Dioxus Linux build prerequisites first:

```sh
sudo apt-get install --yes libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev \
  libudev-dev libayatana-appindicator3-dev libxdo-dev libglib2.0-dev libssl-dev \
  librsvg2-dev pkg-config patchelf
```

| Platform | Artifacts written to `dist/` |
| --- | --- |
| macOS | `MarkBay-<version>-macos-<arch>.dmg` |
| Windows | `MarkBay-<version>-windows-<arch>-setup.exe` (NSIS) |
| Linux | `MarkBay-<version>-linux-<arch>.AppImage`, `.deb` |

Each run also writes `SHA256SUMS-<platform>-<arch>.txt` next to the artifacts. Pushing a `v*` tag (for example `v0.1.0`) runs the Release workflow, which builds macOS arm64 and x86_64, Linux x86_64, and Windows x86_64 bundles, uploads them to a GitHub Release, and adds a combined `SHA256SUMS`. A manual workflow run builds the same artifacts without creating a release. The installers are unsigned; configure macOS signing/notarization and Windows code signing before distributing them to end users.

## Editing and copying

1. **Pick an account.** MarkBay scans Chrome and Edge profile directories, including signed-out local profiles. If both `AccountBookmarks` and `Bookmarks` exist, only `AccountBookmarks` is used. Missing or unreadable files open read-only.
2. **Find links.** Search runs within the current account: every space-separated term must match the title, URL, or folder path. Use the smart views to jump straight to duplicates or empty folders.
3. **Stage changes.** Create, edit, drag, delete, or batch-move items. Drafts stay in memory when you switch accounts and support up to 40 undo/redo steps—review unsaved changes before quitting.
4. **Copy a selection.** Pick bookmarks or folders and choose **Copy to accounts**. The default **Append with folders** keeps their original paths. **Choose folder** lets you pick a destination for each account and skips duplicate URLs.
5. **Sync from Chrome to Edge.** Click **Chrome → Edge Sync once** below the current account. Check the Edge accounts you want to replace and review the confirmation. Switching to an Edge source reverses the direction. This shortcut is also available under **Cloud sync**. It starts a one-time copy and leaves all targets unchecked.
6. **Copy an entire account.** In the source account’s sidebar, click **Copy all bookmarks**. Select **Append with folders** or **Clear target and copy all**, then check one or more Chrome or Edge accounts. Replacement uses the entire current source draft, regardless of search or selection. Review the target list before confirming. It replaces all target bookmarks, including unsaved edits. An empty source clears the targets. You can undo the batch in one step before saving.
7. **Turn on live browser sync.** Click the **Live sync** pill in the top bar (or **Cloud sync** in the sidebar). MarkBay provisions `<data dir>/MarkBay-Bridge` and shows its path. Open the target profile, visit `chrome://extensions` or `edge://extensions`, enable Developer mode, and use **Load unpacked** to select that folder. This is needed once per browser profile. When the pill turns green, a normal **Save changes** from MarkBay is applied immediately through `chrome.bookmarks`, even while the browser is running. The **Replace in browser** manual flow remains available as a fallback when live sync is not connected.

Both **Append with folders** and **Clear target and copy all** match the bookmarks bar, other bookmarks, and mobile bookmarks to their counterparts. They preserve order, empty folders and repeated URLs. Appending adds the copied folders alongside any existing folders of the same name. Each target keeps its own root names and sync metadata. Copies get fresh node IDs and GUIDs.

Duplicate detection ignores URL fragments but keeps query strings (`/guide#install` and `/guide#build` group together), so check anchors before deleting. Only **Choose folder** skips URLs already present in the target folder or its subfolders, and within each batch only the first occurrence of a new URL is copied.

## Avatars and cloud sync

- **Avatars:** MarkBay reads the cached account picture inside each browser profile (`gaia_picture_file_name`, typically `Google Profile Picture.png` for Chrome or `Edge Profile Picture.png` for Edge). Only a single regular image file inside the profile directory is accepted (PNG, JPEG, GIF, or WebP, up to 2 MiB); it is embedded as a local `data:` URL, never fetched from a remote URL. Profiles using the browser's default avatar, local profiles, and missing/invalid image files keep the colored initial fallback.
- **Sync status:** **Cloud sync** lists every account as browser sync, account bookmarks (`AccountBookmarks`), both, or local only. The status comes from read-only flags in local `Local State` / `Preferences` metadata and can lag the browser's actual state.
- **How sync happens:** With live sync connected, **Save changes** sends the staged tree over an authenticated loopback WebSocket to the extension, which applies it through `chrome.bookmarks` — this is authoritative even if the browser was edited externally. Chrome / Edge then persists and uploads those changes normally. Without a connection, MarkBay edits the local bookmark file as before. Because browser sync cannot treat an externally rewritten tree as a proper deletion, a full local replacement on a synced account may merge old cloud bookmarks back — use live sync or the manual **Replace in browser** flow there. MarkBay never signs in, reads sync tokens, or sends bookmarks over the network.

## Saving and recovery

Click **Save changes** to review all dirty accounts, fully quit those browsers (including background processes), then click **Backup & Save**. Saves run in the background per account with editing paused, and only one MarkBay instance can save to a data directory at a time. If one account fails, changes already saved for other accounts are kept.

- **File changed on disk:** MarkBay compares SHA-256 hashes first. Formatting or metadata-only changes are merged with your draft; changes to titles, URLs, hierarchy, or order block saving for that account. Reloading discards unsaved drafts.
- **Changed mid-save:** After writing the temp file, MarkBay rechecks browser processes and byte-compares the original before replacing it. External tools don't respect MarkBay's lock, so keep browsers closed until saving finishes.
- **Read-back check failed:** Your backup and draft are kept and nothing is rolled back automatically—inspect the file on disk first so you don't overwrite another process's changes.
- **Undoing a saved change:** Open **Backups & Restore**, pick a snapshot by original path and timestamp, and click **Load draft** (the path must belong to a loaded, writable account). Review the draft and save again; MarkBay backs up the current file first.

Each backup stores the original file plus `manifest.json`, verified on load by path, byte length, and SHA-256. Snapshots contain full URLs and titles—treat them as private data.

| OS | Default backup directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\MarkBay\backups` |
| macOS | `~/Library/Application Support/MarkBay/backups` |
| Linux | `$XDG_DATA_HOME/MarkBay/backups`, or `~/.local/share/MarkBay/backups` if unset |

## Code map

| Area | Start here |
| --- | --- |
| Window, UI, shortcuts | [main.rs](src/main.rs) · [ui.rs](src/ui.rs) · [keyboard.rs](src/ui/keyboard.rs) · [main.css](assets/main.css) |
| Accounts and search | [state.rs](src/state.rs) · [accounts.rs](src/state/accounts.rs) · [search.rs](src/state/search.rs) |
| Avatars and cloud-sync status | [accounts.rs](crates/markbay-core/src/accounts.rs) · [ui/sync.rs](src/ui/sync.rs) · [navigation.rs](src/ui/navigation.rs) |
| Bookmark editing | [edit.rs](src/state/edit.rs) · [movement.rs](src/state/movement.rs) · [copy.rs](src/state/copy.rs) · [history.rs](src/state/history.rs) |
| Save workflow | [ui/save.rs](src/ui/save.rs) · [state/save.rs](src/state/save.rs) |
| Profile discovery and process guard | [accounts.rs](crates/markbay-core/src/accounts.rs) · [guard.rs](crates/markbay-core/src/guard.rs) |
| Model and JSON codec | [model.rs](crates/markbay-core/src/model.rs) · [codec.rs](crates/markbay-core/src/codec.rs) |
| Dedup, copying, metadata merge | [ops.rs](crates/markbay-core/src/ops.rs) |
| Load, save, backups, file replace | [service.rs](crates/markbay-core/src/service.rs) · [fsutil.rs](crates/markbay-core/src/fsutil.rs) |
| Synced-account replacement helper | [browser_transfer.rs](crates/markbay-core/src/browser_transfer.rs) · [browser-transfer/](crates/markbay-core/browser-transfer/) · [ui/transfer.rs](src/ui/transfer.rs) |
| Live browser bridge | [live_bridge.rs](crates/markbay-core/src/live_bridge.rs) · [ws.rs](crates/markbay-core/src/ws.rs) · [browser-bridge/](crates/markbay-core/browser-bridge/) · [live.rs](src/live.rs) |

### Checks

[ohmyrust](https://github.com/agnogad/ohmyrust) v0.5.0 is the project's pre-compile guardrail. Install it with `cargo install --locked ohmyrust --version 0.5.0`, then run the full verification gate:

```sh
ohmyrust doctor --cwd .
ohmyrust gate --cwd . --strict --receipt
```

`gate` runs the zero-compile audit, `cargo fmt --check`, clippy with warnings denied, the workspace tests, doctests, `cargo deny check`, and `cargo machete`. Its receipt is written to `.ohmyrust/receipt.json` (git-ignored). A `degraded` step means a required tool was missing—not that the check passed. Use `ohmyrust inspect .ohmyrust/receipt.json` to read the receipt; `just check`, `just test`, and `just gate` expose the common tasks.

Project configuration lives in [clippy.toml](clippy.toml), [deny.toml](deny.toml), the workspace `[lints]` tables, and [.ohmyrust/project.json](.ohmyrust/project.json). The file-scoped waivers in the project file cover only the listed legacy structural findings (large files, clone density, and raw boolean flags); any unwaived finding still fails `ohmyrust audit --strict`. The [ohmyrust agent skill](.agents/skills/ohmyrust/) is vendored in the repository. GitHub CI runs the strict audit through `agnogad/ohmyrust@v0.5.0` and runs formatting, clippy, and tests on the minimum supported Rust version.

For a narrower loop:

```sh
cargo test --locked -p markbay-core
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

The first command runs just the bookmark engine tests. For custom profile directories in tests, pass temporary browser and data directories to `service::load_workspace_from`; format and platform cases live in [crates/markbay-core/tests/](crates/markbay-core/tests/).

The loopback bridge has a real-browser end-to-end check (requires Playwright Chromium):

```sh
cargo build --locked -p markbay-core --example live_bridge_harness
python3 scripts/test_live_bridge.py
```

### Dependency updates

Dependabot checks Cargo and GitHub Actions dependencies daily at 09:00 (Asia/Shanghai), grouping minor and patch bumps into a single PR. Grouped and individual minor/patch PRs are squash-merged automatically once CI passes; major version bumps open separate PRs for manual review (see [dependabot.yml](.github/dependabot.yml) and [dependabot-auto-merge.yml](.github/workflows/dependabot-auto-merge.yml)).
