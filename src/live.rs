//! Runtime side of MarkBay's loopback browser-sync bridge.
//!
//! The core crate owns the WebSocket server and bookmark-tree conversion. This
//! module keeps the app-wide bridge alive, turns the current account list into
//! matching hints, and waits for the browser's apply acknowledgement during a
//! save.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use markbay_core::live_bridge::{
    file_semantic_digest, AccountHint, BookmarkScope, BridgeEvent, LiveBridge, ScopeSnapshots,
};
use markbay_core::model::BookmarksFile;
use markbay_core::service::WorkspaceSnapshot;

use crate::state::AppState;

struct Runtime {
    bridge: LiveBridge,
    rx: Receiver<BridgeEvent>,
    completed: HashMap<(String, u64), Result<ScopeSnapshots, String>>,
}

static RUNTIME: OnceLock<Mutex<Option<Runtime>>> = OnceLock::new();
static START_ERROR: OnceLock<String> = OnceLock::new();
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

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
    match LiveBridge::start(&snapshot.data_dir, hints_from_snapshot(snapshot)) {
        Ok((bridge, rx)) => {
            *cell = Some(Runtime {
                bridge,
                rx,
                completed: HashMap::new(),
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
    let cell = runtime_cell();
    let Ok(mut cell) = cell.lock() else {
        return;
    };
    let Some(runtime) = cell.as_mut() else {
        return;
    };
    let events = runtime.bridge.update_accounts(hints);
    for event in events {
        if let BridgeEvent::TreeApplied {
            account_id,
            revision,
            result,
        } = event
        {
            runtime.completed.insert((account_id, revision), result);
        }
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

fn pump(runtime: &mut Runtime) {
    loop {
        match runtime.rx.try_recv() {
            Ok(BridgeEvent::TreeApplied {
                account_id,
                revision,
                result,
            }) => {
                runtime.completed.insert((account_id, revision), result);
            }
            Ok(_) => {}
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
