# MarkBay development contract (v1)

This contract defines the module boundaries, ownership, and safety invariants of MarkBay. Product scope is frozen at the v0.4 account-first design: do not add tags or notes, dead-link checking, shared collections, automatic sync, or cross-account all-bookmarks views.

## Repository map and ownership

| Path | Owner | Purpose |
|---|---|---|
| `Cargo.toml`, `Cargo.lock`, `Dioxus.toml` | lead | root Dioxus package, workspace, resolved dependencies, and CLI configuration |
| `src/**`, `assets/main.css` | ui-dev | Dioxus 0.7.10 desktop UI, stylesheet, state, and interactions |
| `crates/markbay-core/src/model.rs`, `src/lib.rs` | lead | shared lossless model and module exports |
| `crates/markbay-core/src/codec.rs`, `tests/codec.rs` | codec-dev | Chromium `Bookmarks` JSON encoding, decoding, and checksums |
| `crates/markbay-core/src/accounts.rs`, `guard.rs`, `fsutil.rs`, `tests/platform.rs` | platform-dev | account/profile discovery, browser roots, process guard, backups, and atomic writes |
| `crates/markbay-core/src/ops.rs`, `service.rs` | lead | pure tree/search/copy operations and load/save orchestration |
| `README.md`, `CONTRACT.md`, `DEVELOPMENT.md` | lead | project overview, module contract, and development guide |

Do not edit files outside your scope; report a required contract change to the lead. Never write to real Chrome/Edge user-data directories during development, testing, or automated checks. Tests must use temporary directories or other synthetic inputs. Do not commit real personal bookmark data.

## Core model (`markbay_core::model`)

`BookmarksFile { version, roots: BookmarkRoots { bookmark_bar, other, synced, extra }, checksum, checksum_sha256: Option<String>, sync_metadata: Option<String>, extra }`
and `BookmarkNode { id, guid, name, kind: Folder|Url, url, children, date_added, date_modified, date_last_used, extra }`.
All unknown node fields are preserved in `extra` (`serde_json::Map`).

## Codec contract (`markbay_core::codec`)

```rust
impl BookmarksFile {
    /// Strict read: parse JSON, version == 1, three roots, unique valid IDs/GUIDs,
    /// verify stored MD5 (and SHA-256 if present), preserve unknown fields.
    pub fn from_json_str(input: &str) -> Result<Self, CodecError>;
    /// Encode pretty UTF-8 JSON (no BOM), recomputing MD5 and, iff the original
    /// had `checksum_sha256`, SHA-256; preserves sync_metadata + extra fields.
    pub fn encode_pretty(&self) -> Result<String, CodecError>;
    pub fn computed_checksums(&self) -> Checksums; // { md5, sha256 } lowercase hex
}
```

Chromium checksum: roots `bookmark_bar → other → synced`, pre-order. For each node append the `id` decimal string bytes, `name` as UTF-16 **little-endian** bytes, then ASCII `"url"` or `"folder"`; URL nodes then append `url` bytes. Folder children recurse after the folder's id/name/type. Both MD5 and SHA-256 use that same byte sequence. Edge 144 local files validate with MD5; `checksum_sha256` is optional and preserved only when originally present.

## Accounts / platform contract

`AccountInfo` (in `accounts.rs`) must expose at least:
`id: String, browser: Browser, profile_dir: PathBuf, profile_name: String, email: Option<String>, account_name: Option<String>, bookmarks_path: PathBuf, has_bookmarks: bool, signed_in: bool, last_active: f64`.

- `id = "{browser}:{profile_dir_name}"` (for example `chrome:Default` or `edge:Profile 1`).
- `BrowserRoots { chrome: Option<PathBuf>, edge: Option<PathBuf> }`.
- `default_browser_roots()` must support Windows/macOS/Linux, plus the env overrides
  `MARKBAY_CHROME_USER_DATA` / `MARKBAY_EDGE_USER_DATA` for custom or disposable roots.
- `discover_accounts(&BrowserRoots) -> Discovery { accounts, warnings }` reads
  `<User Data>/Local State` `profile.info_cache` (name, user_name, gaia_name,
  gaia_given_name, active_time, is_ephemeral, Edge account fields) and falls
  back to `Preferences.account_info` (email/full_name). When a profile contains
  `AccountBookmarks`, prefer it over local `Bookmarks` for `bookmarks_path`.
  Preserve fallbacks for unsigned-in/local profiles (profile folder name and
  "local account" semantics). Never merge accounts by email. Do not read
  passwords or cookies.
- `guard`: `BrowserRunning { chrome: bool, edge: bool }`, `browser_running()`
  (passive, read-only, fails closed when the OS process list cannot be read),
  `is_browser_session_process(browser, process_name, exe_path, cmdline)`,
  `quit_browser(browser)` (explicit user-confirmed close only: graceful
  `WM_CLOSE`/`SIGTERM` to non-`--type=` browser processes, then force-close
  remaining non-WebView browser PIDs without `/T`, re-verifying PID ownership
  against a fresh snapshot), plus the pure `process_matches(browser,
  process_name, exe_path)` testable helper. Match Windows
  `chrome.exe`/`msedge.exe`, macOS Chrome/Edge app processes, and Linux
  chrome/msedge processes; must not match `msedgewebview2.exe` or Edge
  embedded-WebView host subtrees.
- `fsutil`: `BackupInfo`, `backup_bookmarks(source, backup_root)`,
  `list_backups(backup_root)`, `atomic_write(path, bytes)`, `default_data_dir()`.
  Backups contain the exact original bytes plus a manifest; never delete originals.
  Use a same-directory temporary file and replacement; keep it cross-platform.
- `service`: `list_backups(data_dir)` returns `Result<Vec<BackupInfo>, String>`
  (never swallows I/O errors). `save_targets` re-checks `browser_running()`
  between targets. `save_one` parses the actual read-back bytes to verify
  structure and returns them in `SaveOutcome::saved_file`.

## UI contract

- Dioxus 0.7.10 desktop, launched with `cargo run` from the repository root. The Dioxus CLI is optional; the root `desktop` feature is enabled by default.
- Keep the standard root Dioxus layout: `src/main.rs`, `assets/`, and `Dioxus.toml`. Use `document::Style { {include_str!(...)} }` for CSS and inline SVG.
- Account-first v0.4: left loaded-account rail (Chrome/Edge groups, avatar, name, pending badge, refresh), current-account sidebar (avatar/name/email card, All bookmarks / Duplicates / Empty folders, folder tree), current-account main list, search scoped to the current account, copy-to-many dialog, save dialog, backups, and help. The three columns support drag-resizing (persisted in `localStorage`, double-click to reset). The native menu bar is disabled (`with_menu(None)`), the titlebar uses the generated MarkBay icon without a `"MarkBay"` text prefix, and the UI supports runtime switching across Simplified Chinese, English, French, Russian, and Japanese (`src/i18n.rs`).
- `MARKBAY_CHROME_USER_DATA` and `MARKBAY_EDGE_USER_DATA` can point at custom or disposable user-data roots during development. On Windows the real stable paths are defaults.
- Automated tests must never read a real browser profile. Use temporary directories or other synthetic inputs.

## Build/test

- `cargo check --workspace --locked`
- `cargo check --locked --no-default-features --features desktop`
- `cargo test --workspace --locked`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- The workspace tests consist of 10 root application tests (9 state + 1 window icon), 10 core library tests, 27 codec tests, and 24 Windows-enabled platform tests (plus 2 `#[cfg(unix)]` tests). All 71 pass on Windows.
- Use a per-task `CARGO_TARGET_DIR` when compiling in parallel to avoid Cargo target locks.

## Write-back and guard invariants

- `SaveTarget` carries `base_file: Option<BookmarksFile>` (filled by `LoadedAccount::save_target`) and `SaveOutcome` carries `rebased: bool` plus `saved_file: Option<BookmarksFile>` (adopted into both `loaded.file` and `staged` on success so rebased metadata and `sync_metadata` survive subsequent saves). `service::save_one` rebases only when the current on-disk file is semantically identical to the baseline (browser close-time metadata/format rewrites); any semantic external change still fails closed without writing. `ops::semantic_roots`, `ops::semantic_equal`, and `ops::rebase_metadata(baseline, staged, current)` implement this: `baseline` and `current` are paired in lockstep and matched by baseline GUID so newly created nodes reusing a deleted ID never inherit old metadata, and `roots.extra` is preserved.
- `guard.rs` reads process command lines (sysinfo 0.40 `refresh_processes` alone does not populate them), fails closed if the OS process list cannot be read, and detects live **main browser sessions** (`is_browser_session_process`), excluding `msedgewebview2.exe`, Windows 11 Edge embedded-WebView host subtrees (`msedge.exe --embedded-browser-edgeview=…`), `--type=` child processes, `crashpad`/`helper` processes, and `--no-startup-window` startup-boost daemons. `quit_browser` runs only on explicit user confirmation and verifies PID identity against a fresh snapshot before signaling; it never touches WebView2 or embedded-WebView hosts and avoids Windows `/T` tree kills.
- Real-browser verification of these invariants passed on Windows with Chrome 159.0.8154.113 and Edge 144.0.3719.82 using temporary profiles and disabled Sync/networking.
