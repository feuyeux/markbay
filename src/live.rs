//! Runtime side of MarkBay's loopback browser-sync bridge.
//!
//! The core crate owns the WebSocket server and bookmark-tree conversion. This
//! module keeps the app-wide bridge alive, turns the current account list into
//! matching hints, and waits for the browser's apply acknowledgement during a
//! save.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use markbay_core::bridge_setup::{
    launch_browser_profile, probe_profile_bridge, reveal_extension_folder, LaunchMode,
    ProfileBridgeProbe,
};
use markbay_core::guard;
use markbay_core::live_bridge::{
    merge_live_into_file, AccountHint, BookmarkScope, BridgeEvent, LiveBridge, ScopeSnapshots,
    BRIDGE_DIR_NAME,
};
use markbay_core::model::{BookmarksFile, Browser};
use markbay_core::service;

use crate::state::{AppState, SyncRequest};

mod disk;

struct Runtime {
    bridge: Arc<LiveBridge>,
    rx: Receiver<BridgeEvent>,
    events: BridgeEvents,
}

#[derive(Default)]
struct BridgeEvents {
    pending: HashMap<(String, u64), Option<ApplyResult>>,
    remote_updates: HashMap<String, ScopeSnapshots>,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();
static START_ERROR: OnceLock<String> = OnceLock::new();
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
static DISK_SYNC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LAST_BACKUPS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
const AUTO_BACKUP_COOLDOWN: Duration = Duration::from_secs(60);

fn runtime_cell() -> &'static Mutex<Option<Runtime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

/// Start the bridge once for this app process without touching browser profile
/// directories yet. Account hints are pushed as soon as the UI scan completes.
pub fn start(data_dir: &Path) -> Result<(), String> {
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        let err = "实时同步服务锁异常".to_string();
        let _ = START_ERROR.set(err.clone());
        return Err(err);
    };
    if cell.is_some() {
        return Ok(());
    }
    match LiveBridge::start(data_dir, Vec::new()) {
        Ok((bridge, rx)) => {
            *cell = Some(Runtime {
                bridge: Arc::new(bridge),
                rx,
                events: BridgeEvents::default(),
            });
            Ok(())
        }
        Err(err) => {
            let err = err.to_string();
            let _ = START_ERROR.set(err.clone());
            Err(err)
        }
    }
}

pub fn start_error() -> Option<String> {
    START_ERROR.get().cloned()
}

pub fn connected_accounts() -> HashSet<String> {
    active_bridge()
        .map(|bridge| bridge.connected_accounts())
        .unwrap_or_default()
}

pub fn outdated_accounts() -> HashSet<String> {
    active_bridge()
        .map(|bridge| bridge.outdated_accounts())
        .unwrap_or_default()
}

pub fn extension_dir(data_dir: &Path) -> PathBuf {
    active_bridge()
        .map(|bridge| bridge.extension_dir().to_path_buf())
        .unwrap_or_else(|_| data_dir.join(BRIDGE_DIR_NAME))
}

pub fn probe_all_accounts<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a Path)>,
    data_dir: &Path,
) -> HashMap<String, ProfileBridgeProbe> {
    let expected = extension_dir(data_dir);
    entries
        .into_iter()
        .map(|(id, profile_dir)| {
            (
                id.to_owned(),
                probe_profile_bridge(profile_dir, Some(&expected)),
            )
        })
        .collect()
}

pub fn wake_profile(browser: Browser, profile_dir: &Path) -> Result<(), String> {
    launch_browser_profile(browser, profile_dir, LaunchMode::WakeProfile)
}

pub fn open_guided_setup(
    account_id: &str,
    label: &str,
    browser: Browser,
    profile_dir: &Path,
    lang: &str,
) -> Result<(), String> {
    let url = active_bridge()
        .ok()
        .map(|bridge| bridge.setup_url(account_id, label, lang));
    match url.as_deref() {
        Some(url) => launch_browser_profile(browser, profile_dir, LaunchMode::OpenUrl(url)),
        None => launch_browser_profile(browser, profile_dir, LaunchMode::WakeProfile),
    }
}

pub fn reveal_extension_dir(data_dir: &Path) -> Result<(), String> {
    reveal_extension_folder(&extension_dir(data_dir))
}

fn is_connected(account_id: &str) -> bool {
    active_bridge().is_ok_and(|bridge| bridge.is_connected(account_id))
}

// Never hold the runtime mutex across socket writes, directory scans or
// full-tree serialization. Both the UI poll and the ack dispatcher use it.
fn active_bridge() -> Result<Arc<LiveBridge>, String> {
    with_runtime(|runtime| Arc::clone(&runtime.bridge))
}

type ApplyResult = Result<ScopeSnapshots, String>;

// Register before writing to the socket so an immediate reply cannot race
// the UI poll. Release the slot on send failure, timeout, disconnect or unwind.
struct PendingApply {
    key: (String, u64),
}

impl PendingApply {
    fn register(account_id: &str) -> Result<Self, String> {
        let key = (
            account_id.to_owned(),
            NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
        );
        with_runtime(|runtime| {
            runtime.events.pending.insert(key.clone(), None);
        })?;
        Ok(Self { key })
    }

    fn wait(self, timeout: Duration) -> ApplyResult {
        let deadline = Instant::now() + timeout;
        loop {
            let reply = with_runtime(|runtime| {
                pump(runtime);
                let pending = &mut runtime.events.pending;
                let result = if pending.get(&self.key).is_some_and(Option::is_some) {
                    return pending.remove(&self.key).flatten();
                } else if !runtime.bridge.is_connected(&self.key.0) {
                    "实时同步连接已断开，保存尚未完成；请重新连接后再试。"
                } else if Instant::now() >= deadline {
                    "等待浏览器实时同步响应超时；请在扩展弹窗中确认已连接后重试。"
                } else {
                    return None;
                };
                pending.remove(&self.key);
                Some(Err(result.into()))
            })?;
            if let Some(result) = reply {
                return result;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for PendingApply {
    fn drop(&mut self) {
        let _ = with_runtime(|runtime| runtime.events.pending.remove(&self.key));
    }
}

fn with_runtime<T>(f: impl FnOnce(&mut Runtime) -> T) -> Result<T, String> {
    let mut cell = runtime_cell()
        .lock()
        .map_err(|_| "实时同步服务锁异常".to_owned())?;
    cell.as_mut()
        .map(f)
        .ok_or_else(|| "实时同步服务尚未启动，请重启 MarkBay。".to_owned())
}

pub fn refresh_accounts(hints: Vec<AccountHint>) -> Result<(), String> {
    active_bridge()?
        .update_accounts(hints)
        .map_err(|err| err.to_string())
}

pub fn drain_remote_updates(state: &AppState) -> Vec<(String, ScopeSnapshots)> {
    with_runtime(|runtime| {
        pump(runtime);
        // Keep changes that arrived after an acknowledgement until the UI has
        // committed the batch, even when another profile takes longer to finish.
        runtime
            .events
            .remote_updates
            .extract_if(|id, _| !state.account_syncing(id))
            .collect()
    })
    .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackupPolicy {
    Throttled,
    Always,
}

fn maybe_backup_before_live_apply(req: &SyncRequest, data_dir: &Path) -> Result<bool, String> {
    let account_id = &req.account_id;
    let backup_policy = req.backup_policy;
    let map = LAST_BACKUPS.get_or_init(|| Mutex::new(HashMap::new()));
    let should_backup = match backup_policy {
        BackupPolicy::Always => true,
        BackupPolicy::Throttled => map
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .get(account_id.as_str())
                    .map(|last| last.elapsed() >= AUTO_BACKUP_COOLDOWN)
            })
            .unwrap_or(true),
    };
    if !should_backup {
        return Ok(false);
    }
    let base = req
        .base_file
        .as_deref()
        .ok_or("没有已确认的书签基线，请重新扫描。")?;
    service::backup_live_baseline(&req.bookmarks_path, data_dir, base)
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

/// Only the browser may change an open profile. Disconnected local
/// profiles use the guarded disk path, which never closes a browser.
pub fn apply_batch_blocking(data_dir: &Path, requests: Vec<SyncRequest>) -> Vec<BatchApplyOutcome> {
    let mut bridge_reqs: Vec<SyncRequest> = Vec::new();
    let mut disk_reqs = Vec::new();
    let mut outcomes = Vec::new();

    for req in requests {
        if is_connected(&req.account_id) {
            bridge_reqs.push(req);
        } else if req.requires_live {
            outcomes.push(BatchApplyOutcome {
                account_id: req.account_id,
                edit_seq: req.edit_seq,
                result: Err("该账号尚未连接实时同步，请点击右侧按钮一键连接或安装插件。".into()),
            });
        } else {
            disk_reqs.push(req);
        }
    }

    outcomes.extend(apply_bridge_batch(bridge_reqs.iter(), |req| {
        maybe_backup_before_live_apply(req, data_dir)
    }));

    if disk_reqs.is_empty() {
        return outcomes;
    }

    let disk_lock = DISK_SYNC_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_disk_guard) = disk_lock.lock() else {
        outcomes.extend(disk_reqs.into_iter().map(|req| BatchApplyOutcome {
            account_id: req.account_id,
            edit_seq: req.edit_seq,
            result: Err("同步锁异常，请重试。".to_owned()),
        }));
        return outcomes;
    };
    outcomes.extend(disk::apply_disk_batch(disk_reqs, data_dir));
    outcomes
}

/// Pipeline `push_tree` across all connected requests first so multiple open
/// browser profiles apply their bookmarks concurrently, then collect their acks.
fn apply_bridge_batch<'a>(
    reqs: impl ExactSizeIterator<Item = &'a SyncRequest>,
    backup: impl Fn(&SyncRequest) -> Result<bool, String>,
) -> Vec<BatchApplyOutcome> {
    let mut outcomes = Vec::with_capacity(reqs.len());
    let mut in_flight = Vec::with_capacity(reqs.len());

    let outcome = |req: &SyncRequest, result| BatchApplyOutcome {
        account_id: req.account_id.clone(),
        edit_seq: req.edit_seq,
        result,
    };
    for req in reqs {
        let sent = backup(req).and_then(|backed_up| {
            let pending = PendingApply::register(&req.account_id)?;
            active_bridge()?
                .push_checked_tree(
                    &req.account_id,
                    req.scope,
                    pending.key.1,
                    &req.desired,
                    req.base_file.as_deref(),
                )
                .map_err(|err| err.to_string())?;
            Ok((pending, backed_up))
        });
        match sent {
            Ok((pending, backed_up)) => in_flight.push((req, pending, backed_up)),
            Err(err) => outcomes.push(outcome(req, Err(err))),
        }
    }

    for (req, pending, backed_up) in in_flight {
        let result = pending
            .wait(Duration::from_secs(30))
            .and_then(|snapshots| verify_bridge_readback(req, &snapshots))
            .map(|mut res| {
                res.backed_up = backed_up;
                res
            });
        outcomes.push(outcome(req, result));
    }
    outcomes
}

fn verify_bridge_readback(
    req: &SyncRequest,
    snapshots: &ScopeSnapshots,
) -> Result<LiveApplyResult, String> {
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
    if !markbay_core::ops::semantic_equal(&req.desired, &merged) {
        return Err(format!(
            "浏览器回读内容与目标不一致（目标 {} 条书签，实际 {} 条）。请检查浏览器账号并重新扫描。",
            req.desired.link_count(),
            merged.link_count()
        ));
    }
    Ok(LiveApplyResult {
        file: merged,
        baseline_sha256: req.baseline_sha256.clone(),
        backed_up: false,
    })
}

fn record_event(events: &mut BridgeEvents, event: BridgeEvent) {
    match event {
        BridgeEvent::TreeApplied {
            account_id,
            revision,
            result,
        } => {
            let key = (account_id, revision);
            let Some(slot @ None) = events.pending.get_mut(&key) else {
                return;
            };
            // A successful readback supersedes earlier snapshots (including
            // the initial hello) still waiting for the next UI poll.
            if result.is_ok() {
                events.remote_updates.remove(&key.0);
            }
            *slot = Some(result);
        }
        BridgeEvent::Connected {
            account_id, scopes, ..
        }
        | BridgeEvent::RemoteTreeChanged { account_id, scopes } => {
            events.remote_updates.insert(account_id, scopes);
        }
        BridgeEvent::Disconnected { account_id } => {
            events.remote_updates.remove(&account_id);
        }
    }
}

fn pump(runtime: &mut Runtime) {
    loop {
        match runtime.rx.try_recv() {
            Ok(event) => record_event(&mut runtime.events, event),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => break,
        }
    }
}

fn hint_for(account: &service::LoadedAccount) -> AccountHint {
    AccountHint {
        account_id: account.info.id.clone(),
        browser: account.info.browser,
        profile_dir: account.info.profile_dir.clone(),
        preferred_scope: scope_for(account),
    }
}

pub fn hints_from_state(state: &AppState) -> Vec<AccountHint> {
    state
        .accounts
        .iter()
        .map(|account| hint_for(&account.loaded))
        .collect()
}

pub fn scope_for(account: &service::LoadedAccount) -> BookmarkScope {
    if account.info.account_bookmarks {
        BookmarkScope::Account
    } else {
        BookmarkScope::Local
    }
}

#[cfg(test)]
mod tests;
