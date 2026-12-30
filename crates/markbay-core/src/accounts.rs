//! Chrome / Edge account + profile discovery.
//!
//! An **account** is one Chromium browser profile directory under a browser's
//! user-data root. It is *not* an email address: two profiles that happen to be
//! signed in with the same email are still two independent accounts (the profile
//! directory is the stable identity, and an email may even appear in both
//! Chrome and Edge). The account id is `"{browser}:{profile_dir_name}"`, e.g.
//! `chrome:Default` or `edge:Profile 1`.
//!
//! ## Read-only metadata sources
//!
//! Only the following files are read, for local display and sync-status
//! metadata:
//!
//! * `<User Data>/Local State` -> `profile.info_cache.<profile dir>`:
//!   `name`, `user_name`, `gaia_name`, `gaia_given_name`, `active_time`,
//!   `is_ephemeral`, plus Edge's `edge_account_first_name`,
//!   `edge_account_last_name`, `edge_account_type`, `edge_sync_enabled`.
//! * `<User Data>/<profile dir>/Preferences` -> `account_info` (email /
//!   full_name, array or single object) and `profile.name` for display
//!   fallbacks, plus `sync` flags used to describe whether Chrome Sync / Edge
//!   Sync is enabled for bookmarks on this profile.
//! * `<User Data>/<profile dir>/<gaia_picture_file_name>` (for example
//!   `Google Profile Picture.png` in Chrome or `Edge Profile Picture.png` in
//!   Edge) -> the locally cached real account picture. The picture is only
//!   read from inside the profile directory, is capped in size, and is exposed
//!   as a `data:` URL so it renders without any network request. Profiles that
//!   use the browser's default avatar keep the UI's initial-letter fallback.
//! * existence of `<User Data>/<profile dir>/AccountBookmarks` or `Bookmarks`
//!   (the files are not read or parsed here; the codec/service does that).
//!   Signed-in Chrome profiles increasingly store the account's real tree in
//!   `AccountBookmarks` (sometimes with no local `Bookmarks` file at all); when
//!   `AccountBookmarks` exists it is preferred over the local `Bookmarks`.
//!
//! Cookies, `Login Data`, `Web Data`, tokens and every other profile file are
//! **never** opened. Account names/emails are never put into warnings.
//!
//! ## Discovery / fallbacks
//!
//! * The union of `info_cache` entries and profile directories on disk is
//!   considered, so a missing/corrupt `Local State` still yields local
//!   accounts found from `Preferences` / `Bookmarks`.
//! * `Guest Profile`, `System Profile` and entries with `is_ephemeral: true`
//!   are skipped; stale `info_cache` entries whose directory no longer exists
//!   are skipped as well.
//! * Profiles without a `Bookmarks` file are still included (0 bookmarks,
//!   `has_bookmarks == false`), never fabricated.
//! * Unsigned-in / local profiles keep `signed_in == false`, `email == None`,
//!   `account_name == None`; `profile_name` falls back to `Local State.name`
//!   -> `Preferences.profile.name` -> account name -> profile directory name.
//!   [`AccountInfo::rail_label`] returns [`LOCAL_ACCOUNT_LABEL`] ("本地账号")
//!   for them; the browser profile name remains available in `profile_name`.
//! * `profile_name` is always non-empty. `account_name` is the signed-in
//!   display name (Edge `edge_account_first_name` + last name -> `gaia_name`
//!   -> `gaia_given_name` -> `Preferences.account_info.full_name`).
//! * `signed_in` is true only with account identity evidence (email, account
//!   display name, or Edge sync enabled). `edge_account_type` is parsed but
//!   never used as identity evidence.
//! * `last_active` is the raw `active_time` value from `Local State` (an opaque
//!   seconds-since-some-epoch number; no epoch conversion is done here), or
//!   `0.0` when unknown.
//! * `browser_sync` reflects bookmark-specific Chrome Sync / Edge Sync state
//!   read from profile metadata; `account_bookmarks` records that the active
//!   file is the account-scoped `AccountBookmarks` tree. `sync_enabled` is true
//!   when either applies. These flags are a local, best-effort snapshot—there
//!   is no browser login, token access or network request in MarkBay.
//!
//! ## Ordering
//!
//! Chrome accounts first, then Edge. Within one browser: profiles that have a
//! `Bookmarks` file first, then `last_active` descending, then the order in
//! `profile.last_active_profiles` / `profile.last_used` (when present), then
//! the account id (case-insensitive) for determinism.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::Value;

use crate::model::Browser;

/// Environment override for Chrome's user-data root (for custom or test roots).
pub const CHROME_USER_DATA_ENV: &str = "MARKBAY_CHROME_USER_DATA";
/// Environment override for Edge's user-data root (for custom or test roots).
pub const EDGE_USER_DATA_ENV: &str = "MARKBAY_EDGE_USER_DATA";

/// Label used for a profile that has no signed-in account information.
pub const LOCAL_ACCOUNT_LABEL: &str = "本地账号";

/// Standard local Chromium bookmarks filename.
pub const BOOKMARKS_FILE_NAME: &str = "Bookmarks";
/// Chromium account-scoped bookmarks filename (synced account tree).
pub const ACCOUNT_BOOKMARKS_FILE_NAME: &str = "AccountBookmarks";
/// Upper bound for a locally cached profile picture (2 MiB). Real Chrome and
/// Edge avatars are tens of kilobytes; anything larger is rejected rather
/// than embedded in the UI.
const MAX_AVATAR_BYTES: u64 = 2 * 1024 * 1024;

/// A real account picture read from the browser profile's local cache.
///
/// `data_url` is a self-contained `data:image/...;base64,...` URL so the UI
/// can render the picture without a network request or a custom protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountAvatar {
    /// Path of the cached picture inside the browser's profile directory.
    pub path: PathBuf,
    /// Ready-to-use `data:` URL for an `<img src>` attribute.
    pub data_url: Arc<str>,
}

/// Operating system used by the pure default-root mapping. The mapping is
/// independent of the host so all three variants can be tested everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

impl Platform {
    /// The platform this binary is running on.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::MacOs => "macos",
            Platform::Linux => "linux",
        }
    }
}

/// Chrome / Edge user-data roots. `None` means "no root for this browser"
/// (browser not installed / no environment information).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserRoots {
    pub chrome: Option<PathBuf>,
    pub edge: Option<PathBuf>,
}

impl BrowserRoots {
    pub fn root_for(&self, browser: Browser) -> Option<&Path> {
        match browser {
            Browser::Chrome => self.chrome.as_deref(),
            Browser::Edge => self.edge.as_deref(),
        }
    }

    pub fn root_for_mut(&mut self, browser: Browser) -> &mut Option<PathBuf> {
        match browser {
            Browser::Chrome => &mut self.chrome,
            Browser::Edge => &mut self.edge,
        }
    }
}

/// One loaded browser profile.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountInfo {
    /// `"{browser}:{profile_dir_name}"`, e.g. `chrome:Default`.
    pub id: String,
    pub browser: Browser,
    /// Absolute (or root-relative) path to the profile directory.
    pub profile_dir: PathBuf,
    /// Browser profile display name (never empty).
    pub profile_name: String,
    /// Account email / identifier when present and email-shaped.
    pub email: Option<String>,
    /// Signed-in account display name when known.
    pub account_name: Option<String>,
    /// The active bookmarks file for this account: `<profile_dir>/AccountBookmarks`
    /// when present, otherwise `<profile_dir>/Bookmarks` (may not exist).
    pub bookmarks_path: PathBuf,
    /// True iff `bookmarks_path` is an existing regular file. Content validity
    /// is checked by the codec/service, not here.
    pub has_bookmarks: bool,
    /// True iff the profile carries account identity evidence.
    pub signed_in: bool,
    /// Raw `profile.info_cache.<dir>.active_time` (opaque epoch seconds), 0.0
    /// when unknown. Only used for ordering; no epoch conversion is applied.
    pub last_active: f64,
    /// Locally cached real account picture from the browser profile, if any.
    pub avatar: Option<AccountAvatar>,
    /// True when Chrome Sync / Edge Sync is enabled for bookmarks on this
    /// profile, as far as the local profile metadata can tell.
    pub browser_sync: bool,
    /// True when the active bookmark file is Chromium's account-scoped
    /// `AccountBookmarks` tree.
    pub account_bookmarks: bool,
    /// True when the browser can sync this profile's bookmarks remotely:
    /// bookmark sync is enabled, or the account-scoped tree is in use.
    pub sync_enabled: bool,
}

impl AccountInfo {
    /// Display name for a signed-in account: account display name when known,
    /// otherwise the browser profile name. Always non-empty.
    pub fn display_name(&self) -> &str {
        self.account_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(self.profile_name.as_str())
    }

    /// True for an unsigned-in / local profile.
    pub fn is_local(&self) -> bool {
        !self.signed_in
    }

    /// Label recommended for the account rail: signed-in display name for
    /// accounts, [`LOCAL_ACCOUNT_LABEL`] ("本地账号") for local profiles. The
    /// browser profile name stays in [`AccountInfo::profile_name`].
    pub fn rail_label(&self) -> &str {
        if self.signed_in {
            self.display_name()
        } else {
            LOCAL_ACCOUNT_LABEL
        }
    }

    /// Sibling bookmark store in the same profile directory (`Bookmarks` when
    /// active is `AccountBookmarks`, or `AccountBookmarks` when active is
    /// `Bookmarks`).
    pub fn secondary_bookmarks_path(&self) -> Option<PathBuf> {
        secondary_bookmarks_path_for(&self.bookmarks_path)
    }
}

/// Resolve the sibling Chromium bookmark file next to `primary`.
pub fn secondary_bookmarks_path_for(primary: &Path) -> Option<PathBuf> {
    let name = primary.file_name().and_then(OsStr::to_str)?;
    let sibling = match name {
        ACCOUNT_BOOKMARKS_FILE_NAME => BOOKMARKS_FILE_NAME,
        BOOKMARKS_FILE_NAME => ACCOUNT_BOOKMARKS_FILE_NAME,
        _ => return None,
    };
    Some(primary.with_file_name(sibling))
}

/// Result of scanning both browsers. `accounts` is already grouped/ordered;
/// `warnings` contains user-presentable (Chinese) messages for unreadable or
/// malformed metadata. Missing roots/files are normal and produce no warning.
#[derive(Debug, Clone, Default)]
pub struct Discovery {
    pub accounts: Vec<AccountInfo>,
    pub warnings: Vec<String>,
    pub access_denied: Vec<Browser>,
}

impl Discovery {
    fn record_denial(&mut self, browser: Browser) {
        if !self.access_denied.contains(&browser) {
            self.access_denied.push(browser);
        }
    }
}

/// Resolve Chrome / Edge user-data roots for the current platform, honouring
/// `MARKBAY_CHROME_USER_DATA` / `MARKBAY_EDGE_USER_DATA` overrides.
///
/// Missing roots are not an error: the corresponding `Option` is still `Some`
/// for a platform default path, and [`discover_accounts`] simply skips paths
/// that do not exist.
pub fn default_browser_roots() -> BrowserRoots {
    browser_roots_for(Platform::current(), |key| std::env::var_os(key))
}

/// Pure, host-independent root mapping.
///
/// `env` is a lookup function (`std::env::var_os` in production, a map in
/// tests). Rules:
///
/// * `MARKBAY_CHROME_USER_DATA` / `MARKBAY_EDGE_USER_DATA` override both
///   sides independently; empty/whitespace-only values are ignored.
/// * Windows: `%LOCALAPPDATA%\Google\Chrome\User Data`,
///   `%LOCALAPPDATA%\Microsoft\Edge\User Data`; if `LOCALAPPDATA` is absent the
///   fallback is `%USERPROFILE%\AppData\Local\...`. Roaming `%APPDATA%` is
///   never used.
/// * macOS: `~/Library/Application Support/Google/Chrome` and
///   `~/Library/Application Support/Microsoft Edge`.
/// * Linux: `$XDG_CONFIG_HOME/google-chrome` and
///   `$XDG_CONFIG_HOME/microsoft-edge`, falling back to
///   `~/.config/google-chrome` / `~/.config/microsoft-edge`.
pub fn browser_roots_for(
    platform: Platform,
    env: impl Fn(&str) -> Option<OsString>,
) -> BrowserRoots {
    BrowserRoots {
        chrome: env_value(&env, CHROME_USER_DATA_ENV)
            .map(PathBuf::from)
            .or_else(|| default_user_data_root(Browser::Chrome, platform, &env)),
        edge: env_value(&env, EDGE_USER_DATA_ENV)
            .map(PathBuf::from)
            .or_else(|| default_user_data_root(Browser::Edge, platform, &env)),
    }
}

fn default_user_data_root(
    browser: Browser,
    platform: Platform,
    env: &impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    match platform {
        Platform::Windows => {
            let local = env_value(env, "LOCALAPPDATA")
                .map(PathBuf::from)
                .or_else(|| {
                    env_value(env, "USERPROFILE")
                        .map(|profile| PathBuf::from(profile).join("AppData").join("Local"))
                })?;
            let vendor = match browser {
                Browser::Chrome => Path::new("Google").join("Chrome"),
                Browser::Edge => Path::new("Microsoft").join("Edge"),
            };
            Some(local.join(vendor).join("User Data"))
        }
        Platform::MacOs => {
            let home = env_value(env, "HOME").map(PathBuf::from)?;
            let app = match browser {
                Browser::Chrome => Path::new("Google").join("Chrome"),
                Browser::Edge => PathBuf::from("Microsoft Edge"),
            };
            Some(home.join("Library").join("Application Support").join(app))
        }
        Platform::Linux => {
            let config = env_value(env, "XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    env_value(env, "HOME").map(|home| PathBuf::from(home).join(".config"))
                })?;
            let dir = match browser {
                Browser::Chrome => "google-chrome",
                Browser::Edge => "microsoft-edge",
            };
            Some(config.join(dir))
        }
    }
}

/// Read an environment value, treating unset, empty and whitespace-only values
/// as absent.
fn env_value(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<OsString> {
    let value = env(key)?;
    if value.is_empty() || value.to_string_lossy().trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Discover accounts under both roots. See the module docs for the full
/// contract. Never touches real profiles unless the caller passes those roots.
pub fn discover_accounts(roots: &BrowserRoots) -> Discovery {
    let mut discovery = Discovery::default();
    for browser in Browser::ALL {
        let Some(root) = roots.root_for(browser) else {
            continue;
        };
        match root.metadata() {
            Ok(meta) if meta.is_dir() => {}
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                discovery.record_denial(browser);
                continue;
            }
            _ => continue,
        }
        discover_for_browser(browser, root, &mut discovery);
    }
    discovery
}

// ---------------------------------------------------------------------------
// Internal metadata shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
struct LocalStateData {
    profiles: Vec<(String, ProfileMeta)>,
    last_used: Option<String>,
    last_active_profiles: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct ProfileMeta {
    name: Option<String>,
    user_name: Option<String>,
    gaia_name: Option<String>,
    gaia_given_name: Option<String>,
    gaia_picture_file_name: Option<String>,
    is_using_default_avatar: Option<bool>,
    use_gaia_picture: Option<bool>,
    edge_first_name: Option<String>,
    edge_last_name: Option<String>,
    edge_sync_enabled: Option<bool>,
    active_time: Option<f64>,
    is_ephemeral: Option<bool>,
}

#[derive(Debug, Default, Clone)]
struct PrefsInfo {
    account_email: Option<String>,
    account_full_name: Option<String>,
    profile_name: Option<String>,
    sync_bookmarks: Option<bool>,
    sync_bookmarks_status: Option<bool>,
    sync_selected_bookmarks_per_account: Option<bool>,
    sync_keep_everything: Option<bool>,
    sync_has_setup_completed: Option<bool>,
    sync_has_been_enabled: Option<bool>,
}

#[derive(Debug)]
struct Candidate {
    info: AccountInfo,
    /// Position in `last_active_profiles` (0 = most recent); used only as a
    /// tie-break when `active_time` values are equal/absent.
    recency_rank: Option<usize>,
}

fn discover_for_browser(browser: Browser, root: &Path, out: &mut Discovery) {
    let state = load_local_state(root, browser, out);
    let disk_dirs = scan_profile_dirs(root, browser, out);

    // Union: info_cache order first, then on-disk profile directories that
    // Local State does not know about (or all dirs when Local State is absent).
    let mut dir_names: Vec<String> = state
        .profiles
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    for dir in disk_dirs {
        if !dir_names.iter().any(|known| known == &dir) {
            dir_names.push(dir);
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    for dir_name in dir_names {
        if is_excluded_profile_dir(&dir_name) {
            continue;
        }
        let meta = state
            .profiles
            .iter()
            .find(|(name, _)| name == &dir_name)
            .map(|(_, meta)| meta);
        if meta.and_then(|meta| meta.is_ephemeral) == Some(true) {
            continue;
        }
        let profile_dir = root.join(&dir_name);
        // A stale info_cache entry (directory removed/moved) is not a loaded
        // account and must never become a write target.
        if !profile_dir.is_dir() {
            continue;
        }

        // Preferences carries the sync flags in addition to display-name
        // fallbacks, so it is read for every discovered profile. Missing
        // Preferences stays silent; malformed metadata is reported in warnings.
        let prefs = load_preferences(&profile_dir, browser, &mut out.warnings);
        let info = build_account(browser, &dir_name, profile_dir, meta, &prefs);
        candidates.push(Candidate {
            info,
            recency_rank: recency_rank(&dir_name, &state),
        });
    }

    candidates.sort_by(|a, b| {
        browser_order(a.info.browser)
            .cmp(&browser_order(b.info.browser))
            .then_with(|| b.info.has_bookmarks.cmp(&a.info.has_bookmarks))
            .then_with(|| b.info.last_active.total_cmp(&a.info.last_active))
            .then_with(|| {
                a.recency_rank
                    .unwrap_or(usize::MAX)
                    .cmp(&b.recency_rank.unwrap_or(usize::MAX))
            })
            .then_with(|| a.info.id.to_lowercase().cmp(&b.info.id.to_lowercase()))
            .then_with(|| a.info.id.cmp(&b.info.id))
    });

    out.accounts
        .extend(candidates.into_iter().map(|candidate| candidate.info));
}

fn browser_order(browser: Browser) -> u8 {
    match browser {
        Browser::Chrome => 0,
        Browser::Edge => 1,
    }
}

/// Guest/System profiles are not user accounts and are never listed.
fn is_excluded_profile_dir(dir_name: &str) -> bool {
    matches!(
        dir_name.trim().to_ascii_lowercase().as_str(),
        "guest profile" | "system profile" | "guest" | "system"
    )
}

/// Scan the root for directories that look like Chromium profiles. Used both
/// to recover from a missing/broken `Local State` and to pick up directories
/// that are not listed in `info_cache`.
fn scan_profile_dirs(root: &Path, browser: Browser, out: &mut Discovery) -> Vec<String> {
    let mut dirs = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return dirs,
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            out.record_denial(browser);
            return dirs;
        }
        Err(err) => {
            out.warnings.push(format!(
                "{}：无法读取用户数据目录（{}）：{err}",
                browser.label(),
                root.display()
            ));
            return dirs;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                out.warnings.push(format!(
                    "{}：读取用户数据目录项失败（{}）：{err}",
                    browser.label(),
                    root.display()
                ));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if is_excluded_profile_dir(&dir_name) {
            continue;
        }
        // Chromium profile directories always carry Preferences and/or a
        // bookmarks file. This keeps cache/crash/extension directories out.
        if path.join("Preferences").is_file()
            || path.join(BOOKMARKS_FILE_NAME).is_file()
            || path.join(ACCOUNT_BOOKMARKS_FILE_NAME).is_file()
        {
            dirs.push(dir_name);
        }
    }
    dirs.sort();
    dirs
}

fn load_local_state(root: &Path, browser: Browser, out: &mut Discovery) -> LocalStateData {
    let path = root.join("Local State");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LocalStateData::default(),
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            out.record_denial(browser);
            return LocalStateData::default();
        }
        Err(err) => {
            out.warnings.push(format!(
                "{}：无法读取 Local State（{}）：{err}",
                browser.label(),
                path.display()
            ));
            return LocalStateData::default();
        }
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) => parse_local_state(&value, browser, &path, &mut out.warnings),
        Err(err) => {
            out.warnings.push(format!(
                "{}：无法解析 Local State（{}）：{err}",
                browser.label(),
                path.display()
            ));
            LocalStateData::default()
        }
    }
}

fn parse_local_state(
    value: &Value,
    browser: Browser,
    path: &Path,
    warnings: &mut Vec<String>,
) -> LocalStateData {
    let mut data = LocalStateData::default();
    let Some(root) = value.as_object() else {
        warnings.push(format!(
            "{}：Local State 格式无效（{}）",
            browser.label(),
            path.display()
        ));
        return data;
    };
    let Some(profile) = root.get("profile") else {
        // Valid JSON but no profile section (e.g. fresh/partial install):
        // fall back to the on-disk scan without a warning.
        return data;
    };
    let Some(profile) = profile.as_object() else {
        warnings.push(format!(
            "{}：Local State 的 profile 字段格式无效（{}）",
            browser.label(),
            path.display()
        ));
        return data;
    };

    if let Some(info_cache) = profile.get("info_cache") {
        match info_cache.as_object() {
            Some(info_cache) => {
                for (dir_name, meta_value) in info_cache {
                    data.profiles
                        .push((dir_name.clone(), parse_profile_meta(meta_value)));
                }
            }
            None => warnings.push(format!(
                "{}：Local State 的 profile.info_cache 字段格式无效（{}）",
                browser.label(),
                path.display()
            )),
        }
    }

    data.last_used = profile
        .get("last_used")
        .and_then(Value::as_str)
        .and_then(non_empty_trimmed);
    if let Some(active) = profile
        .get("last_active_profiles")
        .and_then(Value::as_array)
    {
        data.last_active_profiles = active
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
    }
    data
}

fn parse_profile_meta(value: &Value) -> ProfileMeta {
    let Some(obj) = value.as_object() else {
        return ProfileMeta::default();
    };
    let text = |key: &str| {
        obj.get(key)
            .and_then(Value::as_str)
            .and_then(non_empty_trimmed)
    };
    // Edge records the account type next to the name/email. We parse it for
    // completeness but deliberately do not treat it as identity evidence: the
    // display fields (and Edge sync being enabled) are what make a profile a
    // signed-in account. This keeps local profiles labelled "本地账号".
    let _edge_account_type = text("edge_account_type");
    ProfileMeta {
        name: text("name"),
        user_name: text("user_name"),
        gaia_name: text("gaia_name"),
        gaia_given_name: text("gaia_given_name"),
        edge_first_name: text("edge_account_first_name"),
        edge_last_name: text("edge_account_last_name"),
        edge_sync_enabled: obj.get("edge_sync_enabled").and_then(json_bool),
        gaia_picture_file_name: text("gaia_picture_file_name"),
        is_using_default_avatar: obj.get("is_using_default_avatar").and_then(json_bool),
        use_gaia_picture: obj.get("use_gaia_picture").and_then(json_bool),
        active_time: obj
            .get("active_time")
            .and_then(json_f64)
            .filter(|n| n.is_finite() && *n >= 0.0),
        is_ephemeral: obj.get("is_ephemeral").and_then(json_bool),
    }
}

fn load_preferences(profile_dir: &Path, browser: Browser, warnings: &mut Vec<String>) -> PrefsInfo {
    let path = profile_dir.join("Preferences");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return PrefsInfo::default(),
        Err(err) => {
            warnings.push(format!(
                "{}：无法读取 Preferences（{}）：{err}",
                browser.label(),
                path.display()
            ));
            return PrefsInfo::default();
        }
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) => parse_preferences(&value),
        Err(err) => {
            warnings.push(format!(
                "{}：无法解析 Preferences（{}）：{err}",
                browser.label(),
                path.display()
            ));
            PrefsInfo::default()
        }
    }
}

/// `Preferences.account_info` is normally an array of account dictionaries;
/// accept a single object too. The profile's primary account is the first
/// entry carrying an email (the account identifier), otherwise the first
/// entry with a display name. This is for display only; emails are never used
/// to merge profiles.
fn parse_preferences(value: &Value) -> PrefsInfo {
    let mut info = PrefsInfo::default();
    let account = match value.get("account_info") {
        Some(Value::Array(items)) => primary_account_info(items),
        Some(account_info @ Value::Object(_)) => {
            primary_account_info(std::slice::from_ref(account_info))
        }
        _ => None,
    };
    if let Some((email, full_name)) = account {
        info.account_email = email;
        info.account_full_name = full_name;
    }
    info.profile_name = value
        .pointer("/profile/name")
        .and_then(Value::as_str)
        .and_then(non_empty_trimmed);
    if let Some(sync) = value.get("sync") {
        info.sync_bookmarks = sync.get("bookmarks").and_then(json_bool);
        info.sync_bookmarks_status = sync
            .pointer("/data_type_status_for_sync_to_signin/bookmarks")
            .and_then(json_bool);
        info.sync_selected_bookmarks_per_account =
            parse_selected_bookmarks_per_account(sync.get("selected_types_per_account"));
        info.sync_keep_everything = sync.get("keep_everything_synced").and_then(json_bool);
        info.sync_has_setup_completed = sync.get("has_setup_completed").and_then(json_bool);
        info.sync_has_been_enabled = sync.get("has_been_enabled").and_then(json_bool);
    }
    info
}

/// Chrome 128+ (sign-in account storage / Butter) records per-account enabled
/// sync types under `sync.selected_types_per_account.<gaia_hash>`.
fn parse_selected_bookmarks_per_account(value: Option<&Value>) -> Option<bool> {
    let accounts = value?.as_object()?;
    for entry in accounts.values() {
        let Some(map) = entry.as_object() else {
            continue;
        };
        let explicit = map.get("bookmarks").and_then(json_bool);
        let all = map.get("keep_everything_synced").and_then(json_bool);
        if explicit == Some(true) || (all == Some(true) && explicit != Some(false)) {
            return Some(true);
        }
    }
    None
}

fn primary_account_info(items: &[Value]) -> Option<(Option<String>, Option<String>)> {
    let mut fallback_name: Option<String> = None;
    for item in items {
        if !item.is_object() {
            continue;
        }
        let email = item
            .get("email")
            .and_then(Value::as_str)
            .and_then(clean_email);
        let full_name = item
            .get("full_name")
            .and_then(Value::as_str)
            .and_then(non_empty_trimmed);
        if email.is_some() {
            return Some((email, full_name));
        }
        if fallback_name.is_none() && full_name.is_some() {
            fallback_name = full_name;
        }
    }
    fallback_name.map(|name| (None, Some(name)))
}

fn build_account(
    browser: Browser,
    dir_name: &str,
    profile_dir: PathBuf,
    meta: Option<&ProfileMeta>,
    prefs: &PrefsInfo,
) -> AccountInfo {
    let email = meta
        .and_then(|meta| meta.user_name.as_deref())
        .and_then(clean_email)
        .or_else(|| prefs.account_email.clone());

    let edge_name = meta.and_then(|meta| {
        combine_edge_name(
            meta.edge_first_name.as_deref(),
            meta.edge_last_name.as_deref(),
        )
    });
    let account_name = edge_name
        .or_else(|| meta.and_then(|meta| meta.gaia_name.clone()))
        .or_else(|| meta.and_then(|meta| meta.gaia_given_name.clone()))
        .or_else(|| prefs.account_full_name.clone());

    let edge_sync_enabled = meta.and_then(|meta| meta.edge_sync_enabled) == Some(true);
    let signed_in = email.is_some() || account_name.is_some() || edge_sync_enabled;

    let profile_name = meta
        .and_then(|meta| meta.name.clone())
        .or_else(|| prefs.profile_name.clone())
        .or_else(|| account_name.clone())
        .unwrap_or_else(|| dir_name.to_string());

    let (bookmarks_path, has_bookmarks) = resolve_bookmarks_file(&profile_dir);
    let account_bookmarks =
        bookmarks_path.file_name() == Some(OsStr::new(ACCOUNT_BOOKMARKS_FILE_NAME));
    let encrypted_account = has_encrypted_account_bookmarks(&profile_dir);
    let browser_sync = browser_sync_enabled(browser, meta, prefs);
    let sync_enabled = browser_sync || account_bookmarks || encrypted_account;
    let avatar = load_profile_avatar(&profile_dir, browser, meta);

    AccountInfo {
        id: format!("{}:{}", browser.as_str(), dir_name),
        browser,
        profile_dir,
        profile_name,
        email,
        account_name,
        bookmarks_path,
        has_bookmarks,
        signed_in,
        last_active: meta.and_then(|meta| meta.active_time).unwrap_or(0.0),
        avatar,
        browser_sync,
        account_bookmarks,
        sync_enabled,
    }
}

/// Best-effort decision based on the profile's local metadata:
///
/// * An explicit per-type bookmark flag wins (`sync.bookmarks` for older
///   profiles, `sync.data_type_status_for_sync_to_signin.bookmarks` for
///   current Chrome).
/// * Otherwise `sync.has_setup_completed` / `sync.has_been_enabled` and Edge's
///   `edge_sync_enabled` are used as fallbacks.
fn browser_sync_enabled(browser: Browser, meta: Option<&ProfileMeta>, prefs: &PrefsInfo) -> bool {
    if prefs.sync_selected_bookmarks_per_account == Some(true) {
        return true;
    }
    if let Some(enabled) = prefs.sync_bookmarks_status.or(prefs.sync_bookmarks) {
        return enabled;
    }
    let setup_done = prefs.sync_keep_everything == Some(true)
        || prefs.sync_has_setup_completed == Some(true)
        || prefs.sync_has_been_enabled == Some(true);
    if browser == Browser::Edge {
        setup_done || meta.and_then(|meta| meta.edge_sync_enabled) == Some(true)
    } else {
        setup_done
    }
}

fn has_encrypted_account_bookmarks(profile_dir: &Path) -> bool {
    ["EncryptedAccountBookmarks2", "EncryptedAccountBookmarks"]
        .iter()
        .any(|name| profile_dir.join(name).is_file())
}

/// File names Chromium uses for the cached account picture when
/// `gaia_picture_file_name` was not recorded (for example after an older
/// profile's metadata was partially reset).
fn default_avatar_file_names(browser: Browser) -> &'static [&'static str] {
    match browser {
        Browser::Chrome => &["Google Profile Picture.png"],
        Browser::Edge => &["Edge Profile Picture.png"],
    }
}

/// Resolve the real account picture from local profile files only. There is no
/// network fallback: remote picture URLs are never fetched by MarkBay.
fn load_profile_avatar(
    profile_dir: &Path,
    browser: Browser,
    meta: Option<&ProfileMeta>,
) -> Option<AccountAvatar> {
    if meta.and_then(|meta| meta.is_using_default_avatar) == Some(true)
        || meta.and_then(|meta| meta.use_gaia_picture) == Some(false)
    {
        return None;
    }
    if let Some(name) = meta.and_then(|meta| meta.gaia_picture_file_name.as_deref()) {
        if let Some(avatar) = read_avatar_file(profile_dir, name) {
            return Some(avatar);
        }
    }
    default_avatar_file_names(browser)
        .iter()
        .find_map(|name| read_avatar_file(profile_dir, name))
}

fn read_avatar_file(profile_dir: &Path, name: &str) -> Option<AccountAvatar> {
    let mut components = Path::new(name).components();
    let Some(Component::Normal(file_name)) = components.next() else {
        return None;
    };
    if components.next().is_some() {
        return None;
    }
    let path = profile_dir.join(file_name);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.file_type().is_file() || metadata.len() == 0 || metadata.len() > MAX_AVATAR_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    if bytes.len() as u64 > MAX_AVATAR_BYTES {
        return None;
    }
    let mime = avatar_mime(&bytes)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(AccountAvatar {
        path,
        data_url: format!("data:{mime};base64,{encoded}").into(),
    })
}

fn avatar_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12
        && bytes.starts_with(b"RIFF")
        && bytes.get(8..12) == Some(b"WEBP".as_slice())
    {
        Some("image/webp")
    } else {
        None
    }
}

/// Pick the bookmarks file that actually holds the account's tree: prefer
/// `AccountBookmarks` when it exists (Chrome's account-scoped bookmark store),
/// falling back to the local `Bookmarks` file.
fn resolve_bookmarks_file(profile_dir: &Path) -> (PathBuf, bool) {
    let account_path = profile_dir.join(ACCOUNT_BOOKMARKS_FILE_NAME);
    if account_path.is_file() {
        return (account_path, true);
    }
    let local_path = profile_dir.join(BOOKMARKS_FILE_NAME);
    let exists = local_path.is_file();
    (local_path, exists)
}

fn recency_rank(dir_name: &str, state: &LocalStateData) -> Option<usize> {
    if state.last_used.as_deref() == Some(dir_name) {
        Some(0)
    } else {
        state
            .last_active_profiles
            .iter()
            .position(|name| name == dir_name)
            .map(|index| index + 1)
    }
}

fn combine_edge_name(first: Option<&str>, last: Option<&str>) -> Option<String> {
    match (
        first.filter(|value| !value.is_empty()),
        last.filter(|value| !value.is_empty()),
    ) {
        (Some(first), Some(last)) => Some(format!("{first} {last}")),
        (Some(first), None) => Some(first.to_string()),
        (None, Some(last)) => Some(last.to_string()),
        (None, None) => None,
    }
}

fn non_empty_trimmed(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Conservative email shape check: trimmed, no whitespace, exactly one `@`
/// with non-empty local and domain parts. We never validate deliverability or
/// normalize/lowercase, and never compare emails for identity.
fn clean_email(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let (local, domain) = trimmed.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return None;
    }
    Some(trimmed.to_string())
}

fn json_f64(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| {
        value
            .as_str()
            .and_then(|text| text.trim().parse::<f64>().ok())
    })
}

fn json_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        Value::Number(number) => number.as_i64().map(|value| value != 0),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_denials_are_reported_once_per_browser() {
        let mut discovery = Discovery::default();
        discovery.record_denial(Browser::Chrome);
        discovery.record_denial(Browser::Chrome);
        discovery.record_denial(Browser::Edge);
        assert_eq!(discovery.access_denied, Browser::ALL);
    }
}
