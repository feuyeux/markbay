# MarkBay Development Guide

MarkBay is a local, account-first workbench for Chrome and Edge bookmarks. Choose a loaded browser account, organize its bookmarks in memory, copy a selection to other accounts in one operation, and save only after the target browser has exited. The desktop UI uses Dioxus 0.7.10; the codec, account discovery, process guard, backups, and save logic live in a small Rust core.

See [README.md](README.md) for the feature overview and [CONTRACT.md](CONTRACT.md) for module boundaries and safety invariants.

## Dioxus project layout

The application uses the standard Dioxus 0.7 desktop layout at the repository root:

- `Cargo.toml` defines the root application package `markbay` and also declares the Cargo workspace for `crates/markbay-core`.
- `Dioxus.toml` is the Dioxus CLI configuration.
- `src/main.rs` is the application entry point (custom window icon, hidden native menu bar via `with_menu(None)`, WebView2 show/focus fix); `src/state.rs`, `src/ui.rs`, `src/icons.rs`, and `src/i18n.rs` contain the UI state, views, inline SVG + RGBA icon definitions, and 5-language localization (`zh`/`en`/`fr`/`ru`/`ja`).
- `assets/main.css` holds the application stylesheet.
- The `desktop` Cargo feature is the default and enables `dioxus/desktop`.

Dioxus desktop applications are ordinary Rust packages, so they can be built with Cargo alone or with the Dioxus CLI. The Dioxus CLI is optional.

**Platform focus:** v1 is Windows-first. macOS and Linux source paths are implemented in the shared core and desktop code, but they are not yet validated end-user platforms. Real-browser round-trip verification passed on Windows for the current Stable Chrome/Edge at the recorded verification date; it has not been run on macOS/Linux or with Sync enabled.

## Prerequisites

- **Rust:** current stable via [rustup](https://rustup.rs/). The workspace declares `rust-version = "1.83"`. Verification used `rustc 1.100.1`.
- **A standard terminal.** The Dioxus CLI (`dx`) is optional; `cargo run` works from the repository root.
- **Windows:** WebView2 Evergreen Runtime (see below).
- Python and Node.js are not required.

## Platform setup

### Windows 10/11 (primary target)

1. Install Rust for the MSVC host (`rustup default stable-msvc`) and the Visual Studio Build Tools **Desktop development with C++** workload plus the Windows SDK if `link.exe` is missing. The GNU toolchain has not been tested.
2. The UI uses the system WebView2 runtime. It ships with Windows 11 and current Windows 10 via Edge. If the app cannot start, install the Evergreen WebView2 Runtime from <https://developer.microsoft.com/microsoft-edge/webview2/>.
3. Windows requires no GTK/WebKit packages.

> **Windows WebView2 startup note (verified locally):** Dioxus hides its window while `wry` builds the WebView2 controller. `wry` 0.53's `MoveFocus(PROGRAMMATIC)` then fails with `E_INVALIDARG` (`0x80070057`) when the window is hidden. The app fixes this in `src/main.rs` with `Config::with_on_window(|w, _| { w.set_visible(true); w.set_focus(); })`. Use the normal Evergreen WebView2 runtime (verified with 142.0.3595.80). The app does not switch automatically to Edge as its webview runtime; an explicit `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` override is still honored by WebView2. `MARKBAY_CDP_PORT=<port>` (debug builds only) exposes a local WebView2 DevTools port for diagnostics; do not set it during normal use.

### macOS

1. Install the Xcode Command Line Tools: `xcode-select --install`.
2. Use Rust stable; the system WKWebView is used. No extra packages are required.
3. GUI execution, signing, notarization, and real Chrome/Edge round-trips have not been validated on macOS.

### Linux (Debian/Ubuntu)

The Dioxus 0.7.10 desktop stack in this workspace pulls in `wry 0.53.5` / `webkit2gtk 2.0.1` (WebKitGTK **4.1**), GTK 3, libsoup 3, `tray-icon` / libappindicator, native-tls/OpenSSL, and global-hotkey. The typical package set is:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev libssl-dev libsoup-3.0-dev
```

Use the WebKitGTK **4.1** packages rather than the older 4.0 packages. Other distributions need the equivalent packages. Launching the GUI requires a graphical session (X11/Wayland plus WebKitGTK). macOS/Linux builds have not been exercised on real hardware in the recorded verification.

## Run the application

From the repository root:

```powershell
cargo run
```

With the Dioxus CLI installed, the equivalent desktop command is:

```powershell
dx serve --desktop
```

The package and binary are both named `markbay`. The first build compiles Dioxus and may take a few minutes; a warm-cache `cargo check --workspace` took about a minute on the Windows development machine.

### Default browser roots

| OS | Chrome user-data root | Edge user-data root |
|---|---|---|
| Windows | `%LOCALAPPDATA%\Google\Chrome\User Data` | `%LOCALAPPDATA%\Microsoft\Edge\User Data` |
| macOS | `~/Library/Application Support/Google/Chrome` | `~/Library/Application Support/Microsoft Edge` |
| Linux | `$XDG_CONFIG_HOME/google-chrome` (default `~/.config/google-chrome`) | `$XDG_CONFIG_HOME/microsoft-edge` (default `~/.config/microsoft-edge`) |

`MARKBAY_CHROME_USER_DATA` and `MARKBAY_EDGE_USER_DATA` override the respective root independently. On Windows, for example:

```powershell
$env:MARKBAY_CHROME_USER_DATA = "D:\temp\chrome-profile-copy\User Data"
$env:MARKBAY_EDGE_USER_DATA   = "D:\temp\edge-profile-copy\User Data"
cargo run
```

To return to the default browser roots, clear the overrides:

```powershell
Remove-Item Env:MARKBAY_CHROME_USER_DATA, Env:MARKBAY_EDGE_USER_DATA -ErrorAction SilentlyContinue
```

```bash
unset MARKBAY_CHROME_USER_DATA MARKBAY_EDGE_USER_DATA
```

Implementation: `crates/markbay-core/src/accounts.rs`.

### Save and backup safety

- Browsing reads the selected user-data files; **saving performs a real write** to the active bookmarks file (`AccountBookmarks` when present, otherwise `Bookmarks`) under that root, guarded, backed up, atomically replaced, and read back.
- For experiments, point the environment variables at a disposable copy. Never point automated tests at a real profile, and do not commit real personal bookmark data.
- The process guard is browser-level and **independent of the selected roots**: if a live Chrome/Edge browser session is running (or if the OS process list cannot be read), saves for that browser are blocked even when the configured root is elsewhere. Passive detection is read-only and never kills processes. Only when the user explicitly clicks and confirms **退出 Chrome / Edge** does `quit_browser` request a graceful close (`WM_CLOSE` on Windows / `SIGTERM` elsewhere) for main browser processes and then force-close lingering non-WebView browser PIDs (without `/T` tree kills).
- Back up a real account before its first save. MarkBay preserves backups and never deletes them.

### Backups and app data

There is no environment override for the data directory. Defaults:

| OS | Default data dir | Backups |
|---|---|---|
| Windows | `%LOCALAPPDATA%\MarkBay` | `%LOCALAPPDATA%\MarkBay\backups` |
| macOS | `~/Library/Application Support/MarkBay` | `.../MarkBay/backups` |
| Linux | `$XDG_DATA_HOME/MarkBay` or `~/.local/share/MarkBay` | `.../MarkBay/backups` |

A backup consists of `<backups>/<backup-id>/Bookmarks` (exact original bytes) plus `manifest.json`. No backup is removed automatically.

## Tests and local verification

Run commands from the repository root:

```powershell
cargo test --workspace --locked
cargo check --workspace --locked
cargo check --locked --no-default-features --features desktop
cargo clippy --workspace --all-targets --locked -- -D warnings
```

- `cargo test --workspace --locked` runs 71 tests on Windows: 10 root application tests (9 state + 1 icon), 10 core library tests, 27 codec tests, and 24 Windows-enabled platform tests (2 additional platform tests are `#[cfg(unix)]`). All pass.
- The third command selects the `desktop` feature explicitly with defaults disabled, matching the feature selection the Dioxus CLI uses for a desktop build. It also passes.
- The fourth command verifies Clippy passes with warnings denied.
- All automated tests use in-memory bookmark data and temporary directories. They do not read a real browser profile or launch a real browser.
- When several commands compile in parallel, give each its own `CARGO_TARGET_DIR` to avoid Cargo target locks. A target directory inside the repository is already ignored by `.gitignore`.
- `--locked` requires dependency changes to update `Cargo.lock` in the same change. Both manifests and the lockfile are included.

## Architecture map

| Path | Purpose |
|---|---|
| `Cargo.toml` | Root `markbay` package, Dioxus desktop feature, and Cargo workspace definition. |
| `Dioxus.toml` | Dioxus CLI configuration, including the application title. |
| `src/main.rs` | Dioxus desktop entry point, window configuration, and debug-only WebView2 diagnostics hook. |
| `src/state.rs` | Application state: account-scoped indexes, staged bookmark edits, undo/redo, copy previews, dialogs, and UI state tests. |
| `src/ui.rs` | Dioxus components, views, dialogs, and interaction handlers. |
| `src/icons.rs` | Inline SVG icon definitions and 4×4 supersampled RGBA native window icon generator (`window_icon_rgba`). |
| `src/i18n.rs` | Compile-time localization tables for Chinese, English, French, Russian, and Japanese (`zh`/`en`/`fr`/`ru`/`ja`). |
| `assets/main.css` | Application stylesheet, embedded with `include_str!`. |
| `crates/markbay-core/src/model.rs` | Lossless `BookmarksFile` / `BookmarkNode` model, `Browser`, `NodeKind`; unknown fields are stored in `extra` maps. |
| `crates/markbay-core/src/codec.rs` | Strict `Bookmarks` JSON read, pretty encode, MD5 plus optional SHA-256 checksum, ID/GUID/root validation, and unknown-field preservation. |
| `crates/markbay-core/src/accounts.rs` | OS default roots and `MARKBAY_*` overrides, `profile.info_cache` / `Preferences` metadata, Guest/System/ephemeral filtering, `AccountInfo`, browser grouping, and ordering. |
| `crates/markbay-core/src/guard.rs` | Browser process detection (`BrowserRunning`, fail-closed `browser_running`, `is_browser_session_process`, pure `process_matches`) plus user-confirmed `quit_browser`; ignores WebView2, embedded-WebView subtrees, `--type=` children, `crashpad`/`helper`, and `--no-startup-window` daemons. |
| `crates/markbay-core/src/fsutil.rs` | Exact-byte `Bookmarks` / `AccountBookmarks` backups and manifests, `list_backups`, `atomic_write` (same-directory temporary file plus replacement), and default data directories. |
| `crates/markbay-core/src/ops.rs` | Tree/URL/copy/rebase helpers: canonical URL, duplicates, empty folders, copy preview/apply, `semantic_equal` / baseline-keyed `rebase_metadata`, node lookup, plus clock/RNG helpers (`now_chromium_micros`, `new_guid`). |
| `crates/markbay-core/src/service.rs` | `load_workspace(_from)`, `save_targets` (per-target guard re-check, baseline check, encode/self-check, backup, atomic write, read-back parse returning `saved_file`), `list_backups` (propagating I/O errors), and `load_backup_snapshot`. |
| `crates/markbay-core/tests/codec.rs` | Codec contract tests with embedded synthetic golden vectors. |
| `crates/markbay-core/tests/platform.rs` | Account discovery, browser roots, process matching, backup, and atomic-write tests using temporary trees. |

Flow: `service::load_workspace()` → `accounts::default_browser_roots()` (with environment overrides) → `discover_accounts` reads only `Local State` / `Preferences` metadata and checks whether a `Bookmarks` file exists → the service reads each `Bookmarks` file and the codec verifies its structure and checksums. The UI keeps staged `BookmarksFile` copies; edits remain in memory until `save_targets`. A save re-reads the baseline, refuses to proceed if the browser is running or the file has changed, backs up the exact original bytes, encodes with fresh checksums, atomically replaces the file, and reads it back. Account identity is `{browser}:{profile_dir}`; e-mail addresses are display metadata and are never used to merge accounts.

File ownership is listed in [CONTRACT.md](CONTRACT.md). Keep changes within the relevant module's scope, and never point tests or write-back experiments at a real browser profile.

## Cross-platform caveats and known limits

- **Windows-first.** macOS/Linux polish is deferred. Their paths, process matching, and WebKitGTK build are implemented, but they have not been exercised on real hardware here. No installers, code signing, notarization, auto-update, or WebView2 bundling are set up yet.
- **Real-browser verification has limits.** Sync and networking were disabled, and only fresh temporary profiles on the current Windows Stable browsers were exercised. Real Sync-enabled profiles can still merge or overwrite after reopening. `sync_metadata` is preserved verbatim, but Sync merge behavior was not exercised. Browser close-time metadata rewrites are rebased; semantic external edits still fail closed.
- **Local State is unofficial.** Field shapes vary by browser version. Discovery degrades gracefully: missing or incomplete metadata falls back to Preferences and then the profile directory; a missing `Bookmarks` file yields a zero-bookmark account; a corrupt file yields a read-only account. Tests cover representative cases, not every browser version or corruption mode.
- **The guard checks main browser sessions and fails closed.** `browser_running()` runs off the UI thread, fails closed if the OS process list cannot be read, and blocks saves whenever a live main Chrome/Edge browser session is detected. It deliberately ignores `msedgewebview2.exe`, PWA launchers, updaters, Windows 11 Edge embedded-WebView host subtrees (`msedge.exe --embedded-browser-edgeview=…`), `--type=` child processes, `crashpad`/`helper` processes, and `--no-startup-window` startup-boost daemons. Passive detection never kills processes; `quit_browser` runs only after explicit user confirmation (`WM_CLOSE`/`SIGTERM` first, then force-close of verified non-WebView browser PIDs without `/T`), and startup-boost behavior on real profiles should still be treated conservatively.
- **No hosted CI workflow is included.** Hosted CI runs and macOS/Linux builds remained unverified.

## Verification record

Local verification on Windows (2026-12-26, current workspace):

- `cargo test --workspace --locked` → **71 passed, 0 failed** (10 root, 10 core lib, 27 codec, 24 Windows-enabled platform; 2 additional platform tests are `#[cfg(unix)]`).
- `cargo check --workspace --locked` → passed.
- `cargo check --locked --no-default-features --features desktop` → passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings` → passed.

Real-browser verification (2026-12-25, Windows, temporary profiles with Sync and networking disabled):

- Chrome 159.0.8154.113 and Edge 144.0.3719.82 each completed 20 modified rounds plus a no-op round. After every round, the tree returned by the browser's own `chrome.bookmarks.getTree()` matched MarkBay's expected tree.
- Each browser recorded 21 guard-blocked in-flight saves, 21 byte-verified backups, and one metadata-only rebase after browser normalization at close.
- Quotes, backslashes, emoji, titles longer than 180 characters, eight-level directories, duplicate URLs, empty folders, and special query strings survived real-browser round-trips.
- Not verified: Sync-enabled real profiles, previous Stable versions, Beta/Dev/Canary, macOS/Linux builds, hosted CI, a real browser after restore, the real UI's metadata-rebase notice, the mouse drag path, and long-running large datasets. Semantic three-way replay for externally changed bookmark content is not implemented; saves remain fail-closed in that case.
