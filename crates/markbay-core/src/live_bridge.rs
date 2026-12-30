//! Real-time loopback bridge between MarkBay Desktop and open Chrome / Edge profiles.
//!
//! MarkBay provisions a deterministic unpacked MV3 extension (`MarkBay-Bridge`)
//! into its local data directory together with `bridge.json` (`{ port, token }`).
//! Connected browser profiles stream live bookmark snapshots and apply
//! incremental `chrome.bookmarks` edits immediately without closing the browser.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::bridge_setup::{
    percent_encode, probe_profile_bridge, query_param, render_setup_page, reveal_extension_folder,
    ProfileBridgeProbe, ProfileExtensionState, SetupPageModel,
};
use crate::codec::MAX_NODE_ID;
use crate::fsutil::{atomic_write, sha256_hex};
use crate::model::{BookmarkNode, BookmarkRoots, BookmarksFile, Browser, NodeKind};
use crate::ops::{new_guid, now_chromium_micros};
use crate::ws::{
    complete_websocket_handshake, read_http_request, IncomingRequest, OriginPolicy, WsWriter,
};

/// Deterministic Chromium Extension ID derived from `manifest.json`'s RSA SPKI public key.
pub const EXTENSION_ID: &str = "eenhkpfkekiellabomjoecgihjnfheph";
/// Subdirectory under `data_dir` containing the unpacked live bridge extension.
pub const BRIDGE_DIR_NAME: &str = "MarkBay-Bridge";
const MAX_CONNECTIONS: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("实时同步 I/O 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("实时同步连接表锁异常")]
    Registry,
    #[error("该账号当前未连接实时同步扩展。")]
    Disconnected,
    #[error("实时同步插件版本过旧，请在浏览器扩展页重载插件。")]
    Outdated,
    #[error("目标书签目录与连接不一致，请重新扫描。")]
    ScopeMismatch,
}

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
    /// A missing scope must never redirect an operation to another tree.
    pub fn select(&self, preferred: BookmarkScope) -> Option<&[Vec<LiveNode>; 3]> {
        match preferred {
            BookmarkScope::Account => self.account.as_ref(),
            BookmarkScope::Local => self.local.as_ref(),
        }
    }
}

/// Metadata used by `LiveBridge` to map an incoming extension socket to an account ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountHint {
    pub account_id: String,
    pub browser: Browser,
    pub profile_dir: PathBuf,
    pub preferred_scope: BookmarkScope,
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
    protocol: Option<u32>,
    #[serde(default, rename = "actualScope")]
    actual_scope: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    browser: Option<String>,
    #[serde(default, rename = "instanceId")]
    instance_id: Option<String>,
    #[serde(default, rename = "bundleHash")]
    bundle_hash: Option<String>,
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
    hint: AccountHint,
    writer: Arc<WsWriter>,
    outdated: bool,
}

#[derive(Debug, Default)]
struct BridgeRegistry {
    accounts: Vec<AccountHint>,
    peers: HashMap<u64, PeerEntry>,
}

/// Active loopback WebSocket server managing live browser extension connections.
#[derive(Debug)]
pub struct LiveBridge {
    port: u16,
    setup_token: String,
    extension_dir: PathBuf,
    shutdown: Arc<AtomicBool>,
    registry: Arc<Mutex<BridgeRegistry>>,
}

struct ServerContext {
    port: u16,
    origin_policy: OriginPolicy,
    ws_token: String,
    setup_token: String,
    extension_dir: PathBuf,
    bundle_hash: String,
}

impl LiveBridge {
    /// Start the loopback bridge server and provision `<data_dir>/MarkBay-Bridge`.
    pub fn start(
        data_dir: &Path,
        accounts: Vec<AccountHint>,
    ) -> Result<(Self, mpsc::Receiver<BridgeEvent>), BridgeError> {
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
    ) -> Result<(Self, mpsc::Receiver<BridgeEvent>), BridgeError> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let ws_token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let setup_token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let extension_dir = provision_extension_dir(data_dir, port, &ws_token)?;
        let bundle_hash = extension_bundle_hash();
        let shutdown = Arc::new(AtomicBool::new(false));
        let registry = Arc::new(Mutex::new(BridgeRegistry {
            accounts,
            peers: HashMap::new(),
        }));
        let (tx, rx) = mpsc::sync_channel(256);
        let next_conn_id = Arc::new(AtomicU64::new(1));

        let ctx = Arc::new(ServerContext {
            port,
            origin_policy,
            ws_token,
            setup_token: setup_token.clone(),
            extension_dir: extension_dir.clone(),
            bundle_hash,
        });
        let shutdown_flag = Arc::clone(&shutdown);
        let reg_clone = Arc::clone(&registry);
        thread::Builder::new()
            .name("markbay-listener".into())
            .spawn(move || {
                accept_loop(listener, ctx, shutdown_flag, reg_clone, tx, next_conn_id);
            })?;

        Ok((
            Self {
                port,
                setup_token,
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

    /// Loopback URL for the guided setup helper page opened inside a target browser profile.
    /// Uses a dedicated setup token that is strictly separate from the WebSocket auth token.
    pub fn setup_url(&self, account_id: &str, label: &str, lang: &str) -> String {
        format!(
            "http://127.0.0.1:{}/setup?t={}&a={}&n={}&lang={}",
            self.port,
            percent_encode(&self.setup_token),
            percent_encode(account_id),
            percent_encode(label),
            percent_encode(lang),
        )
    }

    /// Rescan on a blocking worker. Ask existing peers for fresh data.
    /// A changed directory or scope requires a new verified handshake.
    pub fn update_accounts(&self, accounts: Vec<AccountHint>) -> Result<(), BridgeError> {
        let peers = {
            let mut reg = self.registry.lock().map_err(|_| BridgeError::Registry)?;
            let changed = reg.accounts != accounts;
            reg.accounts = accounts;
            reg.peers
                .values()
                .filter(|p| changed || !p.outdated)
                .map(|p| (Arc::clone(&p.writer), changed))
                .collect::<Vec<_>>()
        };
        for (writer, changed) in peers {
            if changed || writer.send_text(r#"{"type":"getTree"}"#).is_err() {
                writer.shutdown();
            }
        }
        Ok(())
    }

    pub fn connected_accounts(&self) -> HashSet<String> {
        let Ok(reg) = self.registry.lock() else {
            return HashSet::new();
        };
        reg.peers
            .values()
            .filter(|p| !p.outdated)
            .map(|p| p.hint.account_id.clone())
            .collect()
    }

    pub fn outdated_accounts(&self) -> HashSet<String> {
        let Ok(reg) = self.registry.lock() else {
            return HashSet::new();
        };
        reg.peers
            .values()
            .filter(|p| p.outdated)
            .map(|p| p.hint.account_id.clone())
            .collect()
    }

    pub fn is_connected(&self, account_id: &str) -> bool {
        self.registry.lock().is_ok_and(|reg| {
            reg.peers
                .values()
                .any(|p| p.hint.account_id == account_id && !p.outdated)
        })
    }

    pub fn push_tree(
        &self,
        account_id: &str,
        scope: BookmarkScope,
        revision: u64,
        file: &BookmarksFile,
    ) -> Result<(), BridgeError> {
        self.push_checked_tree(account_id, scope, revision, file, None)
    }

    /// Interactive saves include their baseline to prevent overwriting a
    /// browser edit that has not yet reached the desktop's event loop.
    pub fn push_checked_tree(
        &self,
        account_id: &str,
        scope: BookmarkScope,
        revision: u64,
        file: &BookmarksFile,
        base: Option<&BookmarksFile>,
    ) -> Result<(), BridgeError> {
        let writer = {
            let reg = self.registry.lock().map_err(|_| BridgeError::Registry)?;
            let peer = reg
                .peers
                .values()
                .find(|p| p.hint.account_id == account_id)
                .ok_or(BridgeError::Disconnected)?;
            if peer.outdated {
                return Err(BridgeError::Outdated);
            }
            if peer.hint.preferred_scope != scope || !reg.accounts.contains(&peer.hint) {
                return Err(BridgeError::ScopeMismatch);
            }
            Arc::clone(&peer.writer)
        };
        let payload = json!({
            "type": "applyTree",
            "requestId": revision,
            "scope": scope.as_str(),
            "roots": file_to_live_roots(file),
            "expectedRoots": base.map(file_to_live_roots),
        });
        writer
            .send_text(&payload.to_string())
            .map_err(BridgeError::Io)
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
    ctx: Arc<ServerContext>,
    shutdown: Arc<AtomicBool>,
    registry: Arc<Mutex<BridgeRegistry>>,
    tx: mpsc::SyncSender<BridgeEvent>,
    next_conn_id: Arc<AtomicU64>,
) {
    // Only this loop creates permits. A worker owns one until its exit,
    // including all early returns during handshake and authentication.
    let permits = Arc::new(());
    for incoming in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = incoming else {
            continue;
        };
        if Arc::strong_count(&permits) > MAX_CONNECTIONS {
            continue;
        }
        let permit = Arc::clone(&permits);
        let conn_id = next_conn_id.fetch_add(1, Ordering::SeqCst);
        let ctx_conn = Arc::clone(&ctx);
        let reg = Arc::clone(&registry);
        let tx_conn = tx.clone();
        let shutdown_conn = Arc::clone(&shutdown);

        if let Err(err) = thread::Builder::new()
            .name("markbay-peer".into())
            .spawn(move || {
                let _permit = permit;
                handle_connection(conn_id, stream, &ctx_conn, &shutdown_conn, &reg, &tx_conn);
            })
        {
            eprintln!("MarkBay: unable to start bridge worker: {err}");
        }
    }
}

fn handle_connection(
    conn_id: u64,
    stream: TcpStream,
    ctx: &ServerContext,
    shutdown: &AtomicBool,
    registry: &Mutex<BridgeRegistry>,
    tx: &mpsc::SyncSender<BridgeEvent>,
) {
    let Ok((request, reader, write_half)) = read_http_request(stream) else {
        return;
    };
    if !request.is_websocket_upgrade {
        handle_setup_http(&request, write_half, ctx, registry);
        return;
    }
    let Ok((mut reader, writer)) =
        complete_websocket_handshake(&request, reader, write_half, ctx.origin_policy)
    else {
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
    if hello.kind != "hello" || hello.protocol != Some(2) {
        return;
    }
    let Some(presented_token) = hello.token.as_deref() else {
        return;
    };
    if !constant_time_eq(presented_token.as_bytes(), ctx.ws_token.as_bytes()) {
        return;
    }
    let browser = match hello.browser.as_deref() {
        Some("Edge") => Browser::Edge,
        Some("Chrome") => Browser::Chrome,
        _ => return,
    };
    let outdated = hello.bundle_hash.as_deref() != Some(ctx.bundle_hash.as_str());
    let (Some(instance), Some(scopes)) = (hello.instance_id, hello.scopes) else {
        return;
    };
    let Ok(accounts) = registry.lock().map(|reg| reg.accounts.clone()) else {
        return;
    };
    // Scan only this extension's own storage, off the registry lock. Never
    // infer identity from a similar tree, profile count or an old binding.
    let Some(hint) = resolve_account(&accounts, browser, &instance, &scopes) else {
        return;
    };
    let account_id = &hint.account_id;
    if reader.set_idle_timeout(Duration::from_secs(65)).is_err() {
        return;
    }
    let displaced = {
        let Ok(mut reg) = registry.lock() else { return };
        if reg.accounts != accounts {
            return;
        }
        let existing = reg
            .peers
            .iter()
            .find(|(_, p)| p.hint.account_id == *account_id)
            .map(|(id, p)| (*id, p.outdated, Arc::clone(&p.writer)));
        let displaced = match existing {
            Some((old_id, old_outdated, old_writer)) => {
                // A reloaded extension must be able to replace its stale
                // connection immediately; other duplicates stay rejected.
                if outdated || !old_outdated {
                    return;
                }
                reg.peers.remove(&old_id);
                Some(old_writer)
            }
            None => None,
        };
        reg.peers.insert(
            conn_id,
            PeerEntry {
                hint: hint.clone(),
                writer: Arc::clone(&writer),
                outdated,
            },
        );
        displaced
    };
    if let Some(old_writer) = displaced {
        old_writer.shutdown();
    }
    let connected = if outdated {
        let reload = json!({
            "type": "reload",
            "bundleHash": ctx.bundle_hash.as_str(),
        })
        .to_string();
        let _ = writer.send_text(&reload);
        Ok(())
    } else {
        tx.send(BridgeEvent::Connected {
            account_id: account_id.clone(),
            browser,
            scopes,
        })
    };
    while connected.is_ok() && !shutdown.load(Ordering::SeqCst) {
        let next = match reader.next_message(&writer) {
            Ok(Some(raw)) => raw,
            Ok(None) | Err(_) => break,
        };
        let Ok(msg) = serde_json::from_str::<ClientMessage>(&next) else {
            continue;
        };
        match msg.kind.as_str() {
            "heartbeat" => {
                if writer.send_text("{\"type\":\"pong\"}").is_err() {
                    break;
                }
            }
            _ if outdated => {}
            "applyResult" => {
                let revision = msg.request_id.unwrap_or(0);
                let result = if msg.ok != Some(true) {
                    Err(msg
                        .error
                        .unwrap_or_else(|| "浏览器未能完成书签同步。".to_string()))
                } else if msg.actual_scope.as_deref() != Some(hint.preferred_scope.as_str()) {
                    Err(BridgeError::ScopeMismatch.to_string())
                } else {
                    msg.scopes
                        .filter(|s| s.select(hint.preferred_scope).is_some())
                        .ok_or_else(|| BridgeError::ScopeMismatch.to_string())
                };
                if tx
                    .send(BridgeEvent::TreeApplied {
                        account_id: account_id.clone(),
                        revision,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
            "treeChanged" | "treeSnapshot" | "error" => {
                let event = BridgeEvent::RemoteTreeChanged {
                    account_id: account_id.clone(),
                    scopes: msg.scopes.unwrap_or_default(),
                };
                if tx.send(event).is_err() {
                    break;
                }
            }
            _ => {}
        }
    }

    let removed = registry
        .lock()
        .ok()
        .is_some_and(|mut reg| reg.peers.remove(&conn_id).is_some());
    if removed {
        if let Err(_closed) = tx.send(BridgeEvent::Disconnected {
            account_id: account_id.clone(),
        }) {
            // The UI receiver has shut down.
        }
    }
}

fn handle_setup_http(
    request: &IncomingRequest,
    mut stream: TcpStream,
    ctx: &ServerContext,
    registry: &Mutex<BridgeRegistry>,
) {
    let path = request
        .target
        .split_once('?')
        .map_or(request.target.as_str(), |(p, _)| p);
    let token_ok = query_param(&request.target, "t")
        .is_some_and(|t| constant_time_eq(t.as_bytes(), ctx.setup_token.as_bytes()));
    if !token_ok {
        write_http_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            "Forbidden",
        );
        return;
    }

    match (request.method.as_str(), path) {
        ("GET", "/setup") => {
            let Some(account_id) = query_param(&request.target, "a") else {
                write_http_response(
                    &mut stream,
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "Not found",
                );
                return;
            };
            let lookup = registry.lock().ok().and_then(|reg| {
                let hint = reg
                    .accounts
                    .iter()
                    .find(|a| a.account_id == account_id)?
                    .clone();
                let connected = reg
                    .peers
                    .values()
                    .any(|p| p.hint.account_id == account_id && !p.outdated);
                let outdated = reg
                    .peers
                    .values()
                    .any(|p| p.hint.account_id == account_id && p.outdated);
                Some((hint, connected, outdated))
            });
            let Some((hint, connected, outdated)) = lookup else {
                write_http_response(
                    &mut stream,
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "Unknown account",
                );
                return;
            };
            let raw_label = query_param(&request.target, "n")
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| hint.account_id.clone());
            let label: String = raw_label.chars().take(80).collect();
            let lang = query_param(&request.target, "lang").unwrap_or_else(|| "zh".to_string());
            let probe = if connected || outdated {
                ProfileBridgeProbe::default()
            } else {
                probe_profile_bridge(&hint.profile_dir, Some(&ctx.extension_dir))
            };
            let html = render_setup_page(&SetupPageModel {
                account_id: &hint.account_id,
                account_label: &label,
                browser: hint.browser,
                extension_dir: &ctx.extension_dir,
                setup_token: &ctx.setup_token,
                lang: &lang,
                connected,
                outdated,
                probe,
            });
            write_http_response(&mut stream, "200 OK", "text/html; charset=utf-8", &html);
        }
        ("GET", "/setup/status") => {
            let Some(account_id) = query_param(&request.target, "a") else {
                write_http_response(&mut stream, "404 Not Found", "application/json", "{}");
                return;
            };
            let lookup = registry.lock().ok().and_then(|reg| {
                let profile_dir = reg
                    .accounts
                    .iter()
                    .find(|a| a.account_id == account_id)?
                    .profile_dir
                    .clone();
                let connected = reg
                    .peers
                    .values()
                    .any(|p| p.hint.account_id == account_id && !p.outdated);
                let outdated = reg
                    .peers
                    .values()
                    .any(|p| p.hint.account_id == account_id && p.outdated);
                Some((profile_dir, connected, outdated))
            });
            let Some((profile_dir, connected, outdated)) = lookup else {
                write_http_response(&mut stream, "404 Not Found", "application/json", "{}");
                return;
            };
            // Connected and outdated states are answered from the bridge
            // registry; only a profile that still needs setup reads the
            // browser's potentially large Preferences files.
            let (installed, developer_mode) = if connected || outdated {
                ("installed", false)
            } else {
                let probe = probe_profile_bridge(&profile_dir, Some(&ctx.extension_dir));
                let installed = match probe.extension {
                    ProfileExtensionState::Installed => "installed",
                    ProfileExtensionState::Disabled => "disabled",
                    ProfileExtensionState::PathMismatch => "mismatch",
                    ProfileExtensionState::NotInstalled => "not_installed",
                };
                (installed, probe.developer_mode)
            };
            let body = json!({
                "connected": connected,
                "outdated": outdated,
                "installed": installed,
                "developerMode": developer_mode,
            })
            .to_string();
            write_http_response(&mut stream, "200 OK", "application/json", &body);
        }
        ("POST", "/setup/reveal") => {
            let expected_origin = format!("http://127.0.0.1:{}", ctx.port);
            let origin_ok = request
                .origin
                .as_deref()
                .is_some_and(|o| o.eq_ignore_ascii_case(&expected_origin));
            let site_ok = request
                .sec_fetch_site
                .as_deref()
                .is_none_or(|s| s.eq_ignore_ascii_case("same-origin"));
            if !origin_ok || !site_ok {
                write_http_response(
                    &mut stream,
                    "403 Forbidden",
                    "text/plain; charset=utf-8",
                    "Forbidden",
                );
                return;
            }
            match reveal_extension_folder(&ctx.extension_dir) {
                Ok(()) => {
                    write_http_response(&mut stream, "200 OK", "application/json", r#"{"ok":true}"#)
                }
                Err(_) => write_http_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    r#"{"ok":false}"#,
                ),
            }
        }
        _ => {
            write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                "Not found",
            );
        }
    }
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if stream.write_all(header.as_bytes()).is_ok() {
        if let Err(_err) = stream.write_all(body.as_bytes()) {
            // Peer closed before reading response.
        }
    }
    if let Err(_err) = stream.flush() {
        // Peer closed before flush completed.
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

fn resolve_account<'a>(
    accounts: &'a [AccountHint],
    browser: Browser,
    instance_id: &str,
    scopes: &ScopeSnapshots,
) -> Option<&'a AccountHint> {
    let id = instance_id.strip_prefix("mb-inst-")?;
    if uuid::Uuid::parse_str(id).ok()?.to_string() != id {
        return None;
    }
    let mut matches = accounts.iter().filter(|a| {
        a.browser == browser
            && dir_contains_bytes(
                &a.profile_dir
                    .join("Local Extension Settings")
                    .join(EXTENSION_ID),
                instance_id.as_bytes(),
            )
    });
    let hint = matches.next()?;
    if matches.next().is_some() || scopes.select(hint.preferred_scope).is_none() {
        return None;
    }
    Some(hint)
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
    probe_profile_bridge(profile_dir, None).extension == ProfileExtensionState::Installed
}

/// Deterministic SHA-256 hash over all static unpacked extension assets.
pub fn extension_bundle_hash() -> String {
    let mut material = Vec::new();
    for &(name, contents) in EXTENSION_ASSETS {
        material.extend_from_slice(name.as_bytes());
        material.push(0);
        material.extend_from_slice(contents);
        material.push(0);
    }
    sha256_hex(&material)
}

/// Write the unpacked live bridge extension and `bridge.json` to `<data_dir>/MarkBay-Bridge`.
pub fn provision_extension_dir(
    data_dir: &Path,
    port: u16,
    token: &str,
) -> Result<PathBuf, BridgeError> {
    let dir = data_dir.join(BRIDGE_DIR_NAME);
    write_extension_bundle(&dir, port, token)?;
    Ok(dir)
}

fn write_extension_bundle(dir: &Path, port: u16, token: &str) -> Result<(), BridgeError> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    for &(name, contents) in EXTENSION_ASSETS {
        let target = dir.join(name);
        let unchanged = fs::read(&target)
            .ok()
            .is_some_and(|existing| existing == contents);
        if !unchanged {
            atomic_write(&target, contents)?;
        }
    }
    let bundle_hash = extension_bundle_hash();
    let version_js = format!("\"use strict\";\nconst BUNDLE_HASH = \"{bundle_hash}\";\n");
    let version_path = dir.join("version.js");
    if fs::read(&version_path)
        .ok()
        .is_none_or(|existing| existing != version_js.as_bytes())
    {
        atomic_write(&version_path, version_js.as_bytes())?;
    }
    let bridge_cfg = json!({
        "port": port,
        "token": token,
        "extensionId": EXTENSION_ID,
        "bundleHash": bundle_hash,
    });
    atomic_write(&dir.join("bridge.json"), bridge_cfg.to_string().as_bytes())?;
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
    // Prefer confirmed identities when a staged edit reuses an ID.
    let mut by_id = HashMap::new();
    for file in base.into_iter().chain(staged_hint) {
        crate::ops::walk_nodes(file, |node| {
            if !crate::ops::is_root_id(file, &node.id) {
                by_id.entry(node.id.as_str()).or_insert(node);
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
        by_id: HashMap<&'a str, &'a BookmarkNode>,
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

            let mut node = match &live.children {
                Some(children) => {
                    let hints = prior.map(|p| p.children.as_slice());
                    BookmarkNode::folder(
                        id_str,
                        guid,
                        live.title.clone(),
                        self.build_list(children, hints),
                    )
                }
                None => BookmarkNode::link(
                    id_str,
                    guid,
                    live.title.clone(),
                    live.url.clone().unwrap_or_default(),
                ),
            };
            node.date_added = date_added;
            if let Some(p) = prior {
                node.date_modified = p.date_modified.clone();
                node.date_last_used = p.date_last_used.clone();
                node.extra = p.extra.clone();
            }
            if node.is_folder() {
                if let Some(modified) = live
                    .date_group_modified
                    .and_then(unix_ms_to_chromium_micros)
                {
                    node.date_modified = Some(modified);
                }
            }
            node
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
    for (i, root) in out.roots.in_order_mut().into_iter().enumerate() {
        let hints = hint_roots
            .as_ref()
            .map(|roots| roots[i].children.as_slice());
        root.children = builder.build_list(&live_roots[i], hints);
    }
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

    fn open_ws(port: u16) -> (TcpStream, BufReader<TcpStream>) {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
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
        (client, reader)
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
        fs::write(
            p1_ldb.join("000003.log"),
            b"prefix mb-inst-12345678-1234-4234-8234-123456789012 suffix",
        )
        .unwrap();

        let hints = vec![
            AccountHint {
                account_id: "chrome:Default".into(),
                browser: Browser::Chrome,
                profile_dir: p0,
                preferred_scope: BookmarkScope::Local,
            },
            AccountHint {
                account_id: "chrome:Profile 1".into(),
                browser: Browser::Chrome,
                profile_dir: p1.clone(),
                preferred_scope: BookmarkScope::Account,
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
        let bundle_hash = cfg["bundleHash"].as_str().unwrap();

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
            "protocol": 2,
            "token": token,
            "browser": "Chrome",
            "instanceId": "mb-inst-12345678-1234-4234-8234-123456789012",
            "bundleHash": bundle_hash,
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
            "actualScope": "account",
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
    fn outdated_extension_is_flagged_receives_reload_and_can_reconnect() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        let profile = tmp.path().join("Chrome/Default");
        let instance = "mb-inst-12345678-1234-4234-8234-123456789012";
        let ldb = profile.join("Local Extension Settings").join(EXTENSION_ID);
        fs::create_dir_all(&ldb).unwrap();
        fs::write(ldb.join("000003.log"), instance.as_bytes()).unwrap();
        let hints = vec![AccountHint {
            account_id: "chrome:Default".into(),
            browser: Browser::Chrome,
            profile_dir: profile,
            preferred_scope: BookmarkScope::Local,
        }];
        let (bridge, rx) =
            LiveBridge::start_with_policy(&data_dir, hints, OriginPolicy::AllowLoopbackTest)
                .unwrap();
        let cfg: serde_json::Value =
            serde_json::from_slice(&fs::read(bridge.extension_dir().join("bridge.json")).unwrap())
                .unwrap();
        let token = cfg["token"].as_str().unwrap();
        let bundle_hash = cfg["bundleHash"].as_str().unwrap();

        // A 1.3.0 extension sends hello without bundleHash.
        let (mut client, mut reader) = open_ws(bridge.port());
        let old_hello = json!({
            "type": "hello",
            "protocol": 2,
            "token": token,
            "browser": "Chrome",
            "instanceId": instance,
            "scopes": { "local": [[], [], []] }
        });
        send_masked_text(&mut client, &old_hello.to_string());
        let response: serde_json::Value =
            serde_json::from_str(&read_server_text(&mut reader)).unwrap();
        assert_eq!(response["type"], "reload");
        assert_eq!(response["bundleHash"], bundle_hash);
        assert!(rx.try_recv().is_err());
        assert!(!bridge.is_connected("chrome:Default"));
        assert!(bridge.connected_accounts().is_empty());
        assert!(bridge.outdated_accounts().contains("chrome:Default"));

        // Setup status reports outdated without probing Preferences.
        let mut status = TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
        write!(
            status,
            "GET /setup/status?t={}&a=chrome%3ADefault HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            bridge.setup_token
        )
        .unwrap();
        let mut raw = String::new();
        status.read_to_string(&mut raw).unwrap();
        let body = raw.split_once("\r\n\r\n").unwrap().1;
        let status_json: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(status_json["outdated"], true);
        assert_eq!(status_json["connected"], false);

        // A reloaded extension replaces the stale connection immediately.
        let (mut fresh, _fresh_reader) = open_ws(bridge.port());
        let new_hello = json!({
            "type": "hello",
            "protocol": 2,
            "token": token,
            "browser": "Chrome",
            "instanceId": instance,
            "bundleHash": bundle_hash,
            "scopes": { "local": [[], [], []] }
        });
        send_masked_text(&mut fresh, &new_hello.to_string());
        let evt = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        match evt {
            BridgeEvent::Connected { account_id, .. } => assert_eq!(account_id, "chrome:Default"),
            other => panic!("expected Connected, got {other:?}"),
        }
        assert!(bridge.is_connected("chrome:Default"));
        assert!(bridge.outdated_accounts().is_empty());
        drop(client);
    }

    #[test]
    fn duplicate_instance_in_copied_profiles_is_ambiguous() {
        let tmp = tempfile::tempdir().unwrap();
        let id = "mb-inst-12345678-1234-4234-8234-123456789012";
        let hints = ["Default", "Profile 1"].map(|name| {
            let profile_dir = tmp.path().join(name);
            let dir = profile_dir
                .join("Local Extension Settings")
                .join(EXTENSION_ID);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("000001.log"), id).unwrap();
            AccountHint {
                account_id: name.into(),
                browser: Browser::Chrome,
                profile_dir,
                preferred_scope: BookmarkScope::Local,
            }
        });
        let scopes = ScopeSnapshots {
            local: Some(Default::default()),
            account: None,
        };
        assert!(resolve_account(&hints, Browser::Chrome, id, &scopes).is_none());
        assert!(resolve_account(&hints[..1], Browser::Chrome, id, &scopes).is_some());
    }

    #[test]
    fn regression_unknown_instance_with_different_tree_stays_unbound() {
        let profile = tempfile::tempdir().unwrap();
        let registry = BridgeRegistry {
            accounts: vec![AccountHint {
                browser: Browser::Chrome,
                profile_dir: profile.path().to_path_buf(),
                account_id: "chrome:Default".to_string(),
                preferred_scope: BookmarkScope::Local,
            }],
            ..Default::default()
        };
        let mut different = default_empty_file();
        different.roots.other.children.push(BookmarkNode::link(
            "13",
            new_guid(),
            "Browser B",
            "https://b.example/",
        ));
        let scopes = ScopeSnapshots {
            local: Some(file_to_live_roots(&different)),
            account: None,
        };
        assert_eq!(
            resolve_account(
                &registry.accounts,
                Browser::Chrome,
                "mb-inst-75467890-1234-4234-8234-123456789012",
                &scopes
            ),
            None
        );
    }

    #[test]
    fn setup_http_routes_enforce_separate_token_and_origin() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path().join("data");
        let profile = tmp.path().join("Chrome/Default");
        fs::create_dir_all(&profile).unwrap();
        let hints = vec![AccountHint {
            account_id: "chrome:Default".into(),
            browser: Browser::Chrome,
            profile_dir: profile,
            preferred_scope: BookmarkScope::Local,
        }];
        let (bridge, _rx) =
            LiveBridge::start_with_policy(&data_dir, hints, OriginPolicy::AllowLoopbackTest)
                .unwrap();

        // Provisioned bundle includes version.js and bundleHash matching bridge.json.
        let cfg: serde_json::Value =
            serde_json::from_slice(&fs::read(bridge.extension_dir().join("bridge.json")).unwrap())
                .unwrap();
        let bundle_hash = cfg["bundleHash"].as_str().unwrap();
        let version_js = fs::read_to_string(bridge.extension_dir().join("version.js")).unwrap();
        assert!(version_js.contains(bundle_hash));

        // WebSocket token must NOT authorize /setup routes.
        let ws_token = cfg["token"].as_str().unwrap();
        let mut bad = TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
        write!(
            bad,
            "GET /setup/status?t={ws_token}&a=chrome%3ADefault HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        )
        .unwrap();
        let mut resp = String::new();
        bad.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 403"));

        // Valid setup URL returns HTML without leaking the WS token.
        let setup_url = bridge.setup_url("chrome:Default", "Work", "zh");
        let path_and_query = setup_url.split_once("127.0.0.1:").unwrap().1;
        let target = &path_and_query[path_and_query.find('/').unwrap()..];
        let mut ok_req = TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
        write!(ok_req, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut ok_resp = String::new();
        ok_req.read_to_string(&mut ok_resp).unwrap();
        assert!(ok_resp.starts_with("HTTP/1.1 200"));
        assert!(ok_resp.contains("MarkBay"));
        assert!(!ok_resp.contains(ws_token));

        // Cross-origin POST /setup/reveal must be rejected even with valid setup token.
        let mut csrf = TcpStream::connect(("127.0.0.1", bridge.port())).unwrap();
        write!(
            csrf,
            "POST /setup/reveal?t={} HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.example\r\n\r\n",
            bridge.setup_token
        )
        .unwrap();
        let mut csrf_resp = String::new();
        csrf.read_to_string(&mut csrf_resp).unwrap();
        assert!(csrf_resp.starts_with("HTTP/1.1 403"));
    }
}
