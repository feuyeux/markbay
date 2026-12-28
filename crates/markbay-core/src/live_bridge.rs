//! Real-time loopback bridge between MarkBay Desktop and open Chrome / Edge profiles.
//!
//! MarkBay provisions a deterministic unpacked MV3 extension (`MarkBay-Bridge`)
//! into its local data directory together with `bridge.json` (`{ port, token }`).
//! Connected browser profiles stream live bookmark snapshots and apply
//! incremental `chrome.bookmarks` edits immediately without closing the browser.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::codec::MAX_NODE_ID;
use crate::fsutil::{atomic_write, sha256_hex};
use crate::model::{BookmarkNode, BookmarkRoots, BookmarksFile, Browser, NodeKind};
use crate::ops::{new_guid, now_chromium_micros};
use crate::ws::{accept_websocket, OriginPolicy, WsWriter};

/// Deterministic Chromium Extension ID derived from `manifest.json`'s RSA SPKI public key.
pub const EXTENSION_ID: &str = "eenhkpfkekiellabomjoecgihjnfheph";
/// Subdirectory under `data_dir` containing the unpacked live bridge extension.
pub const BRIDGE_DIR_NAME: &str = "MarkBay-Bridge";
/// Extension instance -> account bindings, kept across app restarts.
const BRIDGE_BINDINGS_FILE: &str = "live-bridge-bindings.json";

const WINDOWS_EPOCH_OFFSET_MICROS: i128 = 11_644_473_600_000_000;
const MAX_LEVELDB_FILE_BYTES: u64 = 8 * 1024 * 1024;

const EXTENSION_ASSETS: &[(&str, &[u8])] = &[
    (
        "manifest.json",
        include_bytes!("../browser-bridge/manifest.json"),
    ),
    (
        "bookmarks.js",
        include_bytes!("../browser-bridge/bookmarks.js"),
    ),
    (
        "background.js",
        include_bytes!("../browser-bridge/background.js"),
    ),
    (
        "offscreen.html",
        include_bytes!("../browser-bridge/offscreen.html"),
    ),
    (
        "offscreen.js",
        include_bytes!("../browser-bridge/offscreen.js"),
    ),
    ("popup.html", include_bytes!("../browser-bridge/popup.html")),
    ("popup.css", include_bytes!("../browser-bridge/popup.css")),
    ("popup.js", include_bytes!("../browser-bridge/popup.js")),
];

/// Which Chromium bookmark storage tree an account uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkScope {
    /// Cloud/account-scoped `AccountBookmarks` (`syncing === true`).
    Account,
    /// Profile-local `Bookmarks` (`syncing !== true`, or single-tree classic sync).
    Local,
}

impl BookmarkScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Local => "local",
        }
    }
}

/// Wire representation of one bookmark or folder exchanged with the browser extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveNode {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, rename = "dateAdded", skip_serializing_if = "Option::is_none")]
    pub date_added: Option<i64>,
    #[serde(
        default,
        rename = "dateGroupModified",
        skip_serializing_if = "Option::is_none"
    )]
    pub date_group_modified: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<LiveNode>>,
}

/// Both possible Chromium root sets reported by a connected browser profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeSnapshots {
    #[serde(default)]
    pub account: Option<[Vec<LiveNode>; 3]>,
    #[serde(default)]
    pub local: Option<[Vec<LiveNode>; 3]>,
}

impl ScopeSnapshots {
    /// Select the root set matching `preferred`, falling back to whichever single
    /// scope the browser exposes (classic Chrome/Edge profiles only expose one).
    pub fn select(&self, preferred: BookmarkScope) -> Option<&[Vec<LiveNode>; 3]> {
        match preferred {
            BookmarkScope::Account => self.account.as_ref().or(self.local.as_ref()),
            BookmarkScope::Local => self.local.as_ref().or(self.account.as_ref()),
        }
    }
}

/// Metadata used by `LiveBridge` to map an incoming extension socket to an account ID.
#[derive(Debug, Clone)]
pub struct AccountHint {
    pub account_id: String,
    pub browser: Browser,
    pub profile_dir: PathBuf,
    pub preferred_scope: BookmarkScope,
    pub semantic_digest: Option<String>,
}

/// Events emitted by the background bridge threads to the desktop UI state.
#[derive(Debug, Clone)]
pub enum BridgeEvent {
    Connected {
        account_id: String,
        browser: Browser,
        scopes: ScopeSnapshots,
    },
    Disconnected {
        account_id: String,
    },
    TreeApplied {
        account_id: String,
        revision: u64,
        result: Result<ScopeSnapshots, String>,
    },
    RemoteTreeChanged {
        account_id: String,
        scopes: ScopeSnapshots,
    },
}

#[derive(Debug, Deserialize)]
struct ClientMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    browser: Option<String>,
    #[serde(default, rename = "instanceId")]
    instance_id: Option<String>,
    #[serde(default, rename = "requestId")]
    request_id: Option<u64>,
    #[serde(default)]
    ok: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    scopes: Option<ScopeSnapshots>,
}

#[derive(Debug)]
struct PeerEntry {
    conn_id: u64,
    browser: Browser,
    instance_id: String,
    account_id: Option<String>,
    last_scopes: ScopeSnapshots,
    writer: Arc<WsWriter>,
}

#[derive(Debug, Default)]
struct BridgeRegistry {
    accounts: Vec<AccountHint>,
    instance_to_account: HashMap<String, String>,
    peers: HashMap<u64, PeerEntry>,
    bindings_path: PathBuf,
}

/// Active loopback WebSocket server managing live browser extension connections.
#[derive(Debug)]
pub struct LiveBridge {
    port: u16,
    extension_dir: PathBuf,
    shutdown: Arc<AtomicBool>,
    registry: Arc<Mutex<BridgeRegistry>>,
}

impl LiveBridge {
    /// Start the loopback bridge server and provision `<data_dir>/MarkBay-Bridge`.
    pub fn start(
        data_dir: &Path,
        accounts: Vec<AccountHint>,
    ) -> Result<(Self, mpsc::Receiver<BridgeEvent>), String> {
        Self::start_with_policy(
            data_dir,
            accounts,
            OriginPolicy::ExtensionOnly(EXTENSION_ID),
        )
    }

    /// Start with a custom origin policy (used by unit tests).
    pub fn start_with_policy(
        data_dir: &Path,
        accounts: Vec<AccountHint>,
        origin_policy: OriginPolicy,
    ) -> Result<(Self, mpsc::Receiver<BridgeEvent>), String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|err| format!("无法启动本地实时同步服务：{err}"))?;
        let port = listener
            .local_addr()
            .map_err(|err| format!("无法读取本地实时同步端口：{err}"))?
            .port();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let extension_dir = provision_extension_dir(data_dir, port, &token)?;
        let bindings_path = data_dir.join(BRIDGE_BINDINGS_FILE);
        let instance_to_account = fs::read(&bindings_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<HashMap<String, String>>(&bytes).ok())
            .unwrap_or_default();

        let shutdown = Arc::new(AtomicBool::new(false));
        let registry = Arc::new(Mutex::new(BridgeRegistry {
            accounts,
            instance_to_account,
            peers: HashMap::new(),
            bindings_path,
        }));
        let (tx, rx) = mpsc::sync_channel(256);
        let next_conn_id = Arc::new(AtomicU64::new(1));

        let shutdown_flag = Arc::clone(&shutdown);
        let reg_clone = Arc::clone(&registry);
        thread::spawn(move || {
            accept_loop(
                listener,
                origin_policy,
                token,
                shutdown_flag,
                reg_clone,
                tx,
                next_conn_id,
            );
        });

        Ok((
            Self {
                port,
                extension_dir,
                shutdown,
                registry,
            },
            rx,
        ))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn extension_dir(&self) -> &Path {
        &self.extension_dir
    }

    /// Refresh known browser profile hints and bind any waiting sockets.
    pub fn update_accounts(&self, accounts: Vec<AccountHint>) -> Vec<BridgeEvent> {
        let mut new_events = Vec::new();
        let Ok(mut reg) = self.registry.lock() else {
            return new_events;
        };
        reg.accounts = accounts;

        let unbound_ids: Vec<u64> = reg
            .peers
            .values()
            .filter(|p| p.account_id.is_none())
            .map(|p| p.conn_id)
            .collect();

        for cid in unbound_ids {
            let (browser, instance_id, scopes) = match reg.peers.get(&cid) {
                Some(p) => (p.browser, p.instance_id.clone(), p.last_scopes.clone()),
                None => continue,
            };
            if let Some(acct_id) = resolve_account_locked(&reg, browser, &instance_id, &scopes) {
                reg.instance_to_account.insert(instance_id, acct_id.clone());
                if let Some(peer) = reg.peers.get_mut(&cid) {
                    peer.account_id = Some(acct_id.clone());
                }
                new_events.push(BridgeEvent::Connected {
                    account_id: acct_id,
                    browser,
                    scopes,
                });
            }
        }
        persist_bindings(&reg);
        new_events
    }

    pub fn connected_accounts(&self) -> HashSet<String> {
        let Ok(reg) = self.registry.lock() else {
            return HashSet::new();
        };
        reg.peers
            .values()
            .filter_map(|p| p.account_id.clone())
            .collect()
    }

    pub fn is_connected(&self, account_id: &str) -> bool {
        let Ok(reg) = self.registry.lock() else {
            return false;
        };
        reg.peers
            .values()
            .any(|p| p.account_id.as_deref() == Some(account_id))
    }

    /// Push a desired `BookmarksFile` immediately to a connected browser profile.
    pub fn push_tree(
        &self,
        account_id: &str,
        scope: BookmarkScope,
        revision: u64,
        file: &BookmarksFile,
    ) -> Result<(), String> {
        let writer = {
            let reg = self
                .registry
                .lock()
                .map_err(|_| "实时同步连接表锁异常".to_string())?;
            reg.peers
                .values()
                .filter(|p| p.account_id.as_deref() == Some(account_id))
                .max_by_key(|p| p.conn_id)
                .map(|p| Arc::clone(&p.writer))
        };
        let Some(writer) = writer else {
            return Err("该账号当前未连接实时同步扩展。".to_string());
        };
        let payload = json!({
            "type": "applyTree",
            "requestId": revision,
            "scope": scope.as_str(),
            "roots": file_to_live_roots(file),
        });
        writer
            .send_text(&payload.to_string())
            .map_err(|err| format!("发送实时同步指令失败：{err}"))
    }
}

impl Drop for LiveBridge {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Err(_err) = TcpStream::connect(("127.0.0.1", self.port)) {
            // Listener may already have exited.
        }
        if let Ok(reg) = self.registry.lock() {
            for peer in reg.peers.values() {
                peer.writer.shutdown();
            }
        }
    }
}

fn accept_loop(
    listener: TcpListener,
    origin_policy: OriginPolicy,
    expected_token: String,
    shutdown: Arc<AtomicBool>,
    registry: Arc<Mutex<BridgeRegistry>>,
    tx: mpsc::SyncSender<BridgeEvent>,
    next_conn_id: Arc<AtomicU64>,
) {
    for incoming in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = incoming else {
            continue;
        };
        let conn_id = next_conn_id.fetch_add(1, Ordering::SeqCst);
        let token = expected_token.clone();
        let reg = Arc::clone(&registry);
        let tx_conn = tx.clone();
        let shutdown_conn = Arc::clone(&shutdown);

        thread::spawn(move || {
            handle_connection(
                conn_id,
                stream,
                origin_policy,
                &token,
                &shutdown_conn,
                &reg,
                &tx_conn,
            );
        });
    }
}

fn handle_connection(
    conn_id: u64,
    stream: TcpStream,
    origin_policy: OriginPolicy,
    expected_token: &str,
    shutdown: &AtomicBool,
    registry: &Mutex<BridgeRegistry>,
    tx: &mpsc::SyncSender<BridgeEvent>,
) {
    let Ok((mut reader, writer)) = accept_websocket(stream, origin_policy) else {
        return;
    };
    let writer = Arc::new(writer);

    // First message must be an authenticated `hello`.
    let Ok(Some(first_raw)) = reader.next_message(&writer) else {
        return;
    };
    let Ok(hello) = serde_json::from_str::<ClientMessage>(&first_raw) else {
        return;
    };
    if hello.kind != "hello" {
        return;
    }
    let Some(presented_token) = hello.token.as_deref() else {
        return;
    };
    if !constant_time_eq(presented_token.as_bytes(), expected_token.as_bytes()) {
        return;
    }
    let browser = match hello.browser.as_deref() {
        Some("Edge") => Browser::Edge,
        _ => Browser::Chrome,
    };
    let instance_id = hello.instance_id.unwrap_or_default();
    let scopes = hello.scopes.unwrap_or_default();

    let matched_account = match_with_leveldb_retry(registry, browser, &instance_id, &scopes);
    if let Ok(mut reg) = registry.lock() {
        if let Some(acct) = &matched_account {
            if !instance_id.is_empty() {
                reg.instance_to_account
                    .insert(instance_id.clone(), acct.clone());
            }
        }
        reg.peers.insert(
            conn_id,
            PeerEntry {
                conn_id,
                browser,
                instance_id,
                account_id: matched_account.clone(),
                last_scopes: scopes.clone(),
                writer: Arc::clone(&writer),
            },
        );
        persist_bindings(&reg);
    }

    if let Some(account_id) = &matched_account {
        if tx
            .send(BridgeEvent::Connected {
                account_id: account_id.clone(),
                browser,
                scopes,
            })
            .is_err()
        {
            return;
        }
    }

    while !shutdown.load(Ordering::SeqCst) {
        let next = match reader.next_message(&writer) {
            Ok(Some(raw)) => raw,
            Ok(None) | Err(_) => break,
        };
        let Ok(msg) = serde_json::from_str::<ClientMessage>(&next) else {
            continue;
        };
        let current_account = registry
            .lock()
            .ok()
            .and_then(|reg| reg.peers.get(&conn_id).and_then(|p| p.account_id.clone()));

        match msg.kind.as_str() {
            "heartbeat" => {
                if writer.send_text("{\"type\":\"pong\"}").is_err() {
                    break;
                }
            }
            "applyResult" => {
                let Some(account_id) = current_account else {
                    continue;
                };
                let revision = msg.request_id.unwrap_or(0);
                let result = if msg.ok == Some(true) {
                    let updated = msg.scopes.unwrap_or_default();
                    if let Ok(mut reg) = registry.lock() {
                        if let Some(peer) = reg.peers.get_mut(&conn_id) {
                            peer.last_scopes = updated.clone();
                        }
                    }
                    Ok(updated)
                } else {
                    Err(msg
                        .error
                        .unwrap_or_else(|| "浏览器未能完成书签同步。".to_string()))
                };
                if tx
                    .send(BridgeEvent::TreeApplied {
                        account_id,
                        revision,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
            "treeChanged" | "treeSnapshot" => {
                let Some(updated) = msg.scopes else {
                    continue;
                };
                if let Ok(mut reg) = registry.lock() {
                    if let Some(peer) = reg.peers.get_mut(&conn_id) {
                        peer.last_scopes = updated.clone();
                    }
                }
                if let Some(account_id) = current_account {
                    if tx
                        .send(BridgeEvent::RemoteTreeChanged {
                            account_id,
                            scopes: updated,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    // Remove peer on disconnect; only emit Disconnected if no newer socket owns the account.
    let disconnected_account = if let Ok(mut reg) = registry.lock() {
        let removed = reg.peers.remove(&conn_id).and_then(|p| p.account_id);
        removed.filter(|acct_id| {
            !reg.peers
                .values()
                .any(|p| p.account_id.as_deref() == Some(acct_id.as_str()))
        })
    } else {
        None
    };

    if let Some(account_id) = disconnected_account {
        if let Err(_err) = tx.send(BridgeEvent::Disconnected { account_id }) {
            // Receiver closed during app shutdown.
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn persist_bindings(reg: &BridgeRegistry) {
    // Best effort: a failed write must not break an otherwise healthy live
    // connection. The in-memory binding still works for this app session.
    let Ok(text) = serde_json::to_string(&reg.instance_to_account) else {
        return;
    };
    let _ = crate::fsutil::atomic_write(&reg.bindings_path, text.as_bytes());
}

fn match_with_leveldb_retry(
    registry: &Mutex<BridgeRegistry>,
    browser: Browser,
    instance_id: &str,
    scopes: &ScopeSnapshots,
) -> Option<String> {
    if let Ok(reg) = registry.lock() {
        if let Some(hit) = resolve_by_instance(&reg, browser, instance_id) {
            return Some(hit);
        }
    }
    if !instance_id.is_empty() {
        thread::sleep(Duration::from_millis(55));
    }
    let reg = registry.lock().ok()?;
    resolve_account_locked(&reg, browser, instance_id, scopes)
}

fn resolve_by_instance(
    reg: &BridgeRegistry,
    browser: Browser,
    instance_id: &str,
) -> Option<String> {
    if instance_id.is_empty() {
        return None;
    }
    if let Some(existing) = reg.instance_to_account.get(instance_id) {
        if reg
            .accounts
            .iter()
            .any(|a| &a.account_id == existing && a.browser == browser)
        {
            return Some(existing.clone());
        }
    }
    for hint in reg.accounts.iter().filter(|a| a.browser == browser) {
        if profile_contains_instance_id(&hint.profile_dir, instance_id) {
            return Some(hint.account_id.clone());
        }
    }
    None
}

fn resolve_account_locked(
    reg: &BridgeRegistry,
    browser: Browser,
    instance_id: &str,
    scopes: &ScopeSnapshots,
) -> Option<String> {
    if let Some(by_inst) = resolve_by_instance(reg, browser, instance_id) {
        return Some(by_inst);
    }

    let already_bound: HashSet<&str> = reg
        .peers
        .values()
        .filter_map(|p| p.account_id.as_deref())
        .collect();

    let candidates: Vec<&AccountHint> = reg
        .accounts
        .iter()
        .filter(|a| a.browser == browser && !already_bound.contains(a.account_id.as_str()))
        .collect();

    // Exact semantic digest match when unique among unbound profiles of this browser.
    let mut digest_matches: Vec<&str> = Vec::new();
    for hint in &candidates {
        let Some(expected) = hint.semantic_digest.as_deref() else {
            continue;
        };
        if let Some(live_roots) = scopes.select(hint.preferred_scope) {
            if live_roots_semantic_digest(live_roots) == expected {
                digest_matches.push(&hint.account_id);
            }
        }
    }
    if digest_matches.len() == 1 {
        return Some(digest_matches[0].to_string());
    }

    // Single unbound profile for this browser.
    if candidates.len() == 1 {
        return Some(candidates[0].account_id.clone());
    }
    None
}

fn profile_contains_instance_id(profile_dir: &Path, instance_id: &str) -> bool {
    let needle = instance_id.as_bytes();
    if needle.is_empty() {
        return false;
    }
    let settings_root = profile_dir.join("Local Extension Settings");
    let direct_dir = settings_root.join(EXTENSION_ID);
    if dir_contains_bytes(&direct_dir, needle) {
        return true;
    }
    let Ok(entries) = fs::read_dir(&settings_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path != direct_dir && dir_contains_bytes(&path, needle) {
            return true;
        }
    }
    false
}

fn dir_contains_bytes(dir: &Path, needle: &[u8]) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("log") || e.eq_ignore_ascii_case("ldb"));
        if !ext_ok {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_LEVELDB_FILE_BYTES {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            if bytes.windows(needle.len()).any(|w| w == needle) {
                return true;
            }
        }
    }
    false
}

/// Best-effort read-only check for whether a profile already has the companion
/// extension installed.
pub fn is_extension_installed_in_profile(profile_dir: &Path) -> bool {
    if profile_dir
        .join("Local Extension Settings")
        .join(EXTENSION_ID)
        .is_dir()
    {
        return true;
    }
    let needle = EXTENSION_ID.as_bytes();
    for file_name in ["Preferences", "Secure Preferences"] {
        let path = profile_dir.join(file_name);
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_file() && meta.len() <= 16 * 1024 * 1024 {
                if let Ok(bytes) = fs::read(&path) {
                    if bytes.windows(needle.len()).any(|w| w == needle) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Clone an already-loaded `MarkBay-Bridge` registration (plus its Chromium
/// preference MACs and `developer_mode = true`) from any donor profile in
/// `profile_dirs` into every other profile that does not yet have it enabled.
///
/// Must only be called while the owning browser is NOT running. Returns the
/// number of profiles updated.
pub fn propagate_extension_to_profiles(donor_dirs: &[PathBuf], target_dirs: &[PathBuf]) -> usize {
    struct Donor<'a> {
        dir: &'a Path,
        file_name: &'static str,
        ext_val: serde_json::Value,
        ext_mac: Option<serde_json::Value>,
        dev_mac: Option<serde_json::Value>,
    }

    let mut donor: Option<Donor<'_>> = None;
    for dir in donor_dirs {
        for file_name in ["Preferences", "Secure Preferences"] {
            let path = dir.join(file_name);
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                continue;
            };
            let Some(ext_val) = doc
                .pointer(&format!("/extensions/settings/{EXTENSION_ID}"))
                .cloned()
            else {
                continue;
            };
            let ext_mac = doc
                .pointer(&format!(
                    "/protection/macs/extensions/settings/{EXTENSION_ID}"
                ))
                .cloned();
            let dev_mac = doc
                .pointer("/protection/macs/extensions/ui/developer_mode")
                .cloned();
            donor = Some(Donor {
                dir,
                file_name,
                ext_val,
                ext_mac,
                dev_mac,
            });
            break;
        }
        if donor.is_some() {
            break;
        }
    }

    let Some(donor) = donor else {
        return 0;
    };

    let mut updated = 0usize;
    for dir in target_dirs {
        if dir.as_path() == donor.dir {
            continue;
        }
        let path = dir.join(donor.file_name);
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let already_ok = doc
            .pointer(&format!("/extensions/settings/{EXTENSION_ID}"))
            .is_some_and(|v| {
                v.get("disable_reasons")
                    .and_then(|r| r.as_array())
                    .is_some_and(Vec::is_empty)
            })
            && doc
                .pointer("/extensions/ui/developer_mode")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        if already_ok {
            continue;
        }

        let Some(root) = doc.as_object_mut() else {
            continue;
        };
        let ext_obj = root.entry("extensions").or_insert_with(|| json!({}));
        let Some(ext_map) = ext_obj.as_object_mut() else {
            continue;
        };
        if let Some(settings) = ext_map
            .entry("settings")
            .or_insert_with(|| json!({}))
            .as_object_mut()
        {
            settings.insert(EXTENSION_ID.to_string(), donor.ext_val.clone());
        }
        if let Some(ui) = ext_map
            .entry("ui")
            .or_insert_with(|| json!({}))
            .as_object_mut()
        {
            ui.insert("developer_mode".to_string(), json!(true));
        }

        if donor.ext_mac.is_some() || donor.dev_mac.is_some() {
            if let Some(macs_ext) = root
                .entry("protection")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .and_then(|p| p.entry("macs").or_insert_with(|| json!({})).as_object_mut())
                .and_then(|m| {
                    m.entry("extensions")
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                })
            {
                if let Some(mac) = &donor.ext_mac {
                    if let Some(s) = macs_ext
                        .entry("settings")
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                    {
                        s.insert(EXTENSION_ID.to_string(), mac.clone());
                    }
                }
                if let Some(mac) = &donor.dev_mac {
                    if let Some(ui) = macs_ext
                        .entry("ui")
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                    {
                        ui.insert("developer_mode".to_string(), mac.clone());
                    }
                }
            }
        }

        if let Ok(encoded) = serde_json::to_vec(&doc) {
            if atomic_write(&path, &encoded).is_ok() {
                updated += 1;
            }
        }
    }
    updated
}

/// Write the unpacked live bridge extension and `bridge.json` to `<data_dir>/MarkBay-Bridge`.
pub fn provision_extension_dir(data_dir: &Path, port: u16, token: &str) -> Result<PathBuf, String> {
    let dir = data_dir.join(BRIDGE_DIR_NAME);
    write_extension_bundle(&dir, port, token)?;
    Ok(dir)
}

fn write_extension_bundle(dir: &Path, port: u16, token: &str) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|err| err.to_string())?;
    }
    for &(name, contents) in EXTENSION_ASSETS {
        let target = dir.join(name);
        let unchanged = fs::read(&target)
            .ok()
            .is_some_and(|existing| existing == contents);
        if !unchanged {
            atomic_write(&target, contents).map_err(|err| err.to_string())?;
        }
    }
    let bridge_cfg = json!({
        "port": port,
        "token": token,
        "extensionId": EXTENSION_ID,
    });
    atomic_write(&dir.join("bridge.json"), bridge_cfg.to_string().as_bytes())
        .map_err(|err| err.to_string())?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Conversion & canonical digests between BookmarksFile and LiveNode trees
// ---------------------------------------------------------------------------

pub fn file_semantic_digest(file: &BookmarksFile) -> String {
    live_roots_semantic_digest(&file_to_live_roots(file))
}

pub fn live_roots_semantic_digest(roots: &[Vec<LiveNode>; 3]) -> String {
    fn canonical(node: &LiveNode) -> serde_json::Value {
        match &node.children {
            Some(children) => json!([
                node.title,
                children.iter().map(canonical).collect::<Vec<_>>()
            ]),
            None => json!([node.title, node.url.as_deref().unwrap_or_default()]),
        }
    }
    let arr = serde_json::Value::Array(
        roots
            .iter()
            .map(|items| serde_json::Value::Array(items.iter().map(canonical).collect()))
            .collect(),
    );
    sha256_hex(arr.to_string().as_bytes())
}

pub fn file_to_live_roots(file: &BookmarksFile) -> [Vec<LiveNode>; 3] {
    fn map_node(node: &BookmarkNode) -> LiveNode {
        match node.kind {
            NodeKind::Folder => LiveNode {
                id: Some(node.id.clone()),
                title: node.name.clone(),
                url: None,
                date_added: None,
                date_group_modified: None,
                children: Some(node.children.iter().map(map_node).collect()),
            },
            NodeKind::Url => LiveNode {
                id: Some(node.id.clone()),
                title: node.name.clone(),
                url: Some(node.url.clone().unwrap_or_default()),
                date_added: None,
                date_group_modified: None,
                children: None,
            },
        }
    }

    [
        file.roots
            .bookmark_bar
            .children
            .iter()
            .map(map_node)
            .collect(),
        file.roots.other.children.iter().map(map_node).collect(),
        file.roots.synced.children.iter().map(map_node).collect(),
    ]
}

fn unix_ms_to_chromium_micros(ms: i64) -> Option<String> {
    let micros = i128::from(ms)
        .saturating_mul(1_000)
        .saturating_add(WINDOWS_EPOCH_OFFSET_MICROS);
    (micros > 0).then(|| micros.to_string())
}

fn default_empty_file() -> BookmarksFile {
    let now = now_chromium_micros();
    let mk_root = |id: &str, guid: &str, name: &str| {
        let mut r = BookmarkNode::folder(id, guid, name, Vec::new());
        r.date_added = Some(now.clone());
        r.date_modified = Some("0".to_string());
        r
    };
    let mut file = BookmarksFile {
        version: 1,
        roots: BookmarkRoots {
            bookmark_bar: mk_root("1", "0bc5d13f-2cba-5d74-951f-3f233fe6c908", "书签栏"),
            other: mk_root("2", "82b081ec-3dd3-529c-8475-ab6c344590dd", "其他书签"),
            synced: mk_root("3", "4cf2e351-0e85-532b-bb37-df045d8f8d0f", "移动设备书签"),
            extra: Default::default(),
        },
        checksum: String::new(),
        checksum_sha256: None,
        sync_metadata: None,
        extra: Default::default(),
    };
    file.refresh_checksums();
    file
}

/// Build a lossless `BookmarksFile` from a live browser snapshot, preserving
/// root fields, `sync_metadata`, GUIDs, and per-node `extra` metadata from
/// `base` (and `staged_hint` when a newly created node matches in lockstep).
pub fn merge_live_into_file(
    base: Option<&BookmarksFile>,
    staged_hint: Option<&BookmarksFile>,
    live_roots: &[Vec<LiveNode>; 3],
) -> BookmarksFile {
    let template = base.cloned().unwrap_or_else(default_empty_file);
    let mut by_id: HashMap<String, &BookmarkNode> = HashMap::new();
    if let Some(b) = base {
        crate::ops::walk_nodes(b, |n| {
            if !crate::ops::is_root_id(b, &n.id) {
                by_id.insert(n.id.clone(), n);
            }
        });
    }
    if let Some(s) = staged_hint {
        crate::ops::walk_nodes(s, |n| {
            if !crate::ops::is_root_id(s, &n.id) {
                by_id.entry(n.id.clone()).or_insert(n);
            }
        });
    }

    let mut used_ids: HashSet<u64> = HashSet::new();
    let mut used_guids: HashSet<String> = HashSet::new();
    let mut max_id = 3u64;
    for root in template.roots_in_order() {
        if let Ok(n) = root.id.parse::<u64>() {
            used_ids.insert(n);
            max_id = max_id.max(n);
        }
        used_guids.insert(root.guid.to_ascii_lowercase());
    }

    // Reserve valid numeric IDs reported by the browser first.
    fn collect_live_ids(nodes: &[LiveNode], max_id: &mut u64) {
        for node in nodes {
            if let Some(n) = node
                .id
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&n| (1..=MAX_NODE_ID).contains(&n))
            {
                *max_id = (*max_id).max(n);
            }
            if let Some(children) = &node.children {
                collect_live_ids(children, max_id);
            }
        }
    }
    for root_items in live_roots {
        collect_live_ids(root_items, &mut max_id);
    }

    let next_fallback_id = max_id.saturating_add(1);

    struct Builder<'a> {
        by_id: HashMap<String, &'a BookmarkNode>,
        used_ids: HashSet<u64>,
        used_guids: HashSet<String>,
        next_fallback_id: u64,
    }

    impl<'a> Builder<'a> {
        fn alloc_id(&mut self, candidate: Option<&str>) -> String {
            if let Some(n) = candidate
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&n| (1..=MAX_NODE_ID).contains(&n))
            {
                if self.used_ids.insert(n) {
                    return n.to_string();
                }
            }
            while !self.used_ids.insert(self.next_fallback_id) {
                self.next_fallback_id = self.next_fallback_id.saturating_add(1);
            }
            let out = self.next_fallback_id;
            self.next_fallback_id = self.next_fallback_id.saturating_add(1);
            out.to_string()
        }

        fn alloc_guid(&mut self, candidate: Option<&str>) -> String {
            if let Some(g) = candidate {
                if uuid::Uuid::parse_str(g).is_ok()
                    && self.used_guids.insert(g.to_ascii_lowercase())
                {
                    return g.to_string();
                }
            }
            loop {
                let fresh = new_guid();
                if self.used_guids.insert(fresh.to_ascii_lowercase()) {
                    return fresh;
                }
            }
        }

        fn build_list(
            &mut self,
            live_items: &[LiveNode],
            hint_items: Option<&[BookmarkNode]>,
        ) -> Vec<BookmarkNode> {
            live_items
                .iter()
                .enumerate()
                .map(|(idx, live)| {
                    let pos_hint = hint_items.and_then(|list| list.get(idx));
                    self.build_node(live, pos_hint)
                })
                .collect()
        }

        fn build_node(&mut self, live: &LiveNode, pos_hint: Option<&BookmarkNode>) -> BookmarkNode {
            let want_kind = if live.children.is_some() {
                NodeKind::Folder
            } else {
                NodeKind::Url
            };
            let id_str = self.alloc_id(live.id.as_deref());
            let prior = live
                .id
                .as_deref()
                .and_then(|id| self.by_id.get(id).copied())
                .filter(|n| n.kind == want_kind)
                .or_else(|| {
                    pos_hint.filter(|h| {
                        h.kind == want_kind
                            && h.name == live.title
                            && (want_kind == NodeKind::Folder || h.url == live.url)
                    })
                });

            let guid = self.alloc_guid(prior.map(|p| p.guid.as_str()));
            let date_added = live
                .date_added
                .and_then(unix_ms_to_chromium_micros)
                .or_else(|| prior.and_then(|p| p.date_added.clone()))
                .or_else(|| Some(now_chromium_micros()));

            match &live.children {
                Some(children) => {
                    let child_hints = prior.map(|p| p.children.as_slice());
                    let built_children = self.build_list(children, child_hints);
                    let mut folder =
                        BookmarkNode::folder(id_str, guid, live.title.clone(), built_children);
                    folder.date_added = date_added;
                    folder.date_modified = live
                        .date_group_modified
                        .and_then(unix_ms_to_chromium_micros)
                        .or_else(|| prior.and_then(|p| p.date_modified.clone()));
                    folder.date_last_used = prior.and_then(|p| p.date_last_used.clone());
                    if let Some(p) = prior {
                        folder.extra = p.extra.clone();
                    }
                    folder
                }
                None => {
                    let mut link = BookmarkNode::link(
                        id_str,
                        guid,
                        live.title.clone(),
                        live.url.clone().unwrap_or_default(),
                    );
                    link.date_added = date_added;
                    link.date_modified = prior.and_then(|p| p.date_modified.clone());
                    link.date_last_used = prior.and_then(|p| p.date_last_used.clone());
                    if let Some(p) = prior {
                        link.extra = p.extra.clone();
                    }
                    link
                }
            }
        }
    }

    let mut builder = Builder {
        by_id,
        used_ids,
        used_guids,
        next_fallback_id,
    };

    let mut out = template;
    let hint_roots = staged_hint.or(base).map(BookmarksFile::roots_in_order);
    out.roots.bookmark_bar.children = builder.build_list(
        &live_roots[0],
        hint_roots.as_ref().map(|r| r[0].children.as_slice()),
    );
    out.roots.other.children = builder.build_list(
        &live_roots[1],
        hint_roots.as_ref().map(|r| r[1].children.as_slice()),
    );
    out.roots.synced.children = builder.build_list(
        &live_roots[2],
        hint_roots.as_ref().map(|r| r[2].children.as_slice()),
    );
    out.refresh_checksums();
    out
}

/// Wait for Chromium's delayed bookmark-file write and return the parsed file
/// plus its new SHA-256 baseline when its semantic tree matches `desired`.
/// Chrome batches bookmark writes for ~2.5 seconds; this lets the desktop app
/// publish a disk-consistent baseline without forcing the user to rescan.
pub fn wait_for_matching_file(
    path: &Path,
    desired: &BookmarksFile,
    timeout: Duration,
) -> Option<(BookmarksFile, String)> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if let Ok(parsed) = BookmarksFile::from_json_str(text) {
                    if crate::ops::semantic_equal(&parsed, desired) {
                        return Some((parsed, sha256_hex(&bytes)));
                    }
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::panic,
        reason = "The live bridge test asserts event shape by failing with the actual unexpected event; test-only diagnostics are clearer than unwrap errors."
    )]
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    fn send_masked_text(stream: &mut TcpStream, text: &str) {
        let bytes = text.as_bytes();
        let mask = [0xAA, 0xBB, 0xCC, 0xDD];
        let mut frame = Vec::with_capacity(bytes.len() + 14);
        frame.push(0x81);
        if let Ok(short) = u8::try_from(bytes.len()) {
            if short <= 125 {
                frame.push(0x80 | short);
            } else {
                let len16 = u16::try_from(bytes.len()).unwrap();
                frame.push(0x80 | 126);
                frame.extend_from_slice(&len16.to_be_bytes());
            }
        } else {
            let len16 = u16::try_from(bytes.len()).unwrap();
            frame.push(0x80 | 126);
            frame.extend_from_slice(&len16.to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, b) in bytes.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        stream.write_all(&frame).unwrap();
    }

    fn read_server_text(reader: &mut BufReader<TcpStream>) -> String {
        let mut hdr = [0u8; 2];
        reader.read_exact(&mut hdr).unwrap();
        let len_code = hdr[1] & 0x7F;
        let len = match len_code {
            0..=125 => usize::from(len_code),
            126 => {
                let mut ext = [0u8; 2];
                reader.read_exact(&mut ext).unwrap();
                usize::from(u16::from_be_bytes(ext))
            }
            _ => panic!("unexpected 64-bit test frame"),
        };
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn live_bridge_matches_leveldb_profile_pushes_tree_and_receives_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        let p0 = tmp.path().join("Chrome/Default");
        let p1 = tmp.path().join("Chrome/Profile 1");
        let p1_ldb = p1.join("Local Extension Settings").join(EXTENSION_ID);
        fs::create_dir_all(&p0).unwrap();
        fs::create_dir_all(&p1_ldb).unwrap();
        fs::write(p1_ldb.join("000003.log"), b"prefix mb-inst-prof1 suffix").unwrap();

        let hints = vec![
            AccountHint {
                account_id: "chrome:Default".into(),
                browser: Browser::Chrome,
                profile_dir: p0,
                preferred_scope: BookmarkScope::Local,
                semantic_digest: None,
            },
            AccountHint {
                account_id: "chrome:Profile 1".into(),
                browser: Browser::Chrome,
                profile_dir: p1.clone(),
                preferred_scope: BookmarkScope::Account,
                semantic_digest: None,
            },
        ];
        assert!(is_extension_installed_in_profile(&p1));

        let (bridge, rx) =
            LiveBridge::start_with_policy(&data_dir, hints, OriginPolicy::AllowLoopbackTest)
                .unwrap();
        let cfg: serde_json::Value =
            serde_json::from_slice(&fs::read(bridge.extension_dir().join("bridge.json")).unwrap())
                .unwrap();
        let token = cfg["token"].as_str().unwrap();

        let mut client = TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
        write!(
            client,
            "GET /ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .unwrap();
        let mut reader = BufReader::new(client.try_clone().unwrap());
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
        }

        let hello = json!({
            "type": "hello",
            "token": token,
            "browser": "Chrome",
            "instanceId": "mb-inst-prof1",
            "scopes": {
                "account": [[{ "id": "10", "title": "Rust", "url": "https://www.rust-lang.org/" }], [], []]
            }
        });
        send_masked_text(&mut client, &hello.to_string());

        let evt = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        match evt {
            BridgeEvent::Connected { account_id, .. } => {
                assert_eq!(account_id, "chrome:Profile 1");
            }
            other => panic!("expected Connected, got {other:?}"),
        }
        assert!(bridge.is_connected("chrome:Profile 1"));
        assert!(!bridge.is_connected("chrome:Default"));

        let mut desired = default_empty_file();
        desired.roots.bookmark_bar.children.push(BookmarkNode::link(
            "10",
            new_guid(),
            "Rust 语言",
            "https://www.rust-lang.org/",
        ));
        bridge
            .push_tree("chrome:Profile 1", BookmarkScope::Account, 7, &desired)
            .unwrap();

        let cmd: serde_json::Value = serde_json::from_str(&read_server_text(&mut reader)).unwrap();
        assert_eq!(cmd["type"], "applyTree");
        assert_eq!(cmd["requestId"], 7);
        assert_eq!(cmd["scope"], "account");
        assert_eq!(cmd["roots"][0][0]["title"], "Rust 语言");

        let ack = json!({
            "type": "applyResult",
            "requestId": 7,
            "ok": true,
            "scopes": {
                "account": [[{ "id": "10", "title": "Rust 语言", "url": "https://www.rust-lang.org/" }], [], []]
            }
        });
        send_masked_text(&mut client, &ack.to_string());

        let applied = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        match applied {
            BridgeEvent::TreeApplied {
                account_id,
                revision,
                result,
            } => {
                assert_eq!(account_id, "chrome:Profile 1");
                assert_eq!(revision, 7);
                let snapshots = result.unwrap();
                let merged = merge_live_into_file(
                    Some(&desired),
                    Some(&desired),
                    snapshots.select(BookmarkScope::Account).unwrap(),
                );
                assert!(merged.validate().is_ok());
                assert_eq!(merged.roots.bookmark_bar.children[0].name, "Rust 语言");
            }
            other => panic!("expected TreeApplied, got {other:?}"),
        }
    }

    #[test]
    fn propagate_extension_clones_registration_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let donor = tmp.path().join("Default");
        let target = tmp.path().join("Profile 1");
        fs::create_dir_all(&donor).unwrap();
        fs::create_dir_all(&target).unwrap();

        let donor_doc = json!({
            "extensions": {
                "settings": {
                    EXTENSION_ID: {
                        "path": "/tmp/MarkBay-Bridge",
                        "disable_reasons": []
                    }
                },
                "ui": { "developer_mode": true }
            },
            "protection": {
                "macs": {
                    "extensions": {
                        "settings": { EXTENSION_ID: "EXT_MAC" },
                        "ui": { "developer_mode": "DEV_MAC" }
                    }
                }
            }
        });
        fs::write(donor.join("Preferences"), donor_doc.to_string()).unwrap();
        fs::write(target.join("Preferences"), json!({}).to_string()).unwrap();

        let donors = vec![donor.clone()];
        let targets = vec![donor, target.clone()];
        assert_eq!(propagate_extension_to_profiles(&donors, &targets), 1);
        // Second call is a no-op because target is already enabled with developer_mode.
        assert_eq!(propagate_extension_to_profiles(&donors, &targets), 0);

        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(target.join("Preferences")).unwrap()).unwrap();
        assert_eq!(
            written.pointer(&format!("/extensions/settings/{EXTENSION_ID}/path")),
            Some(&json!("/tmp/MarkBay-Bridge"))
        );
        assert_eq!(
            written.pointer("/extensions/ui/developer_mode"),
            Some(&json!(true))
        );
        assert_eq!(
            written.pointer(&format!(
                "/protection/macs/extensions/settings/{EXTENSION_ID}"
            )),
            Some(&json!("EXT_MAC"))
        );
        assert_eq!(
            written.pointer("/protection/macs/extensions/ui/developer_mode"),
            Some(&json!("DEV_MAC"))
        );
    }
}
