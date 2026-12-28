//! Cross-platform browser process guard.
//!
//! MarkBay must never write a Chromium `Bookmarks` / `AccountBookmarks` file
//! while the owning browser session is still running (Chromium keeps the
//! bookmarks model in memory and would overwrite external changes). Passive
//! detection (`browser_running`) is read-only and never terminates a process.
//!
//! The user may explicitly click "退出 Chrome / Edge" (`quit_browser`) to close
//! a browser before saving. That function first asks main browser processes to
//! close gracefully (WM_CLOSE on Windows / SIGTERM elsewhere), then terminates
//! remaining non-WebView background processes of that browser so no startup
//! daemon can overwrite the file afterwards.
//!
//! ## Process matching and "running"
//!
//! Chromium keeps several processes alive for one browser session. Helper,
//! renderer, GPU, background/startup-boost and crashpad-handler processes are
//! all matched by `process_matches` / `collect_browser_pids` (and cleaned up by
//! `quit_browser`):
//!
//! * Windows: `chrome.exe`, `msedge.exe` (renderers/GPU/background processes
//!   also run under these names).
//! * macOS: `Google Chrome`, `Google Chrome Helper*` (Renderer/GPU/…),
//!   `Google Chrome Crashpad*`; `Microsoft Edge`, `Microsoft Edge Helper*`,
//!   `Microsoft Edge Crashpad*`; plus the `chrome_crashpad_handler` /
//!   `msedge_crashpad_handler` helpers.
//! * Linux: `chrome`, `chrome_crashpad_handler`, `msedge`,
//!   `msedge_crashpad_handler` (truncated 15-char process names such as
//!   `chrome_crashpad` / `msedge_crashpad` are covered too).
//!
//! What the status bar and save guard actually treat as "running" is a live
//! **browser session** (a main browser process), not leftover helpers:
//! `--type=…` child processes, crashpad handlers, `--embedded-browser-edgeview`
//! hosts (and their subtrees) and `--no-startup-window` startup-boost daemons
//! (Edge runs these with no visible window after startup boost / preloading) do
//! NOT count as "running". When a browser process' command line cannot be read,
//! its process name is used conservatively (non-helper `chrome` / `msedge` main
//! image counts as running).
//!
//! The executable path is checked as well as the process name (by basename),
//! so detection still works when the visible name is truncated or generic.
//!
//! ## Deliberately NOT matched
//!
//! * `msedgewebview2.exe` / Microsoft Edge WebView processes — WebView2 is a
//!   separate runtime embedded in other applications and does not own Edge's
//!   user-data root. Matching it would block Edge saves whenever an app embeds
//!   a web view.
//! * Edge's `msedge.exe --embedded-browser-edgeview=1` host (Windows Widgets /
//!   embedded Edge WebView surfaces). It is an `msedge.exe` process but is not
//!   the Edge browser and does not own the managed Edge profile. Windows 11
//!   can keep this host alive independently of Edge; treating it as the browser
//!   would block every Edge save on such a machine (observed in real-browser testing). Its
//!   helper children (GPU/network/renderer/crashpad) are ignored as a subtree
//!   of the embedded host, not by name alone.
//! * `msedge_proxy.exe`, `msedge_pwa_launcher.exe`, updaters and installers:
//!   launcher/update helpers can outlive the browser; the real browser
//!   (`msedge.exe` / helper processes) is what holds the profile.
//! * Chromium, Chrome Beta/Dev/Canary, Edge Beta/Dev/Canary and Electron
//!   shells: they use different user-data roots/binaries and do not lock the
//!   stable Chrome/Edge profile MarkBay manages. A real browser always runs
//!   its main process under one of the names above.
//!
//! `process_matches` is pure and host-independent; it accepts Windows, macOS
//! and Linux names/paths on any host so the matrices can be unit-tested.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::model::Browser;

/// Snapshot of which managed browsers currently have processes running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BrowserRunning {
    pub chrome: bool,
    pub edge: bool,
}

impl BrowserRunning {
    pub fn is_running(&self, browser: Browser) -> bool {
        match browser {
            Browser::Chrome => self.chrome,
            Browser::Edge => self.edge,
        }
    }

    /// True when either browser is running.
    pub fn any(&self) -> bool {
        self.chrome || self.edge
    }
}

/// Snapshot the running Chrome / Edge processes of the current machine.
///
/// Any error from the OS process listing returns `None`; callers must treat
/// `None` conservatively (fail closed) rather than assuming browsers are exited.
fn refresh_system() -> Option<System> {
    let mut system = System::new().ok()?;
    // `System::refresh_processes` does NOT populate command lines in sysinfo
    // 0.40. Request them explicitly: session detection and the Edge
    // embedded-WebView host exclusion depend on command-line flags.
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );
    Some(system)
}

/// PIDs belonging to Edge's embedded-WebView hosts (`--embedded-browser-edgeview`)
/// and their whole child subtrees. These are not the browser and must neither
/// trip the running guard nor be killed by `quit_browser`.
fn ignored_webview_pids(system: &System) -> HashSet<Pid> {
    let mut ignored: HashSet<Pid> = system
        .processes()
        .iter()
        .filter(|(_, process)| is_embedded_webview_host(process.cmd()))
        .map(|(pid, _)| *pid)
        .collect();
    if !ignored.is_empty() {
        loop {
            let mut grew = false;
            for (pid, process) in system.processes() {
                if !ignored.contains(pid)
                    && process
                        .parent()
                        .is_some_and(|parent| ignored.contains(&parent))
                {
                    ignored.insert(*pid);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
    }
    ignored
}

fn process_matches_either(
    browser: Browser,
    name: &str,
    exe: Option<&Path>,
    cmdline: &[OsString],
) -> bool {
    let cmd_exe = cmdline.first().map(Path::new);
    process_matches(browser, name, exe)
        || cmd_exe.is_some_and(|cmd_exe| process_matches(browser, name, Some(cmd_exe)))
}

pub fn browser_running() -> BrowserRunning {
    let Some(system) = refresh_system() else {
        // Fail closed when the OS process list cannot be read, so MarkBay
        // refuses writes instead of risking corruption of an open browser.
        return BrowserRunning {
            chrome: true,
            edge: true,
        };
    };
    let ignored_pids = ignored_webview_pids(&system);

    let mut running = BrowserRunning::default();
    for (pid, process) in system.processes() {
        if ignored_pids.contains(pid) {
            continue;
        }
        let name = process.name().to_string_lossy();
        let exe = process.exe();
        let cmdline = process.cmd();

        for browser in Browser::ALL {
            if running.is_running(browser) {
                continue;
            }
            if is_browser_session_process(browser, &name, exe, cmdline) {
                match browser {
                    Browser::Chrome => running.chrome = true,
                    Browser::Edge => running.edge = true,
                }
            }
        }
        if running.chrome && running.edge {
            break;
        }
    }
    running
}

/// Whether a process is a live **main browser process** for `browser` (as
/// opposed to a renderer/GPU/utility child, crashpad helper, WebView host or
/// `--no-startup-window` background startup-boost daemon).
///
/// Pure and host-independent so it can be unit-tested on command lines directly.
pub fn is_browser_session_process(
    browser: Browser,
    process_name: &str,
    exe_path: Option<&Path>,
    cmdline: &[OsString],
) -> bool {
    if !process_matches_either(browser, process_name, exe_path, cmdline) {
        return false;
    }
    let name = normalize_process_name(process_name);
    if name.contains("crashpad") || name.contains("helper") {
        return false;
    }
    for arg in cmdline {
        let arg = arg.to_string_lossy().to_ascii_lowercase();
        let arg = arg.trim_matches('"');
        if arg.starts_with("--type=")
            || arg.starts_with("--embedded-browser-edgeview")
            || arg == "--no-startup-window"
        {
            return false;
        }
    }
    true
}

/// Collect all non-WebView PIDs belonging to `browser` (main process, children,
/// crashpad and background daemons) that keep its user-data root warm.
fn collect_browser_pids(system: &System, browser: Browser) -> Vec<Pid> {
    let ignored = ignored_webview_pids(system);
    system
        .processes()
        .iter()
        .filter(|(pid, process)| {
            !ignored.contains(pid)
                && process_matches_either(
                    browser,
                    &process.name().to_string_lossy(),
                    process.exe(),
                    process.cmd(),
                )
        })
        .map(|(pid, _)| *pid)
        .collect()
}

fn is_type_child(cmdline: &[OsString]) -> bool {
    cmdline.iter().any(|arg| {
        arg.to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("--type=")
    })
}

#[cfg(target_os = "windows")]
fn taskkill_program() -> std::path::PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = std::path::PathBuf::from(root)
            .join("System32")
            .join("taskkill.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    std::path::PathBuf::from("taskkill")
}

#[cfg(target_os = "windows")]
fn run_taskkill(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(taskkill_program())
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn process_still_belongs_to_browser(
    system: &System,
    ignored: &HashSet<Pid>,
    pid: Pid,
    browser: Browser,
) -> bool {
    if ignored.contains(&pid) {
        return false;
    }
    let Some(process) = system.process(pid) else {
        return false;
    };
    process_matches_either(
        browser,
        &process.name().to_string_lossy(),
        process.exe(),
        process.cmd(),
    )
}

fn request_graceful_quit(system: &System, browser: Browser, pids: &[Pid]) {
    let ignored = ignored_webview_pids(system);
    for pid in pids {
        if !process_still_belongs_to_browser(system, &ignored, *pid, browser) {
            continue;
        }
        let Some(process) = system.process(*pid) else {
            continue;
        };
        if is_type_child(process.cmd()) {
            continue;
        }
        #[cfg(target_os = "windows")]
        {
            let pid_str = pid.as_u32().to_string();
            // No /F: sends WM_CLOSE to the browser's top-level windows, so the
            // browser shuts down cleanly and records a normal session exit.
            let _ = run_taskkill(&["/PID", &pid_str]);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = process.kill_with(sysinfo::Signal::Term);
        }
    }
}

fn force_quit(system: &System, browser: Browser, pids: &[Pid]) {
    let ignored = ignored_webview_pids(system);
    for pid in pids {
        if !process_still_belongs_to_browser(system, &ignored, *pid, browser) {
            continue;
        }
        let Some(process) = system.process(*pid) else {
            continue;
        };
        #[cfg(target_os = "windows")]
        {
            let _ = process;
            let pid_str = pid.as_u32().to_string();
            // Avoid /T: collect_browser_pids already lists non-WebView browser
            // processes; killing whole child trees could terminate unrelated apps.
            let _ = run_taskkill(&["/PID", &pid_str, "/F"]);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = process.kill();
        }
    }
}

fn wait_until_gone(browser: Browser, timeout: Duration) -> Result<Vec<Pid>, String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(system) = refresh_system() {
            let remaining = collect_browser_pids(&system, browser);
            if remaining.is_empty() || Instant::now() >= deadline {
                return Ok(remaining);
            }
        } else if Instant::now() >= deadline {
            return Err("无法读取系统进程列表，无法确认浏览器是否已退出。".to_string());
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Ask the OS to close a browser and make sure no background processes of that
/// browser remain to overwrite its bookmarks file.
///
/// Only ever runs on explicit user click (the "退出 Chrome / Edge" button). First
/// sends a normal close (WM_CLOSE on Windows / SIGTERM elsewhere) to main browser
/// processes, then terminates any lingering background daemons (such as Edge's
/// `--no-startup-window` startup-boost process). WebView2 and embedded WebView
/// hosts are never touched.
pub fn quit_browser(browser: Browser) -> Result<String, String> {
    let initial = match refresh_system() {
        Some(system) => collect_browser_pids(&system, browser),
        None => return Err("无法读取系统进程列表，请重试。".to_string()),
    };
    if initial.is_empty() {
        return Ok(format!("{} 当前没有在运行。", browser.label()));
    }

    if let Some(system) = refresh_system() {
        request_graceful_quit(&system, browser, &initial);
    }
    let mut remaining = wait_until_gone(browser, Duration::from_secs(4))?;
    if !remaining.is_empty() {
        if let Some(system) = refresh_system() {
            force_quit(&system, browser, &remaining);
        }
        remaining = wait_until_gone(browser, Duration::from_secs(3))?;
    }

    if remaining.is_empty() {
        Ok(format!(
            "{} 已完全退出，现在可以保存书签了。",
            browser.label()
        ))
    } else {
        Err(format!(
            "已请求退出 {}，但仍有 {} 个进程未退出（PID {:?}）。请再次点击退出或手动结束后台任务。",
            browser.label(),
            remaining.len(),
            remaining.iter().map(|p| p.as_u32()).collect::<Vec<_>>()
        ))
    }
}

/// Capture the executable path of a currently running main browser process so
/// `launch_browser` can reopen the exact same installation after saving.
pub fn capture_browser_exe(browser: Browser) -> Option<std::path::PathBuf> {
    let system = refresh_system()?;
    let ignored = ignored_webview_pids(&system);
    for (pid, process) in system.processes() {
        if ignored.contains(pid) {
            continue;
        }
        let name = process.name().to_string_lossy();
        let exe = process.exe();
        let cmdline = process.cmd();
        if is_browser_session_process(browser, &name, exe, cmdline) {
            if let Some(path) = exe {
                if path.is_file() {
                    return Some(path.to_path_buf());
                }
            }
        }
    }
    None
}

/// Relaunch `browser` in the background so updated bookmarks are immediately visible.
pub fn launch_browser(browser: Browser, exe_hint: Option<&Path>) -> Result<(), String> {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    {
        let app_name = match browser {
            Browser::Chrome => "Google Chrome",
            Browser::Edge => "Microsoft Edge",
        };
        if Command::new("open")
            .args(["-a", app_name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let candidates: Vec<std::path::PathBuf> = exe_hint
            .map(Path::to_path_buf)
            .into_iter()
            .chain(windows_browser_candidates(browser))
            .collect();
        for path in candidates {
            if path.is_file()
                && Command::new(&path)
                    .creation_flags(DETACHED_PROCESS)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .is_ok()
            {
                return Ok(());
            }
        }
        return Err(format!("无法自动重新打开 {}。", browser.label()));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut candidates: Vec<std::path::PathBuf> =
            exe_hint.map(Path::to_path_buf).into_iter().collect();
        match browser {
            Browser::Chrome => {
                candidates.push(std::path::PathBuf::from("google-chrome"));
                candidates.push(std::path::PathBuf::from("google-chrome-stable"));
            }
            Browser::Edge => {
                candidates.push(std::path::PathBuf::from("microsoft-edge"));
                candidates.push(std::path::PathBuf::from("microsoft-edge-stable"));
            }
        }
        for path in candidates {
            if Command::new(&path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(format!("无法自动重新打开 {}。", browser.label()))
    }
}

#[cfg(target_os = "windows")]
fn windows_browser_candidates(browser: Browser) -> Vec<std::path::PathBuf> {
    let rel = match browser {
        Browser::Chrome => r"Google\Chrome\Application\chrome.exe",
        Browser::Edge => r"Microsoft\Edge\Application\msedge.exe",
    };
    ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| std::path::PathBuf::from(root).join(rel))
        .collect()
}

/// True for Edge's embedded WebView host (`msedge.exe --embedded-browser-edgeview=1`),
/// used by Windows Widgets / Edge surfaces. This is not the Edge browser and
/// must not make the Edge guard report "running".
pub fn is_embedded_webview_host(cmdline: &[std::ffi::OsString]) -> bool {
    cmdline.iter().any(|arg| {
        arg.to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("--embedded-browser-edgeview")
    })
}

/// Pure matcher: does one process belong to `browser`?
///
/// `process_name` is the OS process name (a basename or, defensively, a full
/// path); `exe_path` is the executable path when available. Both are reduced to
/// their final path component (either `/` or `\` separated) and compared
/// case-insensitively against the patterns documented at module level. Either
/// signal is sufficient.
pub fn process_matches(browser: Browser, process_name: &str, exe_path: Option<&Path>) -> bool {
    let name = normalize_process_name(process_name);
    let exe_name = exe_path
        .map(|path| normalize_process_name(&path.to_string_lossy()))
        .unwrap_or_default();

    // Never classify WebView2 (or an Edge WebView helper) as the browser, even
    // if a caller passes a misleading process name alongside its path.
    if is_webview2_process(&name) || is_webview2_process(&exe_name) {
        return false;
    }

    match browser {
        Browser::Chrome => chrome_process_name(&name) || chrome_process_name(&exe_name),
        Browser::Edge => edge_process_name(&name) || edge_process_name(&exe_name),
    }
}

/// Lowercase basename of a process name/path, handling both `/` and `\`
/// separators regardless of the host OS (useful for cross-platform tests).
fn normalize_process_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    base.trim().trim_matches('"').to_ascii_lowercase()
}

fn chrome_process_name(name: &str) -> bool {
    // Windows (`chrome.exe`), Linux (`chrome`), crashpad handler on Linux/macOS
    // (plus a `.exe` variant defensively).
    // `chrome_crashpad` is the 15-character truncated Linux process name.
    if matches!(
        name,
        "chrome"
            | "chrome.exe"
            | "chrome_crashpad_handler"
            | "chrome_crashpad_handler.exe"
            | "chrome_crashpad"
    ) {
        return true;
    }
    // macOS app bundle: `Google Chrome`, `Google Chrome Helper (Renderer)`,
    // `Google Chrome Helper (GPU)`, `Google Chrome Crashpad Handler`, ...
    // `google chrome h` also catches a truncated `Google Chrome H...`.
    name == "google chrome"
        || name.starts_with("google chrome h")
        || name.starts_with("google chrome crashpad")
}

fn edge_process_name(name: &str) -> bool {
    // Windows (`msedge.exe`), Linux (`msedge`), crashpad handler on Linux/macOS
    // (plus a `.exe` variant defensively).
    // `msedge_crashpad` is the 15-character truncated Linux process name.
    if matches!(
        name,
        "msedge"
            | "msedge.exe"
            | "msedge_crashpad_handler"
            | "msedge_crashpad_handler.exe"
            | "msedge_crashpad"
    ) {
        return true;
    }
    // macOS app bundle: `Microsoft Edge`, `Microsoft Edge Helper (Renderer)`,
    // `Microsoft Edge Helper (GPU)`, `Microsoft Edge Crashpad Handler`, ...
    name == "microsoft edge"
        || name.starts_with("microsoft edge h")
        || name.starts_with("microsoft edge crashpad")
}

/// WebView2 runtimes are not the Edge browser. Covers `msedgewebview2.exe`,
/// `msedgewebview2`, and macOS/Windows helper names such as
/// `Microsoft Edge WebView Helper`.
fn is_webview2_process(name: &str) -> bool {
    name.contains("msedgewebview2") || name.contains("microsoft edge webview")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn startup_boost_and_child_processes_are_not_sessions() {
        assert!(!is_browser_session_process(
            Browser::Edge,
            "msedge.exe",
            Some(Path::new(
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
            )),
            &args(&[
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                "--no-startup-window"
            ]),
        ));
        assert!(!is_browser_session_process(
            Browser::Edge,
            "msedge.exe",
            None,
            &args(&["msedge.exe", "--type=renderer", "--lang=zh-CN"]),
        ));
        assert!(!is_browser_session_process(
            Browser::Edge,
            "msedge.exe",
            None,
            &args(&["msedge.exe", "--embedded-browser-edgeview=1"]),
        ));
        assert!(!is_browser_session_process(
            Browser::Edge,
            "msedgewebview2.exe",
            None,
            &args(&["msedgewebview2.exe"]),
        ));
        assert!(!is_browser_session_process(
            Browser::Chrome,
            "chrome.exe",
            None,
            &args(&["chrome.exe", "--type=gpu-process"]),
        ));
    }

    #[test]
    fn main_browser_process_is_a_session() {
        assert!(is_browser_session_process(
            Browser::Edge,
            "msedge.exe",
            Some(Path::new(
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
            )),
            &args(&["msedge.exe", "--profile-directory=Default"]),
        ));
        assert!(is_browser_session_process(
            Browser::Chrome,
            "chrome.exe",
            Some(Path::new(
                r"C:\Program Files\Google\Chrome\Application\chrome.exe"
            )),
            &args(&["chrome.exe"]),
        ));
        assert!(is_browser_session_process(
            Browser::Chrome,
            "Google Chrome",
            None,
            &args(&["Google Chrome"])
        ));
        assert!(!is_browser_session_process(
            Browser::Chrome,
            "Google Chrome Helper (Renderer)",
            None,
            &args(&["Google Chrome Helper (Renderer)"]),
        ));
    }
}
