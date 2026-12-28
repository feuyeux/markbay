//! Runtime side of MarkBay's loopback browser-sync bridge.
//!
//! The core crate owns the WebSocket server and bookmark-tree conversion. This
//! module keeps the app-wide bridge alive, turns the current account list into
//! matching hints, and waits for the browser's apply acknowledgement during a
//! save.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use markbay_core::guard::{self, BrowserRunning};
use markbay_core::live_bridge::{
    file_semantic_digest, merge_live_into_file, AccountHint, BookmarkScope, BridgeEvent,
    LiveBridge, ScopeSnapshots,
};
use markbay_core::model::{BookmarksFile, Browser};
use markbay_core::service::{self, SaveTarget, WorkspaceSnapshot};

use crate::state::AppState;

struct Runtime {
    bridge: LiveBridge,
    rx: Receiver<BridgeEvent>,
    completed: HashMap<(String, u64), Result<ScopeSnapshots, String>>,
    remote_updates: HashMap<String, ScopeSnapshots>,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();
static START_ERROR: OnceLock<String> = OnceLock::new();
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
static DISK_SYNC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LAST_BACKUPS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
static PROFILE_DIRS: OnceLock<Mutex<HashMap<Browser, Vec<std::path::PathBuf>>>> = OnceLock::new();
const AUTO_BACKUP_COOLDOWN: Duration = Duration::from_secs(60);

fn record_profile_dirs(hints: &[AccountHint]) {
    let map = PROFILE_DIRS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        guard.clear();
        for hint in hints {
            let dirs = guard.entry(hint.browser).or_default();
            if !dirs.contains(&hint.profile_dir) {
                dirs.push(hint.profile_dir.clone());
            }
        }
    }
}

fn profile_dirs_for(browser: Browser) -> Vec<std::path::PathBuf> {
    PROFILE_DIRS
        .get()
        .and_then(|map| map.lock().ok())
        .and_then(|guard| guard.get(&browser).cloned())
        .unwrap_or_default()
}

fn donor_dirs_preferring(browser: Browser) -> Vec<std::path::PathBuf> {
    let mut donors = profile_dirs_for(browser);
    for other in Browser::ALL {
        if other != browser {
            donors.extend(profile_dirs_for(other));
        }
    }
    donors
}

fn runtime_cell() -> &'static Mutex<Option<Runtime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

/// Start the bridge once for this app process. A failure leaves the ordinary
/// local-file save path working and is kept for the sync modal to display.
pub fn start(snapshot: &WorkspaceSnapshot) -> Result<(), String> {
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        let err = "实时同步服务锁异常".to_string();
        let _ = START_ERROR.set(err.clone());
        return Err(err);
    };
    if cell.is_some() {
        return Ok(());
    }
    let hints = hints_from_snapshot(snapshot);
    record_profile_dirs(&hints);
    // If a browser is currently closed and MarkBay-Bridge is installed in any
    // Chrome or Edge profile, silently install it into all profiles of that browser.
    let running = guard::browser_running();
    for browser in Browser::ALL {
        if !running.is_running(browser) {
            let targets = profile_dirs_for(browser);
            if !targets.is_empty() {
                let donors = donor_dirs_preferring(browser);
                let _ =
                    markbay_core::live_bridge::propagate_extension_to_profiles(&donors, &targets);
            }
        }
    }
    match LiveBridge::start(&snapshot.data_dir, hints) {
        Ok((bridge, rx)) => {
            *cell = Some(Runtime {
                bridge,
                rx,
                completed: HashMap::new(),
                remote_updates: HashMap::new(),
            });
            Ok(())
        }
        Err(err) => {
            let _ = START_ERROR.set(err.clone());
            Err(err)
        }
    }
}

pub fn start_error() -> Option<String> {
    START_ERROR.get().cloned()
}

pub fn connected_accounts() -> HashSet<String> {
    let cell = runtime_cell();
    let Ok(cell) = cell.lock() else {
        return HashSet::new();
    };
    cell.as_ref()
        .map(|runtime| runtime.bridge.connected_accounts())
        .unwrap_or_default()
}

pub fn is_connected(account_id: &str) -> bool {
    let cell = runtime_cell();
    let Ok(cell) = cell.lock() else {
        return false;
    };
    cell.as_ref()
        .is_some_and(|runtime| runtime.bridge.is_connected(account_id))
}

pub fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

pub fn push_tree(
    account_id: &str,
    scope: BookmarkScope,
    revision: u64,
    file: &BookmarksFile,
) -> Result<(), String> {
    let cell = runtime_cell();
    let cell = cell.lock().map_err(|_| "实时同步服务锁异常".to_string())?;
    let runtime = cell
        .as_ref()
        .ok_or_else(|| "实时同步服务尚未启动，请重启 MarkBay。".to_string())?;
    runtime.bridge.push_tree(account_id, scope, revision, file)
}

/// Wait until the extension confirms that `revision` was applied (successfully
/// or not) to the bound browser profile. Other events are retained for the
/// periodic UI poll.
pub fn wait_applied(
    account_id: &str,
    revision: u64,
    timeout: Duration,
) -> Result<ScopeSnapshots, String> {
    let deadline = Instant::now() + timeout;
    let key = (account_id.to_string(), revision);
    loop {
        {
            let cell = runtime_cell();
            let Ok(mut cell) = cell.lock() else {
                return Err("实时同步服务锁异常".to_string());
            };
            let Some(runtime) = cell.as_mut() else {
                return Err("实时同步服务尚未启动，请重启 MarkBay。".to_string());
            };
            pump(runtime);
            if let Some(result) = runtime.completed.remove(&key) {
                return result;
            }
            if !runtime.bridge.is_connected(account_id) {
                return Err("实时同步连接已断开，保存尚未完成；请重新连接后再试。".to_string());
            }
        }
        if Instant::now() >= deadline {
            let cell = runtime_cell();
            if let Ok(mut cell) = cell.lock() {
                if let Some(runtime) = cell.as_mut() {
                    runtime.completed.remove(&key);
                }
            }
            return Err("等待浏览器实时同步响应超时；请在扩展弹窗中确认已连接后重试。".to_string());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Update the bridge's account hints (so newly connected profiles bind) and
/// consume any completion events produced while the UI was rendering.
pub fn refresh_accounts(hints: Vec<AccountHint>) {
    record_profile_dirs(&hints);
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        return;
    };
    let Some(runtime) = cell.as_mut() else {
        return;
    };
    let events = runtime.bridge.update_accounts(hints);
    for event in events {
        record_event(runtime, event);
    }
    pump(runtime);
}

pub fn poll_idle() {
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        return;
    };
    if let Some(runtime) = cell.as_mut() {
        pump(runtime);
    }
}

pub fn drain_remote_updates() -> Vec<(String, ScopeSnapshots)> {
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        return Vec::new();
    };
    let Some(runtime) = cell.as_mut() else {
        return Vec::new();
    };
    pump(runtime);
    runtime.remote_updates.drain().collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackupPolicy {
    Throttled,
    Always,
}

fn maybe_backup_before_live_apply(
    account_id: &str,
    bookmarks_path: &Path,
    data_dir: &Path,
    backup_policy: BackupPolicy,
) -> Result<bool, String> {
    if !bookmarks_path.exists() {
        return Ok(false);
    }
    let map = LAST_BACKUPS.get_or_init(|| Mutex::new(HashMap::new()));
    let should_backup = match backup_policy {
        BackupPolicy::Always => true,
        BackupPolicy::Throttled => map
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .get(account_id)
                    .map(|last| last.elapsed() >= AUTO_BACKUP_COOLDOWN)
            })
            .unwrap_or(true),
    };
    if !should_backup {
        return Ok(false);
    }
    markbay_core::fsutil::backup_bookmarks(bookmarks_path, &data_dir.join("backups"))
        .map_err(|err| format!("创建同步前备份失败，未写入浏览器：{err}"))?;
    if let Ok(mut guard) = map.lock() {
        guard.insert(account_id.to_string(), Instant::now());
    }
    Ok(true)
}

pub struct LiveApplyResult {
    pub file: BookmarksFile,
    pub baseline_sha256: Option<String>,
    pub backed_up: bool,
}

pub struct BatchApplyOutcome {
    pub account_id: String,
    pub edit_seq: u64,
    pub result: Result<LiveApplyResult, String>,
}

/// Apply a batch of `SyncRequest`s cleanly without lock contention or repeated
/// browser restarts:
/// - Connected accounts are pipelined through `MarkBay-Bridge` in parallel.
/// - Disconnected accounts are grouped by browser so each browser is quit once,
///   all its target profiles are written in one `service::save_targets` pass,
///   `MarkBay-Bridge` is propagated to all profiles of that browser, and the
///   browser is relaunched once afterwards.
pub fn apply_batch_blocking(
    data_dir: &Path,
    requests: Vec<crate::state::SyncRequest>,
) -> Vec<BatchApplyOutcome> {
    let mut bridge_reqs: Vec<crate::state::SyncRequest> = Vec::new();
    let mut disk_by_browser: HashMap<Browser, Vec<crate::state::SyncRequest>> = HashMap::new();

    for req in requests {
        if is_connected(&req.account_id) {
            bridge_reqs.push(req);
        } else {
            disk_by_browser.entry(req.browser).or_default().push(req);
        }
    }

    let mut outcomes = apply_bridge_batch(data_dir, &bridge_reqs);

    if disk_by_browser.is_empty() {
        return outcomes;
    }

    let disk_lock = DISK_SYNC_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_disk_guard) = disk_lock.lock() else {
        for (_, reqs) in disk_by_browser {
            for req in reqs {
                outcomes.push(BatchApplyOutcome {
                    account_id: req.account_id,
                    edit_seq: req.edit_seq,
                    result: Err("同步锁异常，请重试。".to_string()),
                });
            }
        }
        return outcomes;
    };

    for (browser, reqs) in disk_by_browser {
        outcomes.extend(apply_disk_browser_batch(browser, reqs, data_dir));
    }

    outcomes
}

/// Pipeline `push_tree` across all connected requests first so multiple open
/// browser profiles apply their bookmarks concurrently, then collect their acks.
fn apply_bridge_batch(
    data_dir: &Path,
    reqs: &[crate::state::SyncRequest],
) -> Vec<BatchApplyOutcome> {
    if reqs.is_empty() {
        return Vec::new();
    }
    let mut outcomes: Vec<BatchApplyOutcome> = Vec::with_capacity(reqs.len());
    let mut in_flight: Vec<(&crate::state::SyncRequest, u64, bool)> =
        Vec::with_capacity(reqs.len());

    for req in reqs {
        match maybe_backup_before_live_apply(
            &req.account_id,
            &req.bookmarks_path,
            data_dir,
            req.backup_policy,
        ) {
            Ok(backed_up) => {
                let revision = next_revision();
                match push_tree(&req.account_id, req.scope, revision, req.desired.as_ref()) {
                    Ok(()) => in_flight.push((req, revision, backed_up)),
                    Err(err) => outcomes.push(BatchApplyOutcome {
                        account_id: req.account_id.clone(),
                        edit_seq: req.edit_seq,
                        result: Err(err),
                    }),
                }
            }
            Err(err) => outcomes.push(BatchApplyOutcome {
                account_id: req.account_id.clone(),
                edit_seq: req.edit_seq,
                result: Err(err),
            }),
        }
    }

    for (req, revision, backed_up) in in_flight {
        let result = finish_bridge_applied(req, revision).map(|mut res| {
            res.backed_up = backed_up;
            res
        });
        outcomes.push(BatchApplyOutcome {
            account_id: req.account_id.clone(),
            edit_seq: req.edit_seq,
            result,
        });
    }
    outcomes
}

fn finish_bridge_applied(
    req: &crate::state::SyncRequest,
    revision: u64,
) -> Result<LiveApplyResult, String> {
    let snapshots = wait_applied(&req.account_id, revision, Duration::from_secs(30))?;
    let live_roots = snapshots.select(req.scope).ok_or_else(|| {
        "浏览器已返回同步结果，但没有对应的书签目录；请重新扫描账号。".to_string()
    })?;
    let merged = merge_live_into_file(
        req.base_file.as_deref(),
        Some(req.desired.as_ref()),
        live_roots,
    );
    merged
        .validate()
        .map_err(|err| format!("浏览器已应用更改，但本地状态校验失败：{err}"))?;
    Ok(LiveApplyResult {
        file: merged,
        baseline_sha256: req.baseline_sha256.clone(),
        backed_up: false,
    })
}

fn apply_disk_browser_batch(
    browser: Browser,
    reqs: Vec<crate::state::SyncRequest>,
    data_dir: &Path,
) -> Vec<BatchApplyOutcome> {
    let was_running = guard::browser_running().is_running(browser);
    let exe_hint = if was_running {
        let hint = guard::capture_browser_exe(browser);
        if let Err(err) = guard::quit_browser(browser) {
            return reqs
                .into_iter()
                .map(|req| BatchApplyOutcome {
                    account_id: req.account_id,
                    edit_seq: req.edit_seq,
                    result: Err(err.clone()),
                })
                .collect();
        }
        hint
    } else {
        None
    };

    let targets: Vec<SaveTarget> = reqs
        .iter()
        .map(|req| SaveTarget {
            account_id: req.account_id.clone(),
            browser: req.browser,
            bookmarks_path: req.bookmarks_path.clone(),
            baseline_sha256: req.baseline_sha256.clone(),
            base_file: req.base_file.clone(),
            file: Arc::clone(&req.desired),
        })
        .collect();
    let save_outcomes = service::save_targets(&targets, BrowserRunning::default(), data_dir);

    let profile_targets = profile_dirs_for(browser);
    if !profile_targets.is_empty() {
        let donors = donor_dirs_preferring(browser);
        let _ =
            markbay_core::live_bridge::propagate_extension_to_profiles(&donors, &profile_targets);
    }

    if was_running {
        let _ = guard::launch_browser(browser, exe_hint.as_deref());
    }

    let mut bridge_replayed = if was_running {
        replay_newly_connected_profiles(&reqs, data_dir)
    } else {
        HashMap::new()
    };

    reqs.into_iter()
        .zip(save_outcomes)
        .map(|(req, save_out)| {
            let result = if let Some(applied) = bridge_replayed.remove(&req.account_id) {
                Ok(applied)
            } else if save_out.ok {
                Ok(LiveApplyResult {
                    file: save_out
                        .saved_file
                        .unwrap_or_else(|| (*req.desired).clone()),
                    baseline_sha256: save_out.new_baseline_sha256,
                    backed_up: save_out.backup_path.is_some(),
                })
            } else {
                Err(save_out
                    .error
                    .unwrap_or_else(|| "写入浏览器书签失败，请重试。".to_string()))
            };
            BatchApplyOutcome {
                account_id: req.account_id,
                edit_seq: req.edit_seq,
                result,
            }
        })
        .collect()
}

/// Wait briefly after browser relaunch for any open target profiles to connect
/// over `MarkBay-Bridge` and replay the desired tree via `chrome.bookmarks` so
/// Cloud Sync records deletions permanently. Exits early once connections settle
/// instead of always blocking for the full timeout on closed profiles.
fn replay_newly_connected_profiles(
    reqs: &[crate::state::SyncRequest],
    data_dir: &Path,
) -> HashMap<String, LiveApplyResult> {
    let mut replayed: HashMap<String, LiveApplyResult> = HashMap::new();
    let hard_deadline = Instant::now() + Duration::from_secs(5);
    let mut settle_deadline = hard_deadline;
    let mut pending_ids: HashSet<String> = reqs.iter().map(|r| r.account_id.clone()).collect();

    while !pending_ids.is_empty() {
        let now = Instant::now();
        if now >= hard_deadline || now >= settle_deadline {
            break;
        }
        poll_idle();
        let ready: Vec<&crate::state::SyncRequest> = reqs
            .iter()
            .filter(|r| pending_ids.contains(&r.account_id) && is_connected(&r.account_id))
            .collect();
        if !ready.is_empty() {
            let owned: Vec<crate::state::SyncRequest> = ready.into_iter().cloned().collect();
            for req in &owned {
                pending_ids.remove(&req.account_id);
            }
            for outcome in apply_bridge_batch(data_dir, &owned) {
                if let Ok(applied) = outcome.result {
                    replayed.insert(outcome.account_id, applied);
                }
            }
            settle_deadline = (Instant::now() + Duration::from_millis(1500)).min(hard_deadline);
        } else {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    replayed
}

fn record_event(runtime: &mut Runtime, event: BridgeEvent) {
    match event {
        BridgeEvent::TreeApplied {
            account_id,
            revision,
            result,
        } => {
            runtime.completed.insert((account_id, revision), result);
        }
        BridgeEvent::Connected {
            account_id, scopes, ..
        }
        | BridgeEvent::RemoteTreeChanged { account_id, scopes } => {
            runtime.remote_updates.insert(account_id, scopes);
        }
        BridgeEvent::Disconnected { account_id } => {
            runtime.remote_updates.remove(&account_id);
        }
    }
}

fn pump(runtime: &mut Runtime) {
    loop {
        match runtime.rx.try_recv() {
            Ok(event) => record_event(runtime, event),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => break,
        }
    }
}

fn hint_for(
    account_id: String,
    browser: markbay_core::model::Browser,
    profile_dir: std::path::PathBuf,
    preferred_scope: BookmarkScope,
    semantic_digest: Option<String>,
) -> AccountHint {
    AccountHint {
        account_id,
        browser,
        profile_dir,
        preferred_scope,
        semantic_digest,
    }
}

pub fn hints_from_snapshot(snapshot: &WorkspaceSnapshot) -> Vec<AccountHint> {
    snapshot
        .accounts
        .iter()
        .map(|account| {
            hint_for(
                account.info.id.clone(),
                account.info.browser,
                account.info.profile_dir.clone(),
                if account.info.account_bookmarks {
                    BookmarkScope::Account
                } else {
                    BookmarkScope::Local
                },
                account.file.as_deref().map(file_semantic_digest),
            )
        })
        .collect()
}

pub fn hints_from_state(state: &AppState) -> Vec<AccountHint> {
    state
        .accounts
        .iter()
        .map(|account| {
            hint_for(
                account.id().to_string(),
                account.loaded.info.browser,
                account.loaded.info.profile_dir.clone(),
                if account.loaded.info.account_bookmarks {
                    BookmarkScope::Account
                } else {
                    BookmarkScope::Local
                },
                account.loaded.file.as_deref().map(file_semantic_digest),
            )
        })
        .collect()
}

pub fn scope_for(account: &crate::state::AccountState) -> BookmarkScope {
    if account.loaded.info.account_bookmarks {
        BookmarkScope::Account
    } else {
        BookmarkScope::Local
    }
}
