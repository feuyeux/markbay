//! Integration tests for platform-dev's modules:
//! account/profile discovery (`accounts`), browser process guard (`guard`) and
//! backups / atomic writes / app data dirs (`fsutil`).
//!
//! Every filesystem test builds its own synthetic tree under `tempfile::tempdir`;
//! no real Chrome/Edge profile, no fixture directory and no user data is read
//! or written.

#![allow(
    clippy::allow_attributes,
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Integration tests assert setup and fixture invariants by panicking or unwrapping; these allowances are scoped to this test crate only."
)]

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use markbay_core::accounts::{
    browser_roots_for, default_browser_roots, discover_accounts, AccountInfo, BrowserRoots,
    Discovery, Platform, CHROME_USER_DATA_ENV, EDGE_USER_DATA_ENV, LOCAL_ACCOUNT_LABEL,
};
use markbay_core::fsutil::{
    atomic_write, backup_bookmarks, default_backup_dir, default_data_dir, list_backups,
    local_data_dir_for, BackupInfo, APP_DIR_NAME, BACKUPS_DIR_NAME,
};
use markbay_core::guard::{
    browser_running, is_embedded_webview_host, process_matches, BrowserRunning,
};
use markbay_core::model::Browser;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

// ===========================================================================
// Shared helpers
// ===========================================================================

fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    move |key| {
        pairs
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| OsString::from(value))
    }
}

fn make_root(base: &Path, name: &str) -> PathBuf {
    let root = base.join(name);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write_local_state(root: &Path, value: &Value) {
    fs::write(
        root.join("Local State"),
        serde_json::to_vec_pretty(value).unwrap(),
    )
    .unwrap();
}

fn make_profile(root: &Path, dir_name: &str, bookmarks: Option<&[u8]>, preferences: Option<Value>) {
    let profile = root.join(dir_name);
    fs::create_dir_all(&profile).unwrap();
    if let Some(bytes) = bookmarks {
        fs::write(profile.join("Bookmarks"), bytes).unwrap();
    }
    if let Some(prefs) = preferences {
        fs::write(
            profile.join("Preferences"),
            serde_json::to_vec_pretty(&prefs).unwrap(),
        )
        .unwrap();
    }
}

fn account<'a>(discovery: &'a Discovery, id: &str) -> &'a AccountInfo {
    discovery
        .accounts
        .iter()
        .find(|account| account.id == id)
        .unwrap_or_else(|| {
            panic!(
                "missing account {id}; discovered: {:?}",
                discovery
                    .accounts
                    .iter()
                    .map(|account| account.id.as_str())
                    .collect::<Vec<_>>()
            )
        })
}

fn account_ids(discovery: &Discovery) -> Vec<&str> {
    discovery
        .accounts
        .iter()
        .map(|account| account.id.as_str())
        .collect()
}

// ===========================================================================
// accounts: default roots / pure platform mapping
// ===========================================================================

#[test]
fn browser_roots_map_windows_macos_linux_and_overrides() {
    // Windows: LOCALAPPDATA is local (non-roaming) user data.
    let win = browser_roots_for(
        Platform::Windows,
        lookup(&[
            ("LOCALAPPDATA", r"C:\Users\Ada\AppData\Local"),
            ("USERPROFILE", r"C:\Users\Ada"),
            ("APPDATA", r"C:\Users\Ada\AppData\Roaming"),
        ]),
    );
    let win_local = Path::new(r"C:\Users\Ada\AppData\Local");
    assert_eq!(
        win.chrome,
        Some(win_local.join("Google").join("Chrome").join("User Data"))
    );
    assert_eq!(
        win.edge,
        Some(win_local.join("Microsoft").join("Edge").join("User Data"))
    );
    assert!(!win
        .chrome
        .as_ref()
        .unwrap()
        .to_string_lossy()
        .contains("Roaming"));

    // Windows fallback when LOCALAPPDATA is missing: USERPROFILE\AppData\Local.
    let win_fallback = browser_roots_for(
        Platform::Windows,
        lookup(&[("USERPROFILE", r"C:\Users\Ada")]),
    );
    let win_fallback_local = Path::new(r"C:\Users\Ada").join("AppData").join("Local");
    assert_eq!(
        win_fallback.chrome,
        Some(
            win_fallback_local
                .join("Google")
                .join("Chrome")
                .join("User Data")
        )
    );
    assert_eq!(
        win_fallback.edge,
        Some(
            win_fallback_local
                .join("Microsoft")
                .join("Edge")
                .join("User Data")
        )
    );
    assert!(browser_roots_for(Platform::Windows, lookup(&[]))
        .chrome
        .is_none());

    // macOS: Application Support.
    let mac = browser_roots_for(Platform::MacOs, lookup(&[("HOME", "/Users/ada")]));
    let mac_home = Path::new("/Users/ada");
    assert_eq!(
        mac.chrome,
        Some(
            mac_home
                .join("Library")
                .join("Application Support")
                .join("Google")
                .join("Chrome")
        )
    );
    assert_eq!(
        mac.edge,
        Some(
            mac_home
                .join("Library")
                .join("Application Support")
                .join("Microsoft Edge")
        )
    );
    assert!(browser_roots_for(Platform::MacOs, lookup(&[]))
        .chrome
        .is_none());

    // Linux: XDG_CONFIG_HOME, falling back to ~/.config.
    let linux = browser_roots_for(Platform::Linux, lookup(&[("HOME", "/home/ada")]));
    let linux_home = Path::new("/home/ada");
    assert_eq!(
        linux.chrome,
        Some(linux_home.join(".config").join("google-chrome"))
    );
    assert_eq!(
        linux.edge,
        Some(linux_home.join(".config").join("microsoft-edge"))
    );
    let xdg = browser_roots_for(
        Platform::Linux,
        lookup(&[("HOME", "/home/ada"), ("XDG_CONFIG_HOME", "/data/config")]),
    );
    assert_eq!(
        xdg.chrome,
        Some(Path::new("/data/config").join("google-chrome"))
    );
    assert_eq!(
        xdg.edge,
        Some(Path::new("/data/config").join("microsoft-edge"))
    );
    assert!(browser_roots_for(Platform::Linux, lookup(&[]))
        .chrome
        .is_none());

    // Env overrides win on every platform; empty/whitespace values are ignored.
    let overridden = browser_roots_for(
        Platform::Windows,
        lookup(&[
            ("LOCALAPPDATA", r"C:\Users\Ada\AppData\Local"),
            (CHROME_USER_DATA_ENV, r"D:\profiles\Chrome\User Data"),
            (EDGE_USER_DATA_ENV, r"D:\profiles\Edge\User Data"),
        ]),
    );
    assert_eq!(
        overridden.chrome,
        Some(PathBuf::from(r"D:\profiles\Chrome\User Data"))
    );
    assert_eq!(
        overridden.edge,
        Some(PathBuf::from(r"D:\profiles\Edge\User Data"))
    );

    // Only Chrome overridden: Edge still maps to its default.
    let partial = browser_roots_for(
        Platform::Linux,
        lookup(&[
            ("HOME", "/home/ada"),
            (CHROME_USER_DATA_ENV, "/custom/chrome"),
            (EDGE_USER_DATA_ENV, "   "),
        ]),
    );
    assert_eq!(partial.chrome, Some(PathBuf::from("/custom/chrome")));
    assert_eq!(
        partial.edge,
        Some(linux_home.join(".config").join("microsoft-edge"))
    );

    // Default entry point and accessors.
    let current = default_browser_roots();
    assert_eq!(current, current.clone());
    let mut probe = BrowserRoots {
        chrome: Some(PathBuf::from("/c")),
        edge: Some(PathBuf::from("/e")),
    };
    assert_eq!(probe.root_for(Browser::Chrome), Some(Path::new("/c")));
    assert_eq!(probe.root_for(Browser::Edge), Some(Path::new("/e")));
    *probe.root_for_mut(Browser::Edge) = None;
    assert_eq!(probe.root_for(Browser::Edge), None);
}

// ===========================================================================
// accounts: discovery, fallbacks, ordering, privacy boundary
// ===========================================================================

fn sample_chrome_local_state() -> Value {
    json!({
        "profile": {
            "last_used": "Profile 2",
            "last_active_profiles": ["Profile 2", "Default", "Profile 1"],
            "info_cache": {
                "Default": {
                    "name": "工作",
                    "user_name": "lin@acme.dev",
                    "gaia_name": "Lin Work",
                    "gaia_given_name": "Lin",
                    "active_time": 100.0,
                    "is_ephemeral": false,
                    "is_using_default_name": false
                },
                "Profile 1": {
                    "name": "个人",
                    "user_name": "lin@personal.me",
                    "gaia_name": "Lin Personal",
                    "active_time": 500.0,
                    "is_ephemeral": false
                },
                "Profile 2": {
                    "name": "项目",
                    "user_name": "lin@projects.dev",
                    "gaia_name": "Lin Projects",
                    "active_time": 200.0,
                    "is_ephemeral": false
                },
                "Guest Profile": { "name": "Guest", "is_ephemeral": false },
                "System Profile": { "name": "System", "is_ephemeral": false },
                "Profile 3": {
                    "name": "临时",
                    "user_name": "ephemeral@example.com",
                    "active_time": 999.0,
                    "is_ephemeral": true
                },
                "Profile 9": {
                    "name": "已经不存在",
                    "user_name": "stale@example.com",
                    "active_time": 999.0
                }
            }
        }
    })
}

fn sample_edge_local_state() -> Value {
    json!({
        "profile": {
            "last_used": "Profile 1",
            "last_active_profiles": ["Profile 1", "Default"],
            "info_cache": {
                "Default": {
                    "name": "Edge工作",
                    "user_name": "lin@acme.onmicrosoft.com",
                    "gaia_name": "",
                    "gaia_given_name": "",
                    "edge_account_first_name": "Lin",
                    "edge_account_last_name": "Edge",
                    "edge_account_type": "work",
                    "edge_sync_enabled": true,
                    "active_time": 300.0,
                    "is_ephemeral": false
                },
                "Profile 1": {
                    "name": "本地 Edge",
                    "user_name": "",
                    "gaia_name": "",
                    "edge_account_first_name": "",
                    "edge_account_last_name": "",
                    "edge_account_type": "local",
                    "edge_sync_enabled": false,
                    "active_time": 400.0,
                    "is_ephemeral": false
                }
            }
        }
    })
}

#[test]
fn discover_accounts_groups_sorts_and_reads_local_state_meta() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    write_local_state(&chrome_root, &sample_chrome_local_state());
    // Chrome: Default + Profile 2 have bookmarks; Profile 1 has none but is
    // newer. Guest/System/ephemeral dirs exist on disk with Bookmarks and must
    // still be excluded. Profile 9 is stale (no dir) and must be excluded.
    make_profile(&chrome_root, "Default", Some(b"chrome-default"), None);
    make_profile(&chrome_root, "Profile 1", None, None);
    make_profile(&chrome_root, "Profile 2", Some(b"chrome-project"), None);
    make_profile(&chrome_root, "Guest Profile", Some(b"guest"), None);
    make_profile(&chrome_root, "System Profile", Some(b"system"), None);
    make_profile(&chrome_root, "Profile 3", Some(b"ephemeral"), None);

    write_local_state(&edge_root, &sample_edge_local_state());
    make_profile(
        &edge_root,
        "Default",
        Some(b"edge-default"),
        Some(json!({
            "account_info": [{
                "email": "wrong-fallback@example.com",
                "full_name": "Should Not Win",
                "picture_url": ""
            }],
            "profile": { "name": "Should Not Win" }
        })),
    );
    make_profile(
        &edge_root,
        "Profile 1",
        None,
        Some(json!({ "profile": { "name": "本地 Edge" }, "account_info": [] })),
    );

    let roots = BrowserRoots {
        chrome: Some(chrome_root.clone()),
        edge: Some(edge_root),
    };
    let discovery = discover_accounts(&roots);

    assert!(
        discovery.warnings.is_empty(),
        "unexpected warnings: {:?}",
        discovery.warnings
    );
    // Chrome group first (bookmarks first, then last_active desc), Edge second.
    assert_eq!(
        account_ids(&discovery),
        [
            "chrome:Profile 2",
            "chrome:Default",
            "chrome:Profile 1",
            "edge:Default",
            "edge:Profile 1"
        ]
    );

    let chrome_default = account(&discovery, "chrome:Default");
    assert_eq!(chrome_default.browser, Browser::Chrome);
    assert_eq!(chrome_default.profile_dir, chrome_root.join("Default"));
    assert_eq!(chrome_default.profile_name, "工作");
    assert_eq!(chrome_default.email.as_deref(), Some("lin@acme.dev"));
    // gaia_name wins over gaia_given_name.
    assert_eq!(chrome_default.account_name.as_deref(), Some("Lin Work"));
    assert_eq!(
        chrome_default.bookmarks_path,
        chrome_root.join("Default").join("Bookmarks")
    );
    assert!(chrome_default.bookmarks_path.is_file());
    assert!(chrome_default.has_bookmarks);
    assert!(chrome_default.signed_in);
    assert_eq!(chrome_default.last_active, 100.0);
    assert_eq!(chrome_default.display_name(), "Lin Work");
    assert_eq!(chrome_default.rail_label(), "Lin Work");

    // Newer profile without a Bookmarks file still appears (0 bookmarks), but
    // sorts after every profile that has one.
    let chrome_profile1 = account(&discovery, "chrome:Profile 1");
    assert!(!chrome_profile1.has_bookmarks);
    assert_eq!(chrome_profile1.last_active, 500.0);
    assert_eq!(chrome_profile1.profile_name, "个人");
    assert!(chrome_profile1.signed_in);

    // Edge: `edge_account_first_name` + `edge_account_last_name` form the
    // account name; Local State fields win over Preferences fallbacks.
    let edge_default = account(&discovery, "edge:Default");
    assert_eq!(edge_default.browser, Browser::Edge);
    assert_eq!(edge_default.profile_name, "Edge工作");
    assert_eq!(
        edge_default.email.as_deref(),
        Some("lin@acme.onmicrosoft.com")
    );
    assert_eq!(edge_default.account_name.as_deref(), Some("Lin Edge"));
    assert!(edge_default.signed_in);
    assert!(edge_default.has_bookmarks);
    assert_eq!(edge_default.last_active, 300.0);

    // Unsigned-in local Edge profile: sensible local fallback, profile name
    // kept, rail shows 本地账号.
    let edge_profile1 = account(&discovery, "edge:Profile 1");
    assert_eq!(edge_profile1.profile_name, "本地 Edge");
    assert_eq!(edge_profile1.email, None);
    assert_eq!(edge_profile1.account_name, None);
    assert!(!edge_profile1.signed_in);
    assert!(edge_profile1.is_local());
    assert_eq!(edge_profile1.display_name(), "本地 Edge");
    assert_eq!(edge_profile1.rail_label(), LOCAL_ACCOUNT_LABEL);
    assert!(!edge_profile1.has_bookmarks);
    assert_eq!(edge_profile1.last_active, 400.0);

    // Excluded: Guest/System/ephemeral/stale never show up.
    for excluded in [
        "chrome:Guest Profile",
        "chrome:System Profile",
        "chrome:Profile 3",
        "chrome:Profile 9",
    ] {
        assert!(
            !discovery.accounts.iter().any(|a| a.id == excluded),
            "{excluded} should have been filtered out"
        );
    }
    assert_eq!(discovery.accounts.len(), 5);
}

#[test]
fn preferences_fallback_without_local_state() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");

    // No Local State at all: disk scan + Preferences.account_info (array).
    make_profile(
        &chrome_root,
        "Default",
        Some(b"default-bookmarks"),
        Some(json!({
            "profile": { "name": "默认资料" },
            "account_info": [{
                "email": "fallback@example.com",
                "full_name": "Fallback User",
                "picture_url": "https://example.invalid/p.png"
            }]
        })),
    );
    // Local profile with no signed-in account info.
    make_profile(
        &chrome_root,
        "Profile 1",
        None,
        Some(json!({ "profile": { "name": "本地资料" }, "account_info": [] })),
    );
    // Only Bookmarks on disk: included as a local profile named after the dir.
    make_profile(&chrome_root, "Profile 2", Some(b"bookmarks-only"), None);
    // Single-object account_info is accepted too.
    make_profile(
        &chrome_root,
        "Profile 3",
        None,
        Some(json!({
            "account_info": { "email": "object@example.com", "full_name": "Object Form" }
        })),
    );
    // With several account_info entries, the first entry carrying an email is
    // the primary account (a name-only entry before it does not hide it).
    make_profile(
        &chrome_root,
        "Profile 4",
        None,
        Some(json!({
            "account_info": [
                { "email": "", "full_name": "Name Only" },
                { "email": "second@example.com", "full_name": "Second User" }
            ]
        })),
    );
    // Clearly not accounts / not profiles.
    make_profile(
        &chrome_root,
        "Guest Profile",
        Some(b"guest"),
        Some(json!({ "account_info": [{ "email": "guest@example.com" }] })),
    );
    make_profile(&chrome_root, "System Profile", Some(b"system"), None);
    fs::create_dir_all(chrome_root.join("Crashpad").join("reports")).unwrap();
    fs::write(chrome_root.join("Crashpad").join("settings.dat"), b"junk").unwrap();
    fs::create_dir_all(chrome_root.join("NotAProfile")).unwrap();

    let roots = BrowserRoots {
        chrome: Some(chrome_root),
        // A root that does not exist is silently ignored.
        edge: Some(tmp.path().join("missing-edge-root")),
    };
    let discovery = discover_accounts(&roots);
    assert!(
        discovery.warnings.is_empty(),
        "unexpected warnings: {:?}",
        discovery.warnings
    );
    assert_eq!(
        account_ids(&discovery),
        [
            "chrome:Default",
            "chrome:Profile 2",
            "chrome:Profile 1",
            "chrome:Profile 3",
            "chrome:Profile 4"
        ]
    );

    let default = account(&discovery, "chrome:Default");
    assert_eq!(default.profile_name, "默认资料");
    assert_eq!(default.email.as_deref(), Some("fallback@example.com"));
    assert_eq!(default.account_name.as_deref(), Some("Fallback User"));
    assert!(default.signed_in);
    assert!(default.has_bookmarks);
    assert_eq!(default.last_active, 0.0);
    assert_eq!(
        default.bookmarks_path,
        default.profile_dir.join("Bookmarks")
    );

    let local = account(&discovery, "chrome:Profile 1");
    assert_eq!(local.profile_name, "本地资料");
    assert_eq!(local.email, None);
    assert_eq!(local.account_name, None);
    assert!(!local.signed_in);
    assert_eq!(local.rail_label(), LOCAL_ACCOUNT_LABEL);
    assert_eq!(local.display_name(), "本地资料");
    assert!(!local.has_bookmarks);

    let dir_named = account(&discovery, "chrome:Profile 2");
    assert_eq!(dir_named.profile_name, "Profile 2");
    assert!(!dir_named.signed_in);
    assert_eq!(dir_named.email, None);
    assert!(dir_named.has_bookmarks);

    let object_form = account(&discovery, "chrome:Profile 3");
    assert_eq!(object_form.email.as_deref(), Some("object@example.com"));
    assert_eq!(object_form.account_name.as_deref(), Some("Object Form"));
    assert_eq!(object_form.profile_name, "Object Form");
    assert!(object_form.signed_in);
    assert!(!object_form.has_bookmarks);

    let multi_entry = account(&discovery, "chrome:Profile 4");
    assert_eq!(multi_entry.email.as_deref(), Some("second@example.com"));
    assert_eq!(multi_entry.account_name.as_deref(), Some("Second User"));
    assert_eq!(multi_entry.profile_name, "Second User");
    assert!(multi_entry.signed_in);
    assert!(!multi_entry.has_bookmarks);

    for excluded in [
        "chrome:Guest Profile",
        "chrome:System Profile",
        "chrome:Crashpad",
    ] {
        assert!(!account_ids(&discovery).contains(&excluded));
    }
    assert_eq!(discovery.accounts.len(), 5);
}

#[test]
fn local_state_without_account_fields_falls_back_to_preferences() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    // `name` is present, but account fields are missing -> Preferences fills
    // email/full_name while Local State's profile name still wins.
    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": {
                        "name": "工作",
                        "active_time": 50.0,
                        "is_ephemeral": false
                    }
                }
            }
        }),
    );
    make_profile(
        &chrome_root,
        "Default",
        Some(b"bookmarks"),
        Some(json!({
            "profile": { "name": "Preferences Name" },
            "account_info": [{
                "email": "prefs@example.com",
                "full_name": "Prefs Person",
                "picture_url": ""
            }]
        })),
    );

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert!(discovery.warnings.is_empty(), "{:?}", discovery.warnings);
    assert_eq!(account_ids(&discovery), ["chrome:Default"]);
    let default = account(&discovery, "chrome:Default");
    assert_eq!(default.profile_name, "工作");
    assert_eq!(default.email.as_deref(), Some("prefs@example.com"));
    assert_eq!(default.account_name.as_deref(), Some("Prefs Person"));
    assert!(default.signed_in);
    assert_eq!(default.last_active, 50.0);
    assert!(default.has_bookmarks);
}

#[test]
fn never_merges_accounts_by_email() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": { "name": "A", "user_name": "same@example.com", "gaia_name": "Alpha", "active_time": 20.0 },
                    "Profile 1": { "name": "B", "user_name": "same@example.com", "gaia_name": "Beta", "active_time": 10.0 }
                }
            }
        }),
    );
    make_profile(&chrome_root, "Default", Some(b"a"), None);
    make_profile(&chrome_root, "Profile 1", Some(b"b"), None);

    write_local_state(
        &edge_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": { "name": "C", "user_name": "same@example.com", "gaia_name": "Gamma", "active_time": 30.0 }
                }
            }
        }),
    );
    make_profile(&edge_root, "Default", Some(b"c"), None);

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: Some(edge_root),
    });
    assert!(discovery.warnings.is_empty(), "{:?}", discovery.warnings);
    assert_eq!(
        account_ids(&discovery),
        ["chrome:Default", "chrome:Profile 1", "edge:Default"]
    );
    assert_eq!(discovery.accounts.len(), 3);
    for account in &discovery.accounts {
        assert_eq!(account.email.as_deref(), Some("same@example.com"));
    }
    // Profile directory, not email, is the identity key.
    assert_eq!(account(&discovery, "chrome:Default").profile_dir, {
        let root = tmp.path().join("Chrome");
        root.join("Default")
    });
}

#[test]
fn last_active_profiles_breaks_ties_when_active_time_is_missing() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "last_used": "Profile 1",
                "last_active_profiles": ["Profile 1", "Default", "Profile 2"],
                "info_cache": {
                    "Default": { "name": "A", "user_name": "a@example.com" },
                    "Profile 1": { "name": "B", "user_name": "b@example.com" },
                    "Profile 2": { "name": "C", "user_name": "c@example.com", "active_time": 0.0 }
                }
            }
        }),
    );
    for dir in ["Default", "Profile 1", "Profile 2"] {
        make_profile(&chrome_root, dir, Some(b"bookmarks"), None);
    }
    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert!(discovery.warnings.is_empty(), "{:?}", discovery.warnings);
    assert_eq!(
        account_ids(&discovery),
        ["chrome:Profile 1", "chrome:Default", "chrome:Profile 2"]
    );
    for account in &discovery.accounts {
        assert_eq!(account.last_active, 0.0);
    }
}

#[test]
fn malformed_metadata_warns_and_falls_back_to_disk() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    // Chrome: corrupt Local State, valid Preferences + Bookmarks on disk.
    fs::write(chrome_root.join("Local State"), b"{ this is not json").unwrap();
    make_profile(
        &chrome_root,
        "Default",
        Some(b"bookmarks"),
        Some(json!({
            "profile": { "name": "恢复资料" },
            "account_info": [{ "email": "recovered@example.com", "full_name": "Recovered" }]
        })),
    );

    // Edge: valid `{}` Local State (no profile section) + corrupt Preferences.
    write_local_state(&edge_root, &json!({}));
    make_profile(&edge_root, "Profile 1", Some(b"bookmarks"), None);
    fs::write(
        edge_root.join("Profile 1").join("Preferences"),
        b"{ broken preferences",
    )
    .unwrap();

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: Some(edge_root),
    });

    assert_eq!(
        account_ids(&discovery),
        ["chrome:Default", "edge:Profile 1"]
    );
    assert_eq!(discovery.accounts.len(), 2);
    assert!(
        discovery
            .warnings
            .iter()
            .any(|w| w.contains("Chrome") && w.contains("Local State")),
        "expected Chrome Local State warning, got {:?}",
        discovery.warnings
    );
    assert!(
        discovery
            .warnings
            .iter()
            .any(|w| w.contains("Edge") && w.contains("Preferences")),
        "expected Edge Preferences warning, got {:?}",
        discovery.warnings
    );
    // Warnings must not leak account emails.
    let joined = discovery.warnings.join("\n");
    assert!(!joined.contains("recovered@example.com"));
    assert!(!joined.contains("lin@"));

    let chrome_default = account(&discovery, "chrome:Default");
    assert_eq!(chrome_default.profile_name, "恢复资料");
    assert_eq!(
        chrome_default.email.as_deref(),
        Some("recovered@example.com")
    );
    assert_eq!(chrome_default.account_name.as_deref(), Some("Recovered"));
    assert!(chrome_default.signed_in);
    assert!(chrome_default.has_bookmarks);

    let edge_profile = account(&discovery, "edge:Profile 1");
    assert_eq!(edge_profile.profile_name, "Profile 1");
    assert_eq!(edge_profile.email, None);
    assert_eq!(edge_profile.account_name, None);
    assert!(!edge_profile.signed_in);
    assert!(edge_profile.has_bookmarks);
}

#[test]
fn invalid_info_cache_shape_warns_but_still_scans_disk() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    write_local_state(
        &chrome_root,
        &json!({ "profile": { "info_cache": ["not", "an", "object"] } }),
    );
    make_profile(&chrome_root, "Default", Some(b"bookmarks"), None);
    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert_eq!(discovery.accounts.len(), 1);
    assert_eq!(discovery.accounts[0].id, "chrome:Default");
    assert!(
        discovery.warnings.iter().any(|w| w.contains("info_cache")),
        "{:?}",
        discovery.warnings
    );
}

#[test]
fn missing_roots_are_silent() {
    let discovery = discover_accounts(&BrowserRoots::default());
    assert!(discovery.accounts.is_empty());
    assert!(discovery.warnings.is_empty());

    let tmp = TempDir::new().unwrap();
    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(tmp.path().join("no-chrome")),
        edge: Some(tmp.path().join("no-edge")),
    });
    assert!(discovery.accounts.is_empty());
    assert!(discovery.warnings.is_empty());
}

#[test]
fn empty_and_whitespace_account_fields_use_local_fallbacks() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": {
                        "name": "   ",
                        "user_name": "   ",
                        "gaia_name": "",
                        "gaia_given_name": "  ",
                        "edge_account_first_name": "",
                        "edge_account_last_name": " ",
                        "edge_account_type": "   ",
                        "active_time": -5.0,
                        "is_ephemeral": "false"
                    }
                }
            }
        }),
    );
    make_profile(
        &chrome_root,
        "Default",
        None,
        Some(json!({ "profile": { "name": "  " }, "account_info": [] })),
    );
    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert!(discovery.warnings.is_empty(), "{:?}", discovery.warnings);
    let default = account(&discovery, "chrome:Default");
    // All names blank -> directory-name fallback; no account identity evidence.
    assert_eq!(default.profile_name, "Default");
    assert_eq!(default.account_name, None);
    assert_eq!(default.email, None);
    assert!(!default.signed_in);
    assert_eq!(default.rail_label(), LOCAL_ACCOUNT_LABEL);
    assert_eq!(default.last_active, 0.0);
    assert!(!default.has_bookmarks);
}

// ===========================================================================
// guard: pure process matching for Windows / macOS / Linux
// ===========================================================================

const CHROME_WIN: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
const EDGE_WIN: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
const WEBVIEW2_WIN: &str =
    r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\140.0.0.0\msedgewebview2.exe";

#[test]
fn guard_matches_windows_chrome_and_edge_processes() {
    // Chrome: name, path, either signal alone, case-insensitive.
    assert!(process_matches(
        Browser::Chrome,
        "chrome.exe",
        Some(Path::new(CHROME_WIN))
    ));
    assert!(process_matches(Browser::Chrome, "CHROME.EXE", None));
    assert!(process_matches(
        Browser::Chrome,
        "",
        Some(Path::new(CHROME_WIN))
    ));
    assert!(process_matches(
        Browser::Chrome,
        "chrome.exe",
        Some(Path::new(r"D:\Portable\Chrome\chrome.exe"))
    ));
    assert!(process_matches(
        Browser::Chrome,
        "chrome.exe",
        Some(Path::new(
            "C:/Program Files/Google/Chrome/Application/chrome.exe"
        ))
    ));
    assert!(process_matches(Browser::Chrome, "\"chrome.exe\"", None));
    assert!(process_matches(Browser::Chrome, CHROME_WIN, None));

    // Edge: msedge.exe only — never the WebView2 runtime or Edge launchers.
    assert!(process_matches(
        Browser::Edge,
        "msedge.exe",
        Some(Path::new(EDGE_WIN))
    ));
    assert!(process_matches(Browser::Edge, "MSEDGE.EXE", None));
    assert!(process_matches(
        Browser::Edge,
        "",
        Some(Path::new(EDGE_WIN))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "msedgewebview2.exe",
        Some(Path::new(WEBVIEW2_WIN))
    ));
    assert!(!process_matches(Browser::Edge, "msedgewebview2.exe", None));
    assert!(!process_matches(
        Browser::Edge,
        "msedgewebview2",
        Some(Path::new(WEBVIEW2_WIN))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "",
        Some(Path::new(WEBVIEW2_WIN))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "msedge_proxy.exe",
        Some(Path::new(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge_proxy.exe"
        ))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "msedge_pwa_launcher.exe",
        Some(Path::new(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge_pwa_launcher.exe"
        ))
    ));
    assert!(!process_matches(Browser::Edge, "msedge_update.exe", None));
    assert!(!process_matches(
        Browser::Edge,
        "Microsoft Edge WebView Helper",
        None
    ));

    // Cross-browser and unrelated processes do not match.
    assert!(!process_matches(
        Browser::Chrome,
        "msedge.exe",
        Some(Path::new(EDGE_WIN))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "chrome.exe",
        Some(Path::new(CHROME_WIN))
    ));
    assert!(!process_matches(
        Browser::Chrome,
        "notepad.exe",
        Some(Path::new(r"C:\Windows\System32\notepad.exe"))
    ));
    assert!(!process_matches(
        Browser::Chrome,
        "chrome_installer.exe",
        None
    ));
    assert!(!process_matches(Browser::Chrome, "chrome_proxy.exe", None));
    assert!(!process_matches(
        Browser::Chrome,
        "chromium.exe",
        Some(Path::new(r"C:\Chromium\Application\chromium.exe"))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "Microsoft Edge WebView2",
        None
    ));
}

const CHROME_MAC: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const CHROME_HELPER_MAC: &str = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/140.0/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)";
const CHROME_CRASHPAD_MAC: &str = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/140.0/Helpers/chrome_crashpad_handler";
const EDGE_MAC: &str = "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge";
const EDGE_HELPER_MAC: &str = "/Applications/Microsoft Edge.app/Contents/Frameworks/Microsoft Edge Framework.framework/Versions/140.0/Helpers/Microsoft Edge Helper (Renderer).app/Contents/MacOS/Microsoft Edge Helper (Renderer)";
const EDGE_CRASHPAD_MAC: &str = "/Applications/Microsoft Edge.app/Contents/Frameworks/Microsoft Edge Framework.framework/Versions/140.0/Helpers/msedge_crashpad_handler";

#[test]
fn guard_matches_macos_chrome_and_edge_processes() {
    // Chrome main app + helpers (Renderer/GPU/...), crashpad, truncated names.
    assert!(process_matches(Browser::Chrome, "Google Chrome", None));
    assert!(process_matches(
        Browser::Chrome,
        "",
        Some(Path::new(CHROME_MAC))
    ));
    assert!(process_matches(
        Browser::Chrome,
        "Google Chrome Helper (Renderer)",
        None
    ));
    assert!(process_matches(
        Browser::Chrome,
        "Google Chrome Helper (GPU)",
        None
    ));
    assert!(process_matches(
        Browser::Chrome,
        "Google Chrome Helper",
        None
    ));
    assert!(process_matches(
        Browser::Chrome,
        "",
        Some(Path::new(CHROME_HELPER_MAC))
    ));
    assert!(process_matches(
        Browser::Chrome,
        "Google Chrome Crashpad Handler",
        None
    ));
    assert!(process_matches(
        Browser::Chrome,
        "chrome_crashpad_handler",
        Some(Path::new(CHROME_CRASHPAD_MAC))
    ));
    // Truncated 15-char comm-style helper name.
    assert!(process_matches(Browser::Chrome, "Google Chrome H", None));
    assert!(process_matches(Browser::Chrome, "google chrome", None));

    // Edge main app + helpers + crashpad.
    assert!(process_matches(Browser::Edge, "Microsoft Edge", None));
    assert!(process_matches(
        Browser::Edge,
        "",
        Some(Path::new(EDGE_MAC))
    ));
    assert!(process_matches(
        Browser::Edge,
        "Microsoft Edge Helper (Renderer)",
        None
    ));
    assert!(process_matches(
        Browser::Edge,
        "Microsoft Edge Helper (GPU)",
        None
    ));
    assert!(process_matches(
        Browser::Edge,
        "",
        Some(Path::new(EDGE_HELPER_MAC))
    ));
    assert!(process_matches(
        Browser::Edge,
        "Microsoft Edge Crashpad Handler",
        None
    ));
    assert!(process_matches(
        Browser::Edge,
        "msedge_crashpad_handler",
        Some(Path::new(EDGE_CRASHPAD_MAC))
    ));

    // Cross-browser isolation and unrelated apps.
    assert!(!process_matches(
        Browser::Chrome,
        "Microsoft Edge",
        Some(Path::new(EDGE_MAC))
    ));
    assert!(!process_matches(
        Browser::Chrome,
        "Microsoft Edge Helper (Renderer)",
        Some(Path::new(EDGE_HELPER_MAC))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "Google Chrome",
        Some(Path::new(CHROME_MAC))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "Google Chrome Helper (Renderer)",
        Some(Path::new(CHROME_HELPER_MAC))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "Safari",
        Some(Path::new("/Applications/Safari.app/Contents/MacOS/Safari"))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "Microsoft Edge WebView Helper",
        None
    ));
    assert!(!process_matches(Browser::Chrome, "Electron", None));
}

const CHROME_LINUX: &str = "/opt/google/chrome/chrome";
const CHROME_CRASHPAD_LINUX: &str = "/opt/google/chrome/chrome_crashpad_handler";
const EDGE_LINUX: &str = "/opt/microsoft/msedge/msedge";
const EDGE_CRASHPAD_LINUX: &str = "/opt/microsoft/msedge/msedge_crashpad_handler";

#[test]
fn guard_matches_linux_chrome_and_edge_processes() {
    // Chrome: main process, crashpad handler, truncated 15-char name, exe path.
    assert!(process_matches(Browser::Chrome, "chrome", None));
    assert!(process_matches(
        Browser::Chrome,
        "",
        Some(Path::new(CHROME_LINUX))
    ));
    assert!(process_matches(
        Browser::Chrome,
        "chrome_crashpad_handler",
        None
    ));
    assert!(process_matches(
        Browser::Chrome,
        "chrome_crashpad_handler",
        Some(Path::new(CHROME_CRASHPAD_LINUX))
    ));
    assert!(process_matches(Browser::Chrome, "chrome_crashpad", None));
    assert!(process_matches(Browser::Chrome, CHROME_LINUX, None));

    // Edge: msedge + handler; WebView is excluded.
    assert!(process_matches(Browser::Edge, "msedge", None));
    assert!(process_matches(
        Browser::Edge,
        "",
        Some(Path::new(EDGE_LINUX))
    ));
    assert!(process_matches(
        Browser::Edge,
        "msedge_crashpad_handler",
        None
    ));
    assert!(process_matches(
        Browser::Edge,
        "msedge_crashpad_handler",
        Some(Path::new(EDGE_CRASHPAD_LINUX))
    ));
    assert!(process_matches(Browser::Edge, "msedge_crashpad", None));
    assert!(process_matches(Browser::Edge, EDGE_LINUX, None));
    assert!(!process_matches(Browser::Edge, "msedgewebview2", None));
    assert!(!process_matches(
        Browser::Edge,
        "msedgewebview2",
        Some(Path::new("/opt/microsoft/msedge/msedgewebview2"))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "microsoft-edge-stable",
        Some(Path::new("/usr/bin/microsoft-edge-stable"))
    ));

    // Cross-browser, Chromium, Electron and unrelated processes are not matched.
    assert!(!process_matches(
        Browser::Chrome,
        "msedge",
        Some(Path::new(EDGE_LINUX))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "chrome",
        Some(Path::new(CHROME_LINUX))
    ));
    assert!(!process_matches(
        Browser::Chrome,
        "chromium",
        Some(Path::new("/usr/lib/chromium/chromium"))
    ));
    assert!(!process_matches(
        Browser::Edge,
        "electron",
        Some(Path::new("/usr/lib/electron/electron"))
    ));
    assert!(!process_matches(
        Browser::Chrome,
        "code",
        Some(Path::new("/usr/share/code/code"))
    ));
    assert!(!process_matches(Browser::Chrome, "chrome-sandbox", None));
    assert!(!process_matches(Browser::Edge, "msedge_proxy", None));
}

#[test]
fn guard_browser_running_returns_consistent_snapshot() {
    let running = browser_running();
    assert_eq!(running.chrome, running.is_running(Browser::Chrome));
    assert_eq!(running.edge, running.is_running(Browser::Edge));
    assert_eq!(running.any(), running.chrome || running.edge);
    let default = BrowserRunning::default();
    assert!(!default.any());
    assert!(!default.is_running(Browser::Chrome));
    assert!(!default.is_running(Browser::Edge));
}

// ===========================================================================
// fsutil: app data dir
// ===========================================================================

#[test]
fn default_data_dir_is_local_non_roaming_app_data() {
    let dir = default_data_dir();
    assert_eq!(
        dir.file_name().and_then(|name| name.to_str()),
        Some(APP_DIR_NAME)
    );
    assert_eq!(default_backup_dir(), dir.join(BACKUPS_DIR_NAME));
    let normalized = dir
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        assert!(
            normalized.contains("/appdata/local/"),
            "expected LOCALAPPDATA path, got {}",
            dir.display()
        );
        assert!(
            !normalized.contains("/appdata/roaming/"),
            "must not use Roaming app data, got {}",
            dir.display()
        );
    }
    #[cfg(target_os = "macos")]
    {
        assert!(
            normalized.ends_with("/library/application support/markbay"),
            "expected Application Support path, got {}",
            dir.display()
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let xdg = std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .filter(|value| Path::new(value).is_absolute());
        let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
        if let Some(xdg) = xdg {
            assert_eq!(dir, PathBuf::from(xdg).join(APP_DIR_NAME));
        } else if let Some(home) = home {
            assert_eq!(
                dir,
                PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join(APP_DIR_NAME)
            );
        } else {
            assert!(normalized.ends_with("/markbay"));
        }
    }
}

#[test]
fn local_data_dir_mapping_for_all_platforms() {
    // Windows: LOCALAPPDATA, never APPDATA (Roaming).
    let win = local_data_dir_for(
        Platform::Windows,
        lookup(&[
            ("LOCALAPPDATA", r"C:\Users\Ada\AppData\Local"),
            ("APPDATA", r"C:\Users\Ada\AppData\Roaming"),
            ("USERPROFILE", r"C:\Users\Ada"),
        ]),
    );
    assert_eq!(
        win,
        Path::new(r"C:\Users\Ada\AppData\Local").join(APP_DIR_NAME)
    );
    assert!(!win.to_string_lossy().contains("Roaming"));

    let win_fallback = local_data_dir_for(
        Platform::Windows,
        lookup(&[("USERPROFILE", r"C:\Users\Ada")]),
    );
    assert_eq!(
        win_fallback,
        Path::new(r"C:\Users\Ada")
            .join("AppData")
            .join("Local")
            .join(APP_DIR_NAME)
    );

    // macOS: Application Support.
    let mac = local_data_dir_for(Platform::MacOs, lookup(&[("HOME", "/Users/ada")]));
    assert_eq!(
        mac,
        Path::new("/Users/ada")
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME)
    );

    // Linux: XDG_DATA_HOME or ~/.local/share.
    let linux = local_data_dir_for(Platform::Linux, lookup(&[("HOME", "/home/ada")]));
    assert_eq!(
        linux,
        Path::new("/home/ada")
            .join(".local")
            .join("share")
            .join(APP_DIR_NAME)
    );
    let xdg = local_data_dir_for(
        Platform::Linux,
        lookup(&[("HOME", "/home/ada"), ("XDG_DATA_HOME", "/data/share")]),
    );
    assert_eq!(xdg, Path::new("/data/share").join(APP_DIR_NAME));
}

// ===========================================================================
// fsutil: backups
// ===========================================================================

fn dir_entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn assert_no_temp_files(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with(".markbay-write-"),
            "leftover temp file {name} in {}",
            dir.display()
        );
    }
}

fn read_manifest(info: &BackupInfo) -> Value {
    serde_json::from_slice(&fs::read(&info.manifest_path).unwrap()).unwrap()
}

fn set_manifest_created_at(manifest_path: &Path, created_at: &str) {
    let mut value: Value = serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
    value["created_at"] = Value::String(created_at.to_string());
    fs::write(manifest_path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

#[test]
fn backup_copies_exact_bytes_and_writes_manifest() {
    let tmp = TempDir::new().unwrap();
    let source_dir = tmp.path().join("Chrome").join("Default");
    fs::create_dir_all(&source_dir).unwrap();
    let source = source_dir.join("Bookmarks");

    // Binary-ish payload: CRLF, NUL, invalid UTF-8 and a BOM-like prefix. The
    // snapshot must be byte-identical (no newline/encoding normalization).
    let mut original = Vec::new();
    original.extend_from_slice(b"\xEF\xBB\xBF{\"checksum\":\"abc\",\"roots\":{}}");
    original.extend_from_slice(&[0x00, 0xFF, 0x80, 0xFE, 0x0D, 0x0A]);
    original.extend_from_slice(b"\r\n  trailing spaces  \r\n");
    fs::write(&source, &original).unwrap();

    let backup_root = tmp.path().join("data").join("backups");
    let info = backup_bookmarks(&source, &backup_root).unwrap();

    // Source untouched.
    assert_eq!(fs::read(&source).unwrap(), original);

    // Layout: <backup_root>/<id>/{Bookmarks, manifest.json}.
    let backup_dir = backup_root.join(&info.id);
    assert_eq!(info.backup_path, backup_dir.join("Bookmarks"));
    assert_eq!(info.manifest_path, backup_dir.join("manifest.json"));
    assert_eq!(info.source_path, source);
    assert_eq!(info.byte_len, original.len() as u64);
    assert!(info.backup_path.is_file());
    assert!(info.manifest_path.is_file());
    assert_eq!(fs::read(&info.backup_path).unwrap(), original);
    assert_eq!(dir_entry_names(&backup_dir), ["Bookmarks", "manifest.json"]);
    assert_eq!(dir_entry_names(&backup_root), [info.id.as_str()]);
    assert_no_temp_files(&backup_dir);
    assert_no_temp_files(&backup_root);

    // Id format: YYYYMMDD-HHMMSS-mmm-<8 lowercase hex>.
    let parts: Vec<&str> = info.id.split('-').collect();
    assert_eq!(parts.len(), 4, "unexpected backup id {}", info.id);
    assert_eq!(
        [
            parts[0].len(),
            parts[1].len(),
            parts[2].len(),
            parts[3].len()
        ],
        [8, 6, 3, 8]
    );
    assert!(parts[..3]
        .iter()
        .all(|part| part.chars().all(|c| c.is_ascii_digit())));
    assert!(parts[3]
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));

    // created_at: UTC RFC 3339 with milliseconds (fixed width, sortable).
    assert_eq!(info.created_at.len(), 24, "{}", info.created_at);
    assert!(info.created_at.ends_with('Z'));
    let bytes = info.created_at.as_bytes();
    assert_eq!(bytes[4], b'-');
    assert_eq!(bytes[7], b'-');
    assert_eq!(bytes[10], b'T');
    assert_eq!(bytes[13], b':');
    assert_eq!(bytes[16], b':');
    assert_eq!(bytes[19], b'.');

    // Manifest content.
    let manifest = read_manifest(&info);
    assert_eq!(manifest["schema"], 1);
    assert_eq!(manifest["id"], info.id);
    assert_eq!(manifest["created_at"], info.created_at);
    assert_eq!(manifest["source_path"], source.to_string_lossy().as_ref());
    assert_eq!(manifest["snapshot_file"], "Bookmarks");
    assert_eq!(manifest["byte_len"], original.len() as u64);
    assert_eq!(manifest["sha256"], hex::encode(Sha256::digest(&original)));

    // list_backups round-trips and returns the same snapshot metadata.
    let listed = list_backups(&backup_root).unwrap();
    assert_eq!(listed, vec![info.clone()]);
    assert_eq!(listed[0].backup_path, info.backup_path);
    assert_eq!(listed[0].manifest_path, info.manifest_path);

    // Missing backup root = no backups yet.
    assert!(list_backups(&tmp.path().join("never-created"))
        .unwrap()
        .is_empty());
    // A file where the backup root is expected is an error, not silence.
    let file_root = tmp.path().join("backup-root-is-a-file");
    fs::write(&file_root, b"x").unwrap();
    assert!(list_backups(&file_root).is_err());
}

#[test]
fn backup_with_manifest_like_source_name_falls_back_to_bookmarks() {
    let tmp = TempDir::new().unwrap();
    // A source basename that would collide with the manifest filename inside
    // the backup directory must not overwrite it.
    let source = tmp.path().join("manifest.json");
    fs::write(&source, b"raw bookmark bytes").unwrap();
    let backup_root = tmp.path().join("backups");
    let info = backup_bookmarks(&source, &backup_root).unwrap();
    assert_eq!(
        info.backup_path.file_name().and_then(|name| name.to_str()),
        Some("Bookmarks")
    );
    assert_eq!(fs::read(&info.backup_path).unwrap(), b"raw bookmark bytes");
    let manifest = read_manifest(&info);
    assert_eq!(manifest["snapshot_file"], "Bookmarks");
    assert_eq!(list_backups(&backup_root).unwrap().len(), 1);
}

#[test]
fn backups_are_unique_and_listed_newest_first() {
    let tmp = TempDir::new().unwrap();
    let source = tmp.path().join("Bookmarks");
    fs::write(&source, b"v1").unwrap();
    let backup_root = tmp.path().join("backups");

    let first = backup_bookmarks(&source, &backup_root).unwrap();
    fs::write(&source, b"v2").unwrap();
    let second = backup_bookmarks(&source, &backup_root).unwrap();
    let third = backup_bookmarks(&source, &backup_root).unwrap();

    // Rapid backups must get distinct directories and independent snapshots.
    assert_ne!(first.id, second.id);
    assert_ne!(second.id, third.id);
    assert_ne!(first.id, third.id);
    assert_eq!(fs::read(&first.backup_path).unwrap(), b"v1");
    assert_eq!(fs::read(&second.backup_path).unwrap(), b"v2");
    assert_eq!(fs::read(&third.backup_path).unwrap(), b"v2");

    // Even when created back-to-back inside the same millisecond, timestamps
    // are strictly increasing and list_backups returns newest first.
    assert!(first.created_at < second.created_at);
    assert!(second.created_at < third.created_at);
    let rapid = list_backups(&backup_root).unwrap();
    let rapid_ids: Vec<&str> = rapid.iter().map(|info| info.id.as_str()).collect();
    assert_eq!(
        rapid_ids,
        [third.id.as_str(), second.id.as_str(), first.id.as_str()]
    );

    // Pin created_at values out of creation order to prove list sorting is
    // driven by manifest timestamps (newest first), not directory order.
    set_manifest_created_at(&first.manifest_path, "2026-01-01T00:00:00.000Z");
    set_manifest_created_at(&second.manifest_path, "2026-01-02T00:00:00.000Z");
    set_manifest_created_at(&third.manifest_path, "2026-01-01T12:00:00.000Z");

    // Junk that list_backups must ignore.
    fs::create_dir_all(backup_root.join("not-a-backup")).unwrap();
    let broken = backup_root.join("broken-manifest");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("manifest.json"), b"{ not json").unwrap();
    let missing_snapshot = backup_root.join("20260103-000000-000-deadbeef");
    fs::create_dir_all(&missing_snapshot).unwrap();
    fs::write(
        missing_snapshot.join("manifest.json"),
        serde_json::to_vec(&json!({
            "schema": 1,
            "id": "20260103-000000-000-deadbeef",
            "created_at": "2030-01-01T00:00:00.000Z",
            "source_path": "x",
            "snapshot_file": "Bookmarks",
            "byte_len": 0,
            "sha256": ""
        }))
        .unwrap(),
    )
    .unwrap();
    let wrong_schema = backup_root.join("20260103-000000-001-deadbeef");
    fs::create_dir_all(&wrong_schema).unwrap();
    fs::write(
        wrong_schema.join("manifest.json"),
        serde_json::to_vec(&json!({
            "schema": 99,
            "id": "20260103-000000-001-deadbeef",
            "created_at": "2030-01-01T00:00:00.000Z",
            "source_path": "x",
            "snapshot_file": "Bookmarks",
            "byte_len": 0,
            "sha256": ""
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(wrong_schema.join("Bookmarks"), b"x").unwrap();
    fs::write(backup_root.join("stray-file.txt"), b"x").unwrap();

    let listed = list_backups(&backup_root).unwrap();
    let ids: Vec<&str> = listed.iter().map(|info| info.id.as_str()).collect();
    assert_eq!(
        ids,
        [second.id.as_str(), third.id.as_str(), first.id.as_str()]
    );
    assert_eq!(listed[0].created_at, "2026-01-02T00:00:00.000Z");
    assert_eq!(listed[1].created_at, "2026-01-01T12:00:00.000Z");
    assert_eq!(listed[2].created_at, "2026-01-01T00:00:00.000Z");
    assert_eq!(listed[0].backup_path, second.backup_path);
    assert_eq!(listed[0].byte_len, 2);
    assert_eq!(listed[0].source_path, source);
    assert_eq!(listed[2].backup_path, first.backup_path);
    assert_eq!(fs::read(&listed[2].backup_path).unwrap(), b"v1");
}

#[test]
fn backup_errors_do_not_leave_partial_directories() {
    let tmp = TempDir::new().unwrap();
    let backup_root = tmp.path().join("backups");

    // Missing source: error and no backup root created.
    let err = backup_bookmarks(&tmp.path().join("missing-Bookmarks"), &backup_root).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert!(!backup_root.exists());

    // Directory as source: rejected, still no backup root.
    let source_dir = tmp.path().join("a-directory");
    fs::create_dir_all(&source_dir).unwrap();
    let err = backup_bookmarks(&source_dir, &backup_root).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert!(!backup_root.exists());

    // Backup root exists as a file: error (no partial directory).
    let file_root = tmp.path().join("root-is-file");
    fs::write(&file_root, b"keep").unwrap();
    let source = tmp.path().join("Bookmarks");
    fs::write(&source, b"data").unwrap();
    assert!(backup_bookmarks(&source, &file_root).is_err());
    assert_eq!(fs::read(&file_root).unwrap(), b"keep");
    assert_no_temp_files(tmp.path());
}

// ===========================================================================
// fsutil: atomic_write
// ===========================================================================

#[test]
fn atomic_write_writes_and_replaces_existing_destination() {
    let tmp = TempDir::new().unwrap();
    let target = tmp.path().join("Bookmarks");

    // New file.
    atomic_write(&target, b"first").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"first");
    assert_no_temp_files(tmp.path());
    assert_eq!(dir_entry_names(tmp.path()), ["Bookmarks"]);

    // Overwrite with longer binary payload.
    let mut longer = vec![0u8; 131_072];
    for (index, byte) in longer.iter_mut().enumerate() {
        *byte = u8::try_from(index % 251).unwrap();
    }
    atomic_write(&target, &longer).unwrap();
    assert_eq!(fs::read(&target).unwrap(), longer);
    assert_no_temp_files(tmp.path());
    assert_eq!(dir_entry_names(tmp.path()), ["Bookmarks"]);

    // Overwrite with a shorter payload: the old tail must be gone.
    atomic_write(&target, b"short").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"short");
    assert_no_temp_files(tmp.path());
    assert_eq!(dir_entry_names(tmp.path()), ["Bookmarks"]);

    // Overwrite with empty bytes.
    atomic_write(&target, b"").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"");
    assert_no_temp_files(tmp.path());
    assert_eq!(dir_entry_names(tmp.path()), ["Bookmarks"]);

    // Overwrite with non-UTF-8 bytes.
    atomic_write(&target, &[0x00, 0xFF, 0x80, 0x0D, 0x0A]).unwrap();
    assert_eq!(fs::read(&target).unwrap(), [0x00, 0xFF, 0x80, 0x0D, 0x0A]);
    assert_eq!(dir_entry_names(tmp.path()), ["Bookmarks"]);
}

#[test]
fn atomic_write_failures_leave_destination_intact_and_clean_temp() {
    let tmp = TempDir::new().unwrap();

    // 1) Destination is a directory: replacing it must fail, contents survive.
    let target_dir = tmp.path().join("target-dir");
    fs::create_dir_all(&target_dir).unwrap();
    fs::write(target_dir.join("keep.txt"), b"keep").unwrap();
    assert!(atomic_write(&target_dir, b"replacement").is_err());
    assert!(target_dir.is_dir());
    assert_eq!(fs::read(target_dir.join("keep.txt")).unwrap(), b"keep");
    assert_no_temp_files(tmp.path());
    assert_eq!(dir_entry_names(tmp.path()), ["target-dir"]);

    // 2) Parent path is a regular file: temp cannot be created, file intact.
    let blocker = tmp.path().join("blocker");
    fs::write(&blocker, b"original-blocker").unwrap();
    assert!(atomic_write(&blocker.join("child"), b"x").is_err());
    assert_eq!(fs::read(&blocker).unwrap(), b"original-blocker");
    assert_no_temp_files(tmp.path());

    // 3) Missing parent directory: error, nothing created.
    let missing = tmp.path().join("missing-parent").join("Bookmarks");
    assert!(atomic_write(&missing, b"x").is_err());
    assert!(!tmp.path().join("missing-parent").exists());
    assert_no_temp_files(tmp.path());

    // 4) Path without a file name: invalid input, no temp file.
    assert!(atomic_write(tmp.path(), b"x").is_err());
    assert_no_temp_files(tmp.path());

    // 5) Windows: a read-only existing destination makes MoveFileEx fail; the
    // original bytes must survive and the temp file must be removed.
    #[cfg(windows)]
    {
        let readonly_target = tmp.path().join("readonly-Bookmarks");
        fs::write(&readonly_target, b"original").unwrap();
        let original_permissions = fs::metadata(&readonly_target).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&readonly_target, permissions).unwrap();

        let result = atomic_write(&readonly_target, b"replacement");

        fs::set_permissions(&readonly_target, original_permissions).unwrap();

        assert!(
            result.is_err(),
            "replacing a read-only destination should fail on Windows"
        );
        assert_eq!(fs::read(&readonly_target).unwrap(), b"original");
        assert_no_temp_files(tmp.path());
    }
}

#[cfg(unix)]
#[test]
fn atomic_write_preserves_existing_permissions_on_unix() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new().unwrap();
    let target = tmp.path().join("Bookmarks");
    fs::write(&target, b"old").unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

    atomic_write(&target, b"new").unwrap();

    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(fs::read(&target).unwrap(), b"new");
    assert_no_temp_files(tmp.path());
}

#[cfg(unix)]
#[test]
fn atomic_write_unwritable_directory_keeps_original_on_unix() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("locked");
    fs::create_dir_all(&dir).unwrap();
    let target = dir.join("Bookmarks");
    fs::write(&target, b"original").unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();

    let result = atomic_write(&target, b"replacement");

    // Restore permissions before asserting so TempDir cleanup works.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();

    match result {
        Ok(()) => {
            // Running as root can write into a 0555 directory; no failure can
            // be simulated this way, so only check the successful outcome.
            assert_eq!(fs::read(&target).unwrap(), b"replacement");
        }
        Err(_) => {
            assert_eq!(fs::read(&target).unwrap(), b"original");
            assert_no_temp_files(&dir);
            assert_eq!(dir_entry_names(&dir), ["Bookmarks"]);
        }
    }
}

#[test]
fn embedded_edge_webview_host_is_not_the_edge_browser() {
    use std::ffi::OsString;

    let embedded = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "--embedded-browser-edgeview=1",
        "--edge-webview-host-pid=10400",
        "--embedded-browser-edgeview-handle=2624",
    ]
    .map(OsString::from);
    assert!(is_embedded_webview_host(&embedded));

    let renderer = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "--type=renderer",
    ]
    .map(OsString::from);
    assert!(!is_embedded_webview_host(&renderer));
    let main =
        [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"].map(OsString::from);
    assert!(!is_embedded_webview_host(&main));

    // The pure name/path matcher still treats msedge.exe as Edge. The exclusion
    // is applied by `browser_running()` only when the embedded-host command line
    // marker is present, so a real browser with the same exe is still guarded.
    assert!(process_matches(
        Browser::Edge,
        "msedge.exe",
        Some(Path::new(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
        ))
    ));
}

#[test]
fn account_bookmarks_preferred_over_local_bookmarks() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    // Account-only profile: no local Bookmarks, only AccountBookmarks.
    make_profile(&chrome_root, "Profile 1", None, None);
    fs::write(
        chrome_root.join("Profile 1").join("AccountBookmarks"),
        b"account-only",
    )
    .unwrap();

    // Both files present: AccountBookmarks is the active account tree.
    make_profile(&chrome_root, "Profile 2", Some(b"local"), None);
    fs::write(
        chrome_root.join("Profile 2").join("AccountBookmarks"),
        b"account",
    )
    .unwrap();

    // Edge local profile with Bookmarks only keeps Bookmarks.
    make_profile(&edge_root, "Default", Some(b"edge-local"), None);

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root.clone()),
        edge: Some(edge_root.clone()),
    });

    let p1 = account(&discovery, "chrome:Profile 1");
    assert_eq!(
        p1.bookmarks_path,
        chrome_root.join("Profile 1").join("AccountBookmarks")
    );
    assert!(p1.has_bookmarks);

    let p2 = account(&discovery, "chrome:Profile 2");
    assert_eq!(
        p2.bookmarks_path,
        chrome_root.join("Profile 2").join("AccountBookmarks")
    );
    assert!(p2.has_bookmarks);

    let edge_default = account(&discovery, "edge:Default");
    assert_eq!(
        edge_default.bookmarks_path,
        edge_root.join("Default").join("Bookmarks")
    );
    assert!(edge_default.has_bookmarks);
}

// ===========================================================================
// real profile avatars and browser cloud-sync metadata
// ===========================================================================

const TINY_PNG: &[u8] = b"\x89PNG\r\n\x1a\nmarkbay-avatar-test";

#[test]
fn real_avatar_uses_the_cached_profile_picture_without_network_access() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": {
                        "name": "A", "user_name": "a@example.com", "gaia_name": "A",
                        "gaia_picture_file_name": "Google Profile Picture.png",
                        "is_using_default_avatar": false, "use_gaia_picture": true
                    },
                    "Profile 1": {
                        "name": "B", "user_name": "b@example.com", "gaia_name": "B",
                        "is_using_default_avatar": false, "use_gaia_picture": true
                    },
                    "Profile 2": {
                        "name": "C", "user_name": "c@example.com", "gaia_name": "C",
                        "gaia_picture_file_name": "Google Profile Picture.png",
                        "is_using_default_avatar": true, "use_gaia_picture": true
                    },
                    "Profile 3": {
                        "name": "D", "user_name": "d@example.com", "gaia_name": "D",
                        "gaia_picture_file_name": "Google Profile Picture.png",
                        "is_using_default_avatar": false, "use_gaia_picture": false
                    },
                    "Profile 4": {
                        "name": "E", "user_name": "e@example.com", "gaia_name": "E",
                        "gaia_picture_file_name": "../escape.png"
                    },
                    "Profile 5": {
                        "name": "F", "user_name": "f@example.com", "gaia_name": "F",
                        "gaia_picture_file_name": "not-an-image.png"
                    }
                }
            }
        }),
    );
    for dir in [
        "Default",
        "Profile 1",
        "Profile 2",
        "Profile 3",
        "Profile 4",
        "Profile 5",
    ] {
        make_profile(&chrome_root, dir, None, None);
    }
    fs::write(
        chrome_root
            .join("Default")
            .join("Google Profile Picture.png"),
        TINY_PNG,
    )
    .unwrap();
    // Profile 1 has no recorded filename: the browser-standard fallback name
    // still finds the cached account picture.
    fs::write(
        chrome_root
            .join("Profile 1")
            .join("Google Profile Picture.png"),
        TINY_PNG,
    )
    .unwrap();
    for dir in ["Profile 2", "Profile 3"] {
        fs::write(
            chrome_root.join(dir).join("Google Profile Picture.png"),
            TINY_PNG,
        )
        .unwrap();
    }
    // A traversal in the recorded filename must never escape the profile dir.
    fs::write(chrome_root.join("escape.png"), TINY_PNG).unwrap();
    fs::write(
        chrome_root.join("Profile 5").join("not-an-image.png"),
        b"<html>not an avatar</html>",
    )
    .unwrap();

    write_local_state(
        &edge_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Profile 1": {
                        "name": "E", "user_name": "e@example.com", "gaia_name": "E",
                        "gaia_picture_file_name": "Edge Profile Picture.png",
                        "is_using_default_avatar": false, "use_gaia_picture": true
                    }
                }
            }
        }),
    );
    make_profile(&edge_root, "Profile 1", None, None);
    fs::write(
        edge_root.join("Profile 1").join("Edge Profile Picture.png"),
        TINY_PNG,
    )
    .unwrap();

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root.clone()),
        edge: Some(edge_root.clone()),
    });

    let default = account(&discovery, "chrome:Default");
    let avatar = default.avatar.as_ref().expect("cached avatar");
    assert_eq!(
        avatar.path,
        chrome_root
            .join("Default")
            .join("Google Profile Picture.png")
    );
    assert!(avatar.data_url.starts_with("data:image/png;base64,"));
    assert!(avatar
        .data_url
        .ends_with("iVBORw0KGgptYXJrYmF5LWF2YXRhci10ZXN0"));

    assert!(account(&discovery, "chrome:Profile 1").avatar.is_some());
    assert!(account(&discovery, "chrome:Profile 2").avatar.is_none());
    assert!(account(&discovery, "chrome:Profile 3").avatar.is_none());
    assert!(account(&discovery, "chrome:Profile 4").avatar.is_none());
    assert!(account(&discovery, "chrome:Profile 5").avatar.is_none());

    let edge = account(&discovery, "edge:Profile 1");
    assert_eq!(
        edge.avatar.as_ref().expect("edge avatar").path,
        edge_root.join("Profile 1").join("Edge Profile Picture.png")
    );
}

#[test]
fn cloud_sync_flags_follow_chrome_edge_profile_metadata() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    let edge_root = make_root(tmp.path(), "Edge");

    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "ChromeSync": { "name": "A", "user_name": "a@example.com", "gaia_name": "A" },
                    "ChromeAccount": { "name": "B", "user_name": "b@example.com", "gaia_name": "B" },
                    "ChromeLocal": { "name": "C", "user_name": "c@example.com", "gaia_name": "C" },
                    "ChromeLegacy": { "name": "D", "user_name": "d@example.com", "gaia_name": "D" },
                    "ChromeBookmarksOff": { "name": "E", "user_name": "e@example.com", "gaia_name": "E" }
                }
            }
        }),
    );
    make_profile(
        &chrome_root,
        "ChromeSync",
        Some(b"bookmarks"),
        Some(json!({
            "sync": {
                "has_setup_completed": true,
                "data_type_status_for_sync_to_signin": { "bookmarks": true }
            }
        })),
    );
    make_profile(
        &chrome_root,
        "ChromeAccount",
        None,
        Some(json!({
            "sync": { "data_type_status_for_sync_to_signin": { "bookmarks": false } }
        })),
    );
    fs::write(
        chrome_root.join("ChromeAccount").join("AccountBookmarks"),
        b"account-tree",
    )
    .unwrap();
    make_profile(&chrome_root, "ChromeLocal", Some(b"bookmarks"), None);
    make_profile(
        &chrome_root,
        "ChromeLegacy",
        Some(b"bookmarks"),
        Some(json!({ "sync": { "has_setup_completed": true } })),
    );
    make_profile(
        &chrome_root,
        "ChromeBookmarksOff",
        Some(b"bookmarks"),
        Some(json!({
            "sync": { "has_setup_completed": true, "bookmarks": false }
        })),
    );

    write_local_state(
        &edge_root,
        &json!({
            "profile": {
                "info_cache": {
                    "EdgeSync": {
                        "name": "F", "user_name": "f@example.com", "gaia_name": "F",
                        "edge_sync_enabled": true
                    },
                    "EdgeLocalStateFallback": {
                        "name": "G", "user_name": "g@example.com", "gaia_name": "G",
                        "edge_sync_enabled": true
                    },
                    "EdgeBookmarksOff": {
                        "name": "H", "user_name": "h@example.com", "gaia_name": "H",
                        "edge_sync_enabled": true
                    }
                }
            }
        }),
    );
    make_profile(
        &edge_root,
        "EdgeSync",
        Some(b"bookmarks"),
        Some(json!({ "sync": { "bookmarks": true, "has_been_enabled": true } })),
    );
    make_profile(
        &edge_root,
        "EdgeLocalStateFallback",
        Some(b"bookmarks"),
        None,
    );
    make_profile(
        &edge_root,
        "EdgeBookmarksOff",
        Some(b"bookmarks"),
        Some(json!({ "sync": { "bookmarks": false, "has_been_enabled": true } })),
    );

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: Some(edge_root),
    });

    let synced = account(&discovery, "chrome:ChromeSync");
    assert!(synced.browser_sync);
    assert!(!synced.account_bookmarks);
    assert!(synced.sync_enabled);

    let account_tree = account(&discovery, "chrome:ChromeAccount");
    assert!(!account_tree.browser_sync);
    assert!(account_tree.account_bookmarks);
    assert!(account_tree.sync_enabled);

    let local = account(&discovery, "chrome:ChromeLocal");
    assert!(!local.browser_sync);
    assert!(!local.account_bookmarks);
    assert!(!local.sync_enabled);

    assert!(account(&discovery, "chrome:ChromeLegacy").browser_sync);
    assert!(!account(&discovery, "chrome:ChromeBookmarksOff").browser_sync);
    assert!(!account(&discovery, "chrome:ChromeBookmarksOff").sync_enabled);

    assert!(account(&discovery, "edge:EdgeSync").browser_sync);
    assert!(account(&discovery, "edge:EdgeLocalStateFallback").browser_sync);
    assert!(!account(&discovery, "edge:EdgeBookmarksOff").browser_sync);
}

#[test]
fn modern_chrome_sync_and_encrypted_account_bookmarks_detected() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Butter": { "name": "Butter", "user_name": "butter@example.com" },
                    "KeepAll": { "name": "KeepAll", "user_name": "all@example.com" },
                    "EncOnly": { "name": "EncOnly", "user_name": "enc@example.com" }
                }
            }
        }),
    );
    // Chrome 128+ per-account selected types override legacy sync.bookmarks = false.
    make_profile(
        &chrome_root,
        "Butter",
        Some(b"bookmarks"),
        Some(json!({
            "sync": {
                "bookmarks": false,
                "selected_types_per_account": {
                    "gaia-hash-1": { "bookmarks": true }
                }
            }
        })),
    );
    make_profile(
        &chrome_root,
        "KeepAll",
        Some(b"bookmarks"),
        Some(json!({
            "sync": { "keep_everything_synced": true }
        })),
    );
    make_profile(&chrome_root, "EncOnly", Some(b"bookmarks"), None);
    fs::write(
        chrome_root
            .join("EncOnly")
            .join("EncryptedAccountBookmarks2"),
        b"encrypted",
    )
    .unwrap();

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert!(account(&discovery, "chrome:Butter").browser_sync);
    assert!(account(&discovery, "chrome:Butter").sync_enabled);
    assert!(account(&discovery, "chrome:KeepAll").browser_sync);
    assert!(account(&discovery, "chrome:KeepAll").sync_enabled);
    assert!(account(&discovery, "chrome:EncOnly").sync_enabled);
}

#[test]
fn avatar_loader_rejects_oversize_and_linked_files() {
    let tmp = TempDir::new().unwrap();
    let chrome_root = make_root(tmp.path(), "Chrome");
    write_local_state(
        &chrome_root,
        &json!({
            "profile": {
                "info_cache": {
                    "Default": {
                        "name": "A", "user_name": "a@example.com", "gaia_name": "A",
                        "gaia_picture_file_name": "huge.png"
                    },
                    "Profile 1": {
                        "name": "B", "user_name": "b@example.com", "gaia_name": "B",
                        "gaia_picture_file_name": "linked.png"
                    }
                }
            }
        }),
    );
    make_profile(&chrome_root, "Default", None, None);
    make_profile(&chrome_root, "Profile 1", None, None);

    let huge = fs::File::create(chrome_root.join("Default").join("huge.png")).unwrap();
    huge.set_len(2 * 1024 * 1024 + 1).unwrap();

    #[cfg(unix)]
    {
        let real = chrome_root.join("Profile 1").join("real.png");
        fs::write(&real, TINY_PNG).unwrap();
        std::os::unix::fs::symlink(&real, chrome_root.join("Profile 1").join("linked.png"))
            .unwrap();
    }

    let discovery = discover_accounts(&BrowserRoots {
        chrome: Some(chrome_root),
        edge: None,
    });
    assert!(account(&discovery, "chrome:Default").avatar.is_none());
    #[cfg(unix)]
    assert!(account(&discovery, "chrome:Profile 1").avatar.is_none());
}
