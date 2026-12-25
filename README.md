# MarkBay

**An account-first Chrome / Edge bookmark workbench** — a Dioxus 0.7.10 desktop application with a Rust core. It loads the accounts already present in Chrome or Edge, keeps bookmark management scoped to the selected account, and supports one-time copies to multiple accounts, guarded write-back, and automatic pre-save backups.

## Status

Initial release. On Windows the application builds, launches, and implements the main account, search, management, copy, save, and backup flows. Real Chrome 159 and Edge 144 each completed **20 real-browser round-trip iterations** on temporary profiles, verified through the browser's own bookmark manager after every round.

Builds on macOS/Linux, hosted CI runs, and real Sync-enabled profiles remain unverified. Back up a real browser account before its first save.

## Project structure

The repository follows the standard Dioxus 0.7 desktop layout at its root: a root package with `src/main.rs`, an `assets/` directory, and `Dioxus.toml`. The bookmark engine is a separate Cargo workspace member.

```text
.
├── Cargo.toml              Root Dioxus package and workspace manifest
├── Cargo.lock              Resolved dependency versions
├── Dioxus.toml             Dioxus CLI configuration
├── assets/
│   └── main.css            Application stylesheet
├── src/
│   ├── main.rs             Dioxus desktop entry point
│   ├── state.rs            Application state and bookmark operations
│   ├── ui.rs               Dioxus components and views
│   ├── i18n.rs             5-language UI localization (zh/en/fr/ru/ja)
│   └── icons.rs            Inline SVG + native window icon generator
├── crates/
│   └── markbay-core/       Bookmarks codec, account discovery, guard, backups, and save logic
├── README.md
├── CONTRACT.md
└── DEVELOPMENT.md
```

The root package is named `markbay` and its binary is also `markbay`. The `desktop` Cargo feature is enabled by default and activates `dioxus/desktop`. See [DEVELOPMENT.md](DEVELOPMENT.md) for the module map and development workflow, and [CONTRACT.md](CONTRACT.md) for the module contracts and safety invariants.

## Quick start

### Requirements

- Windows 10/11 with the WebView2 Evergreen Runtime (normally installed with Edge and Windows updates; install it from <https://developer.microsoft.com/microsoft-edge/webview2/> if missing)
- Rust stable (a toolchain from 2024 onward; this workspace was verified with `rustc 1.100.1`)
- No Dioxus CLI is required. If you have it installed, `dx serve --desktop` uses the same desktop feature.

From the repository root:

```powershell
cargo run
```

The Dioxus CLI alternative is:

```powershell
dx serve --desktop
```

### Browser data roots

By default the app reads:

- Chrome: `%LOCALAPPDATA%\Google\Chrome\User Data`
- Edge: `%LOCALAPPDATA%\Microsoft\Edge\User Data`

You can point it at custom user-data directories:

```powershell
$env:MARKBAY_CHROME_USER_DATA = "D:\path\to\Chrome\User Data"
$env:MARKBAY_EDGE_USER_DATA = "D:\path\to\Edge\User Data"
cargo run
```

> **Save safety:** Browsing is read-only, but a **save** writes to the `Bookmarks` file selected by these paths. Back up a real account before its first save. For experiments, copy a user-data directory to a disposable location and point the environment variables at that copy. The app blocks saves while the corresponding browser is running. Backups go to `%LOCALAPPDATA%\MarkBay\backups`.

For macOS/Linux setup, environment dependencies, and testing, see [DEVELOPMENT.md](DEVELOPMENT.md).

## Implemented

### Account-first workspace

- **Loaded-account rail** at the far left: grouped by Chrome / Edge with browser filter (`rail_filter`) and optional empty-account hiding; shows each avatar, account name, unsaved badge, and refresh action; click an avatar to switch accounts (or press `Ctrl+J` for the account switcher).
- Current-account card: avatar, account name, browser, e-mail, and number of unsaved changes for the current account; supports discarding an account's staged changes (undoable).
- Switching accounts switches the entire workspace: the folder tree, all bookmarks, duplicates, empty folders, search, create/drag/delete, and save context all apply only to the current account.
- Current-account scope: search covers only that account; `Ctrl+K` focuses the search field and `Esc` clears it; each account remembers its last view; unsaved changes are kept per account; theme and density preferences persist in `localStorage`.
- Accounts load from `Local State` → `profile.info_cache` plus `Preferences.account_info` (profile name, account display name, e-mail, last active time), preferring `AccountBookmarks` over local `Bookmarks` when present. Profiles with no account or no sign-in fall back to a local account. Chrome and Edge accounts are **never merged by e-mail**, and different profiles of the same browser are not merged either. If one profile has multiple sign-in identities, it appears once as one account because bookmarks are profile-scoped.
- Guest / System / ephemeral profiles are filtered out; zero-bookmark accounts are kept and sorted last; refresh reloads accounts; the account rail scrolls when there are many accounts.

### Bookmark management in the current account

- Three-region layout: account rail → current-account sidebar → main list; the current account's "All bookmarks / Duplicates / Empty folders" views and folder tree (Bookmarks bar / Other bookmarks / Mobile bookmarks).
- Multi-select (checkboxes / Ctrl / Shift), select all, Up/Down and Space/Enter navigation, F2 inline rename, Delete, undo/redo (based on a staged clone of the full account tree).
- Create bookmark (URL validation: only http/https, `https://` added when the scheme is missing, `javascript:` and similar rejected), create folder (name in place), edit URL, copy URL, open http/https link, delete, Move to…, drag to a folder or Before/After position inside the current folder (`Alt+↑/↓` nudges the focused row; cross-account drag is not supported).
- Exact-duplicate bookmark grouping (conservative canonical URL; scoped to the current account); empty-folder list.
- One-time 1→many copy: select a folder or bookmarks in the current account → choose several other accounts and a destination folder in each → preview per destination as "added / duplicate skipped" (duplicate checking includes the target folder's subtree) → generate new numeric IDs and new UUID v4s → stage the changes in the target accounts; one Ctrl+Z undoes the copy across all targets. No persistent mapping or synchronization is created.
- Save: top-right button (shows "Save K accounts · N items" when multiple accounts changed); a background-polled, fail-closed process guard checks the target browser and disables saving with a message if a live session is running; an explicit **退出 Chrome / Edge** action closes the browser only after user confirmation (graceful close first, then verified non-WebView browser PIDs); automatic pre-save backup; the service layer re-checks the guard between targets, performs self-checks, atomic replacement, and byte + parsed-structure read-back; success updates both baseline and staged trees (keeping rebased metadata and `sync_metadata`) and clears badges; partial failure keeps unsaved changes and undo/redo history for failed accounts.
- Backup and restore: list backups (surfacing I/O errors instead of hiding them); load a pre-save snapshot into that account's unsaved changes, review it, and save again (nothing is written immediately).
- Refresh with unsaved changes requires confirmation; read-only accounts (missing `Bookmarks`, or parse/validation failure) cannot be saved.
- Bookmark data comes from real browser fields and may contain any language. UI chrome supports runtime switching across Chinese, English, French, Russian, and Japanese (persisted in `localStorage`), with a streamlined top bar, icon-only MarkBay logo, hidden native menu bar, and drag-resizable three-column layout (double-click divider to reset). No external fonts, icons, or CDN are used.

### Save safety (Rust core)

- Strict, lossless Chromium `Bookmarks` codec: `version == 1`, three roots, unique numeric IDs and canonical UUIDs, URL/node structure validation; MD5 plus optional SHA-256 over the same byte stream (lowercase hex); the stored checksum is verified on read.
- Preserve unknown fields: top-level/root extras; Edge private fields (`source`, `show_icon`, `visit_count`, `meta_info`, …); `sync_metadata` kept verbatim; `checksum_sha256` written only if it was originally present.
- Before writing: target browser process guard (fail-closed, re-checked per target) → SHA-256 baseline comparison of the file → backup of the original bytes (directory plus manifest) → encode self-check → atomic replacement → byte equality and parsed-structure verification directly on the read-back bytes. If read-back fails, the backup is restored when safe, and writing is never retried automatically.
- Every save goes through `markbay_core::service::save_targets`; the UI layer never writes `Bookmarks` / `AccountBookmarks` directly.
- Re-read before write-back: if the browser changed only bookmark metadata or format during editing (real Chrome/Edge do this on close), lockstep-match baseline and current trees by baseline GUID (so new nodes reusing a deleted ID never inherit old metadata), keep the browser's root names/GUIDs, `roots.extra`, dates, extras, and `sync_metadata`, replay MarkBay's semantic edits onto the current file, and return the verified `saved_file` to keep baseline and staged state in sync. If bookmark **content** changed externally (add/delete/rename/move/URL change), remain **fail-closed** (block the write and keep unsaved changes), with no speculative three-way merge.
- No network access, no reading passwords, cookies, or sync tokens, and no changes to browser sign-in state. Account e-mails are used only for local display and never enter logs.

## Verification summary

Local verification on Windows (2026-12-26):

- `cargo test --workspace --locked` → **71 passed, 0 failed**: 10 root application tests (9 state + 1 icon), 10 core library tests, 27 codec tests, and 24 Windows-enabled platform tests (2 additional platform tests are `#[cfg(unix)]`).
- `cargo check --workspace --locked` → passed without warnings.
- `cargo check --locked --no-default-features --features desktop` → passed. This matches the feature selection the Dioxus CLI uses for a desktop build.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` → passed.

Real-browser verification (2026-12-25, Windows, temporary profiles):

- **Chrome 159.0.8154.113** and **Edge 144.0.3719.82** each passed 20 modified rounds plus a no-op round. After every round, the tree returned by the browser's own `chrome.bookmarks.getTree()` matched MarkBay's expected tree.
- For each browser, 21 saves attempted while the browser was running were blocked by the guard, 21 pre-save backups were byte-verified, and one metadata-only rebase was exercised after browser normalization on close.
- Quotes, backslashes, emoji, titles longer than 180 characters, eight-level directories, duplicate URLs, empty folders, and special query strings survived real-browser round-trips.

Not verified: Sync-enabled real profiles, older or other-OS browsers, macOS/Linux builds, hosted CI, a real browser after restore, and long-running large datasets.

## Not implemented / known gaps

- **Real Sync-enabled profiles are unverified**: real signed-in accounts, real `sync_metadata`, and Sync merge behavior have not been tested. Older Stable / Beta / Dev / Canary versions are also untested; future encrypted or account-scoped bookmark formats remain read-only.
- **Automatic replay / three-way merge for bookmark content changes is not implemented**: only metadata/format rewrites are safely rebased. If a browser or another program adds, deletes, renames, or moves bookmarks, a save fails closed and keeps the unsaved changes, which must be redone after reloading.
- **Drag-and-drop and intra-folder reordering (`perform_reorder`, `nudge_focused` / `Alt+↑/↓`) are implemented and unit-tested**, but runtime verification covered only the "Move to…" path; real mouse dragging has not been accepted yet.
- Editing gaps: no unsaved-changes prompt on exit, no persistent drafts, no list virtualization (the 50k-bookmark target is untested), no recently used/recently added views, and no HTML import/export, tags, notes, dead-link checks, cloud, extension bridge, or shared collections.
- **Cross-platform**: account paths, process matching, and app-data directories are implemented for Windows/macOS/Linux and covered by cross-platform pure-function tests; the Dioxus desktop code is cross-platform. However, macOS/Linux have not actually been built or run. Linux needs WebKitGTK and related dependencies; see [DEVELOPMENT.md](DEVELOPMENT.md).
- On real Windows data, roughly 23 loaded accounts is far more than the synthetic test data. The account rail scrolls by design but has no account filter yet, and empty accounts are shown by default.
- WebView2 startup: the locally installed WebView2 Runtime 142 starts correctly with the `with_on_window` show/focus fix in `src/main.rs`; install WebView2 Runtime if your machine lacks it. There is no automatic fallback that uses Edge as the WebView2 runtime.
- Release work not done: installer, code signing, auto-update, and release-build icon/protection. Release already hides the Windows console, and `MARKBAY_CDP_PORT` takes effect only in debug builds.

## Development and testing

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
cargo check --locked --no-default-features --features desktop
```

For details, see [DEVELOPMENT.md](DEVELOPMENT.md). Module boundaries and safety invariants are in [CONTRACT.md](CONTRACT.md).

## Next steps

1. Verify real Sync-enabled profiles, including real `sync_metadata` and cross-device behavior.
2. Complete semantic three-way reconciliation for externally changed bookmark content, the mouse drag path, an unsaved-changes prompt on exit, list virtualization for large datasets, and real multi-account loading.
3. Verify macOS/Linux builds and WebView behavior on real hardware.
4. After user validation, consider tags, notes, dead-link checks, and import/export.
