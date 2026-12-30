//! Read-only browser bridge probing, direct profile launching, folder reveal,
//! and loopback setup-page rendering.
//!
//! All profile inspection is strictly read-only and never modifies browser
//! preferences or security-protected files.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::accounts::default_browser_roots;
use crate::guard::capture_browser_exe;
use crate::live_bridge::EXTENSION_ID;
use crate::model::Browser;

mod page;
pub use page::{render_setup_page, SetupPageModel};

const MAX_PREFS_BYTES: u64 = 16 * 1024 * 1024;

/// Local installation status of the companion bridge extension in one profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProfileExtensionState {
    /// Extension is not installed in this profile.
    #[default]
    NotInstalled,
    /// Extension is installed and enabled for this profile.
    Installed,
    /// Extension is installed, but currently disabled in browser extensions.
    Disabled,
    /// Extension is installed from a different folder than MarkBay's active bundle.
    PathMismatch,
}

/// Read-only snapshot of one profile's extension & developer-mode state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProfileBridgeProbe {
    pub extension: ProfileExtensionState,
    pub developer_mode: bool,
}

/// How to launch a specific browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode<'a> {
    /// Open or focus the profile window so an already-installed extension wakes up.
    WakeProfile,
    /// Open a local `http://127.0.0.1` setup helper tab inside the target profile.
    OpenUrl(&'a str),
}

/// Inspect `<profile_dir>` read-only to determine whether `MarkBay-Bridge` is
/// already installed, disabled, mismatched, or absent, and whether Chromium's
/// Developer Mode switch is already enabled.
pub fn probe_profile_bridge(
    profile_dir: &Path,
    expected_extension_dir: Option<&Path>,
) -> ProfileBridgeProbe {
    let secure = read_json_capped(&profile_dir.join("Secure Preferences"));
    let prefs = read_json_capped(&profile_dir.join("Preferences"));

    let developer_mode =
        pref_developer_mode(secure.as_ref()) || pref_developer_mode(prefs.as_ref());

    let mut saw_settings_map = false;
    for doc in [secure.as_ref(), prefs.as_ref()].into_iter().flatten() {
        if let Some(settings) = doc
            .pointer("/extensions/settings")
            .and_then(Value::as_object)
        {
            saw_settings_map = true;
            if let Some(entry) = settings.get(EXTENSION_ID).and_then(Value::as_object) {
                let state = classify_extension_entry(entry, expected_extension_dir);
                return ProfileBridgeProbe {
                    extension: state,
                    developer_mode,
                };
            }
        }
    }

    if saw_settings_map {
        return ProfileBridgeProbe {
            extension: ProfileExtensionState::NotInstalled,
            developer_mode,
        };
    }

    let extension = if profile_dir
        .join("Local Extension Settings")
        .join(EXTENSION_ID)
        .is_dir()
    {
        ProfileExtensionState::Installed
    } else {
        ProfileExtensionState::NotInstalled
    };
    ProfileBridgeProbe {
        extension,
        developer_mode,
    }
}

fn read_json_capped(path: &Path) -> Option<Value> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PREFS_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn pref_developer_mode(doc: Option<&Value>) -> bool {
    doc.and_then(|v| v.pointer("/extensions/ui/developer_mode"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn classify_extension_entry(
    entry: &serde_json::Map<String, Value>,
    expected_extension_dir: Option<&Path>,
) -> ProfileExtensionState {
    if let (Some(installed), Some(expected)) = (
        entry.get("path").and_then(Value::as_str),
        expected_extension_dir,
    ) {
        if !same_dir_path(Path::new(installed), expected) {
            return ProfileExtensionState::PathMismatch;
        }
    }
    if entry.get("state").and_then(Value::as_i64) == Some(0) {
        return ProfileExtensionState::Disabled;
    }
    ProfileExtensionState::Installed
}

fn same_dir_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Locate the installed browser binary, preferring any currently running instance.
pub fn find_browser_executable(browser: Browser) -> Option<PathBuf> {
    if let Some(running) = capture_browser_exe(browser) {
        return Some(running);
    }
    platform_browser_candidates(browser)
        .into_iter()
        .find(|p| p.is_file())
}

fn platform_browser_candidates(browser: Browser) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let rel = match browser {
            Browser::Chrome => "Google Chrome.app/Contents/MacOS/Google Chrome",
            Browser::Edge => "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        };
        let mut out = vec![PathBuf::from("/Applications").join(rel)];
        if let Some(home) = std::env::var_os("HOME") {
            out.push(PathBuf::from(home).join("Applications").join(rel));
        }
        out
    }
    #[cfg(target_os = "windows")]
    {
        let rel = match browser {
            Browser::Chrome => r"Google\Chrome\Application\chrome.exe",
            Browser::Edge => r"Microsoft\Edge\Application\msedge.exe",
        };
        ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(|root| PathBuf::from(root).join(rel))
            .collect()
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let names: &[&str] = match browser {
            Browser::Chrome => &["google-chrome", "google-chrome-stable"],
            Browser::Edge => &["microsoft-edge", "microsoft-edge-stable"],
        };
        let mut out = Vec::new();
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for name in names {
                    out.push(dir.join(name));
                }
            }
        }
        match browser {
            Browser::Chrome => out.push(PathBuf::from("/opt/google/chrome/chrome")),
            Browser::Edge => out.push(PathBuf::from("/opt/microsoft/msedge/msedge")),
        }
        out
    }
}

/// Build CLI arguments targeting an exact Chromium profile directory.
pub fn profile_launch_args(
    profile_dir: &Path,
    default_root: Option<&Path>,
    mode: LaunchMode<'_>,
) -> Option<Vec<OsString>> {
    let dir_name = profile_dir.file_name()?.to_str()?;
    if dir_name.is_empty() {
        return None;
    }
    let mut args = Vec::with_capacity(3);
    if let Some(parent) = profile_dir.parent() {
        let is_default = default_root.is_some_and(|root| same_dir_path(parent, root));
        if !is_default {
            let mut flag = OsString::from("--user-data-dir=");
            flag.push(parent.as_os_str());
            args.push(flag);
        }
    }
    args.push(OsString::from(format!("--profile-directory={dir_name}")));
    if let LaunchMode::OpenUrl(url) = mode {
        if !url.starts_with("http://127.0.0.1:") {
            return None;
        }
        args.push(OsString::from(url));
    }
    Some(args)
}

/// Launch or focus `browser` on the exact `profile_dir`, optionally opening a
/// loopback helper URL in that profile.
pub fn launch_browser_profile(
    browser: Browser,
    profile_dir: &Path,
    mode: LaunchMode<'_>,
) -> Result<(), String> {
    let roots = default_browser_roots();
    let args = profile_launch_args(profile_dir, roots.root_for(browser), mode)
        .ok_or_else(|| "无法识别目标浏览器配置目录。".to_string())?;

    if let Some(exe) = find_browser_executable(browser) {
        let mut cmd = Command::new(&exe);
        cmd.args(&args).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            cmd.creation_flags(DETACHED_PROCESS);
        }
        cmd.spawn()
            .map_err(|err| format!("无法打开 {}：{err}", browser.label()))?;
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        let app_name = match browser {
            Browser::Chrome => "Google Chrome",
            Browser::Edge => "Microsoft Edge",
        };
        let mut cmd = Command::new("/usr/bin/open");
        cmd.args(["-a", app_name, "--args"])
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn()
            .map_err(|err| format!("无法打开 {}：{err}", browser.label()))?;
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    Err(format!("未在本机找到 {} 可执行文件。", browser.label()))
}

/// Reveal `extension_dir` pre-selected in Finder / Explorer / file manager.
pub fn reveal_extension_folder(extension_dir: &Path) -> Result<(), String> {
    if !extension_dir.is_dir() {
        return Err("插件文件夹尚未就绪，请重启 MarkBay。".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg("-R")
            .arg(extension_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("无法在访达中打开插件文件夹：{err}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let mut arg = OsString::from("/select,");
        arg.push(extension_dir.as_os_str());
        Command::new("explorer.exe")
            .arg(arg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("无法在资源管理器中打开插件文件夹：{err}"))?;
        Ok(())
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let target = extension_dir.parent().unwrap_or(extension_dir);
        Command::new("xdg-open")
            .arg(target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("无法打开插件文件夹：{err}"))?;
        Ok(())
    }
}

/// Extract a percent-decoded query parameter from an HTTP request target.
pub fn query_param(target: &str, key: &str) -> Option<String> {
    let (_, query) = target.split_once('?')?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

/// Percent-encode a query value (RFC 3986 unreserved characters stay literal).
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            let hi = byte >> 4;
            let lo = byte & 0x0F;
            out.push(hex_digit(hi));
            out.push(hex_digit(lo));
        }
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        10..=15 => char::from(b'A' + (nibble - 10)),
        _ => '0',
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn probe_detects_installed_disabled_mismatch_and_dev_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let ext_dir = tmp.path().join("MarkBay-Bridge");
        fs::create_dir_all(&ext_dir).unwrap();
        let other_dir = tmp.path().join("Old-Bridge");
        fs::create_dir_all(&other_dir).unwrap();

        let p1 = tmp.path().join("Profile 1");
        fs::create_dir_all(&p1).unwrap();
        fs::write(
            p1.join("Secure Preferences"),
            json!({
                "extensions": {
                    "ui": { "developer_mode": true },
                    "settings": {
                        EXTENSION_ID: {
                            "state": 1,
                            "path": ext_dir.display().to_string()
                        }
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let probe1 = probe_profile_bridge(&p1, Some(&ext_dir));
        assert_eq!(probe1.extension, ProfileExtensionState::Installed);
        assert!(probe1.developer_mode);

        let p2 = tmp.path().join("Profile 2");
        fs::create_dir_all(&p2).unwrap();
        fs::write(
            p2.join("Preferences"),
            json!({
                "extensions": {
                    "ui": { "developer_mode": false },
                    "settings": {
                        EXTENSION_ID: { "state": 0 }
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let probe2 = probe_profile_bridge(&p2, Some(&ext_dir));
        assert_eq!(probe2.extension, ProfileExtensionState::Disabled);
        assert!(!probe2.developer_mode);

        let p3 = tmp.path().join("Profile 3");
        fs::create_dir_all(&p3).unwrap();
        fs::write(
            p3.join("Secure Preferences"),
            json!({
                "extensions": {
                    "settings": {
                        EXTENSION_ID: {
                            "state": 1,
                            "path": other_dir.display().to_string()
                        }
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            probe_profile_bridge(&p3, Some(&ext_dir)).extension,
            ProfileExtensionState::PathMismatch
        );

        let p4 = tmp.path().join("Profile 4");
        fs::create_dir_all(p4.join("Local Extension Settings").join(EXTENSION_ID)).unwrap();
        fs::write(
            p4.join("Secure Preferences"),
            json!({ "extensions": { "settings": {} } }).to_string(),
        )
        .unwrap();
        assert_eq!(
            probe_profile_bridge(&p4, Some(&ext_dir)).extension,
            ProfileExtensionState::NotInstalled
        );
    }

    #[test]
    fn launch_args_include_user_data_dir_only_for_non_default_root() {
        let default_root = Path::new("/Users/test/Library/Application Support/Google/Chrome");
        let default_profile = default_root.join("Profile 2");
        let args = profile_launch_args(
            &default_profile,
            Some(default_root),
            LaunchMode::OpenUrl("http://127.0.0.1:12345/setup?t=abc"),
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                OsString::from("--profile-directory=Profile 2"),
                OsString::from("http://127.0.0.1:12345/setup?t=abc"),
            ]
        );

        let custom_profile = Path::new("/tmp/custom-chrome/Default");
        let custom_args =
            profile_launch_args(custom_profile, Some(default_root), LaunchMode::WakeProfile)
                .unwrap();
        assert_eq!(
            custom_args,
            vec![
                OsString::from("--user-data-dir=/tmp/custom-chrome"),
                OsString::from("--profile-directory=Default"),
            ]
        );

        assert!(profile_launch_args(
            &default_profile,
            Some(default_root),
            LaunchMode::OpenUrl("https://evil.example/"),
        )
        .is_none());
    }

    #[test]
    fn query_roundtrip_and_setup_html_escape() {
        let encoded = percent_encode("chrome:Profile 1");
        assert_eq!(encoded, "chrome%3AProfile%201");
        let target = format!("/setup?t=tok123&a={encoded}&lang=zh");
        assert_eq!(query_param(&target, "t").as_deref(), Some("tok123"));
        assert_eq!(
            query_param(&target, "a").as_deref(),
            Some("chrome:Profile 1")
        );
        let html = render_setup_page(&SetupPageModel {
            account_id: "chrome:Profile 1",
            account_label: "<script>alert(1)</script>",
            browser: Browser::Chrome,
            extension_dir: Path::new("/tmp/MarkBay-Bridge"),
            setup_token: "tok123",
            lang: "zh",
            connected: false,
            outdated: false,
            probe: ProfileBridgeProbe::default(),
        });
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    }

    #[test]
    fn setup_page_stops_polling_when_connected() {
        let model = SetupPageModel {
            account_id: "chrome:Profile 1",
            account_label: "Work",
            browser: Browser::Chrome,
            extension_dir: Path::new("/tmp/MarkBay-Bridge"),
            setup_token: "tok123",
            lang: "en",
            connected: true,
            outdated: false,
            probe: ProfileBridgeProbe::default(),
        };
        let html = render_setup_page(&model);
        assert!(!html.contains("setInterval"));
        assert!(html.contains("clearTimeout(pollTimer)"));
        assert!(html.contains("pollingStopped"));
        assert!(html.contains("\"initialConnected\":true"));
        assert!(html.contains("\"initialOutdated\":false"));
        assert!(html.contains("if(st.connected){"));
        assert!(html.contains("stopPolling();"));
    }

    #[test]
    fn setup_page_keeps_polling_and_shows_reload_guidance_when_outdated() {
        let model = SetupPageModel {
            account_id: "chrome:Profile 1",
            account_label: "Work",
            browser: Browser::Chrome,
            extension_dir: Path::new("/tmp/MarkBay-Bridge"),
            setup_token: "tok123",
            lang: "en",
            connected: false,
            outdated: true,
            probe: ProfileBridgeProbe::default(),
        };
        let html = render_setup_page(&model);
        assert!(!html.contains("setInterval"));
        assert!(html.contains("\"initialOutdated\":true"));
        assert!(html.contains("outdated-panel"));
        assert!(html.contains("Sync plugin needs a reload"));
        assert!(html.contains("if(st.outdated){"));
        assert!(html.contains("schedulePoll();"));
    }
}
