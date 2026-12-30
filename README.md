# MarkBay

**MarkBay is a local-first bookmark manager for Google Chrome and Microsoft Edge** on macOS, Windows, and Linux. Use it to find duplicates, clean up empty folders, and copy an entire bookmark tree between profiles. It runs locally with Rust and Dioxus and requires no MarkBay account.

> **Edits sync automatically.** Connect the live bridge before editing an open, cloud-backed or encrypted profile. To edit an offline local profile, fully quit its browser first. MarkBay never closes the browser during autosave.

> **Updating from bridge 1.2 or earlier?** Start the new MarkBay build, then reload the unpacked extension on the extensions page in each profile. Version 1.3 verifies the requested bookmark scope and rejects writes based on outdated browser contents.

## Features

- **Cross-profile bookmark transfer** replaces the bookmarks in selected profiles with the source account’s full tree, including between Chrome and Edge.
- **Live browser sync:** After a one-time extension load, saves go over a token-authenticated loopback connection to the open Chrome / Edge profile and take effect immediately. Repeated saves keep working without reopening the browser.
- **Duplicate bookmark finder:** Groups duplicate URLs ignoring fragments (`#section`) but keeping query parameters, so you can review and batch-delete safely.
- **Empty folder cleanup:** Find and delete empty bookmark folders in a couple of clicks.
- **Batch editing & multi-select:** Drag-and-drop, batch move, rename, and up to 40 undo/redo steps. Undo and redo also sync automatically.
- **Real account avatars:** Shows the cached Google / Microsoft account picture from the browser profile, with a colored initial fallback when a profile uses a default avatar.
- **Browser cloud sync:** Detects Chrome Sync / Edge Sync for bookmarks and Chrome's account-scoped `AccountBookmarks` tree, shows each account's status, and preserves Chromium `sync_metadata` on save. The bridge communicates only over loopback.
- **Privacy-first & local:** Reads local bookmark files and cached profile pictures directly without accessing cookies, passwords, or sync tokens. Never uploads bookmarks to a third-party server.
- **Safe writes & automatic backups:** SHA-256 change detection, browser-process checks before replacing files, read-back verification, and backup restore with confirmation.

## FAQ

- **Is MarkBay a Chrome or Edge extension?** No. It is a cross-platform desktop app. For live sync, MarkBay provisions an unpacked local bridge extension (`MarkBay-Bridge`) in its data directory. Load it once from each browser profile's extensions page. It asks only for bookmarks, storage, offscreen and alarm permissions, connects only to `127.0.0.1`, and is not distributed through a store.
- **Does MarkBay upload my bookmarks?** MarkBay processes bookmarks locally. Your browser can sync changes to other devices if Chrome Sync or Edge Sync is enabled.
- **How do I check live sync?** Open **Cloud sync** and look for the **Live sync** badge next to the target profile. The browser’s cloud sync setting and the connection to MarkBay are separate.
- **Why did deleted bookmarks come back?** A browser can merge cloud bookmarks back into a file edited on disk. Connect the bridge before making replacements so the browser records deletions through its own API.
- **Can MarkBay overwrite browser edits?** MarkBay checks the browser tree against the last confirmed version before applying an edit. A live replacement uses several browser API calls, so avoid concurrent edits while it runs. If a conflict occurs, review the refreshed bookmarks before retrying.

## Run from source

Requires Rust 1.95+ (enforced in [Cargo.toml](Cargo.toml) and [CI](.github/workflows/rust.yml)) and the platform webview:

- **Windows:** WebView2
- **macOS:** system WebKit
- **Linux:** WebKitGTK 4.1 and GTK 3 development packages

The `desktop` feature is enabled by default, so the Dioxus CLI is not needed:

```sh
cargo run --locked -p markbay
```

On macOS, run this command from the repository (or run `sh scripts/run-macos.sh` standalone). Cargo launches `target/debug/MarkBay.app` through Launch Services; Windows and Linux run the compiled binary directly. On macOS, grant browser data access to **MarkBay** in System Settings → Privacy & Security → Files & Folders (or Full Disk Access) — MarkBay detects granted permissions automatically without restarting or manual rescanning. Your terminal and IDE do not need access. Running the bare `target/debug/MarkBay` executable bypasses this launch path.

The development app uses `com.markbay.app.dev`, separate from the packaged app (`com.markbay.app`). Unchanged builds skip re-signing automatically so macOS privacy grants stay valid. Local builds default to ad hoc signing (so macOS may ask again after code changes); to keep grants persistent across rebuilds, create a self-signed Code Signing certificate named `MarkBay Dev` in Keychain Access or set `MARKBAY_CODESIGN_IDENTITY`. Quit MarkBay with ⌘Q before rerunning Cargo after a rebuild. Interrupting Cargo only stops the launcher.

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

1. **Pick an account.** MarkBay scans Chrome and Edge profiles, including signed-out profiles. It prefers `AccountBookmarks` over `Bookmarks` and skips missing, unreadable, and read-only accounts.
2. **Connect the bridge.** Click **Install** (or **Connect** for already-installed profiles) next to any account in the sidebar, **Cloud sync**, or **Copy all bookmarks**. MarkBay automatically opens the exact Chrome / Edge profile with an interactive setup guide, highlights the `MarkBay-Bridge` folder in Finder / Explorer, copies its path, and detects the connection live. Once installed, already-installed profiles wake in one click and future MarkBay upgrades reload the extension automatically. MarkBay never modifies browser preferences or developer mode. A connection requires a unique extension instance in the matching profile and the expected bookmark scope. Ambiguous or missing matches stay offline.
3. **Find and edit links.** Search matches every space-separated term against the title, URL, or folder path in the current account. Duplicate detection ignores URL fragments but keeps query strings. Check anchors before deleting duplicates.
4. **Copy an account.** Click **Copy all bookmarks** or use **Sync once** to target the other browser. Check the destination accounts and review the list before confirming. Every copy uses the entire source tree, even with a search or selection active. **An empty source clears every confirmed target.** If a reviewed tree changes before confirmation, review the selection again. Undo reverses a batch in one step. A failed save or external change clears undo and redo history for the affected profile.

## Avatars and cloud sync

- **Avatars:** MarkBay reads the cached account picture inside each browser profile (`gaia_picture_file_name`, typically `Google Profile Picture.png` for Chrome or `Edge Profile Picture.png` for Edge). Only a single regular image file inside the profile directory is accepted (PNG, JPEG, GIF, or WebP, up to 2 MiB); it is embedded as a local `data:` URL, never fetched from a remote URL. Profiles using the browser's default avatar, local profiles, and missing/invalid image files keep the colored initial fallback.
- **Sync status:** **Cloud sync** lists every account as browser sync, account bookmarks (`AccountBookmarks`), both, or local only. The status comes from read-only flags in local `Local State` / `Preferences` metadata and can lag the browser's actual state.
- **Live updates** travel over an authenticated loopback WebSocket to the extension, which applies changes through `chrome.bookmarks`. MarkBay checks the returned titles, URLs, folder structure and order against the requested tree. Chrome or Edge then handles persistence and any cloud sync.
- **Live sync offline** means the profile has no active connection to MarkBay. For cloud profiles, open the target browser profile and follow the extension instructions in **Cloud sync**. A successful disk write alone cannot confirm that the browser accepted the changes.

## Saving and recovery

Wait for **Syncing…** to finish before quitting or rescanning. If you make more edits to a busy profile, MarkBay combines them into one follow-up save. Other profiles can sync independently.

- **Disk saves** compare SHA-256 hashes and preserve browser metadata when only formatting or metadata changed. Changes to titles, URLs, hierarchy, or order block the write. MarkBay checks the browser process and original bytes again before replacing the file, then verifies the result. Existing browser backup files are left intact. If encrypted bookmark files are present, use live sync instead.
- **Failed saves** return the affected profile to its last confirmed tree and cancel queued changes based on the failed edit. Other successful saves stand. If readback fails, inspect the browser and file before retrying because the write may already have occurred.
- **Automatic backups** capture the original local file before disk writes. Ordinary live edits share a backup for up to 60 seconds per profile. Full replacements and restores request a fresh backup. When the browser has not flushed its latest changes, the backup uses the last verified live tree.
- **Restore** opens from **Backups & Restore**. Select **Restore now** for a snapshot whose original account is loaded and writable. Check the account, path, and timestamp in the confirmation dialog. Confirming immediately queues a full replacement.

Each backup stores a bookmark snapshot plus `manifest.json`, verified on load by path, byte length, and SHA-256. Snapshots contain full URLs and titles—treat them as private data.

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
| Live browser bridge | [live_bridge.rs](crates/markbay-core/src/live_bridge.rs) · [ws.rs](crates/markbay-core/src/ws.rs) · [browser-bridge/](crates/markbay-core/browser-bridge/) · [live.rs](src/live.rs) · [disk.rs](src/live/disk.rs) |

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

On Windows, use `python` instead of `python3`. To use an existing Chromium build, set `MARKBAY_TEST_CHROMIUM` to its executable path. The test uses a temporary profile. It checks an edit immediately after acknowledgement, rejection of a stale update, persistence across a browser restart, and refusal to write to an unavailable scope.

### Dependency updates

Dependabot checks Cargo and GitHub Actions dependencies daily at 09:00 (Asia/Shanghai), grouping minor and patch bumps into a single PR. Grouped and individual minor/patch PRs are squash-merged automatically once CI passes; major version bumps open separate PRs for manual review (see [dependabot.yml](.github/dependabot.yml) and [dependabot-auto-merge.yml](.github/workflows/dependabot-auto-merge.yml)).
