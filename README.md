# MarkBay

**MarkBay is a local-first, open-source bookmark manager for Google Chrome and Microsoft Edge** on macOS, Windows, and Linux, built with Rust and Dioxus. Clean up duplicate bookmarks, remove empty folders, and move or copy links between work and personal browser profiles—offline, with no cloud account, browser extension, or sync service required, and with automatic backups before every write.

## Features

- **Cross-profile bookmark transfer:** Copy bookmarks or entire folders from a work profile to a personal account, or between Chrome and Edge, with fresh IDs and subtree-level deduplication.
- **Duplicate bookmark finder:** Groups duplicate URLs ignoring fragments (`#section`) but keeping query parameters, so you can review and batch-delete safely.
- **Empty folder cleanup:** Find and delete empty bookmark folders in a couple of clicks.
- **Batch editing & multi-select:** Drag-and-drop, batch move, rename, 40-step undo/redo—all staged in memory and reviewed before touching disk.
- **Privacy-first & offline:** Reads local bookmark files directly without accessing cookies or passwords. Never uploads bookmarks to a third-party server.
- **Safe writes & automatic backups:** SHA-256 change detection, browser-process checks before replacing files, read-back verification, and one-click backup restore.

## FAQ

- **Is MarkBay a Chrome or Edge extension?** No. It is a cross-platform desktop app that edits local bookmark files directly, so it needs no browser extension permissions or store install.
- **Does MarkBay upload my bookmarks?** No. All reading, deduplication, and editing happen locally offline. Changes only sync if your browser's own sync service uploads the saved files.
- **Can it overwrite bookmarks changed by my browser?** It compares SHA-256 hashes and re-verifies file bytes before replacing a bookmark file. If titles, URLs, or folder structure changed externally, saving for that account stops to protect your data.

## Run from source

Requires Rust 1.95+ (enforced in [Cargo.toml](Cargo.toml) and [CI](.github/workflows/rust.yml)) and the platform webview:

- **Windows:** WebView2
- **macOS:** system WebKit
- **Linux:** WebKitGTK 4.1 and GTK 3 development packages

The `desktop` feature is enabled by default, so the Dioxus CLI is not needed:

```sh
cargo run --locked -p markbay
```

> **Before your first save, make a manual copy of your browser bookmarks.** Test saving and restoring on a non-synced test profile first, especially if browser sync is enabled.

## Editing and copying

1. **Pick an account.** MarkBay scans Chrome and Edge profile directories, including signed-out local profiles. If both `AccountBookmarks` and `Bookmarks` exist, only `AccountBookmarks` is used. Missing or unreadable files open read-only.
2. **Find links.** Search runs within the current account: every space-separated term must match the title, URL, or folder path. Use the smart views to jump straight to duplicates or empty folders.
3. **Stage changes.** Create, edit, drag, delete, or batch-move items. Drafts stay in memory when you switch accounts and support up to 40 undo/redo steps—review unsaved changes before quitting.
4. **Copy across accounts.** Pick bookmarks or folders, choose a target folder per account, and confirm after reviewing added and skipped counts. Copies get fresh node IDs and GUIDs and stay independent of the originals.

Duplicate detection ignores URL fragments but keeps query strings (`/guide#install` and `/guide#build` group together), so check anchors before deleting. Copies skip URLs already present in the target folder or its subfolders, and within each batch only the first occurrence of a new URL is copied.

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
| Bookmark editing | [edit.rs](src/state/edit.rs) · [movement.rs](src/state/movement.rs) · [copy.rs](src/state/copy.rs) · [history.rs](src/state/history.rs) |
| Save workflow | [ui/save.rs](src/ui/save.rs) · [state/save.rs](src/state/save.rs) |
| Profile discovery and process guard | [accounts.rs](crates/markbay-core/src/accounts.rs) · [guard.rs](crates/markbay-core/src/guard.rs) |
| Model and JSON codec | [model.rs](crates/markbay-core/src/model.rs) · [codec.rs](crates/markbay-core/src/codec.rs) |
| Dedup, copying, metadata merge | [ops.rs](crates/markbay-core/src/ops.rs) |
| Load, save, backups, file replace | [service.rs](crates/markbay-core/src/service.rs) · [fsutil.rs](crates/markbay-core/src/fsutil.rs) |

### Checks

```sh
cargo test --locked -p markbay-core
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

The first command runs just the bookmark engine tests. For custom profile directories in tests, pass temporary browser and data directories to `service::load_workspace_from`; format and platform cases live in [crates/markbay-core/tests/](crates/markbay-core/tests/).

### Dependency updates

Dependabot checks Cargo and GitHub Actions dependencies daily at 09:00 (Asia/Shanghai), grouping minor and patch bumps into a single PR. Grouped and individual minor/patch PRs are squash-merged automatically once CI passes; major version bumps open separate PRs for manual review (see [dependabot.yml](.github/dependabot.yml) and [dependabot-auto-merge.yml](.github/workflows/dependabot-auto-merge.yml)).
