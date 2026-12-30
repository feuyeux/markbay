//! UI state and live-synced operations for MarkBay's account-first workbench.
//!
//! Every edit updates the in-memory tree optimistically and immediately queues
//! a live push through the loopback `MarkBay-Bridge` extension so changes take
//! effect in Chrome / Edge right away. Tree traversal / URL / copy helpers live
//! in `markbay_core::ops`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use markbay_core::accounts::AccountInfo;
use markbay_core::fsutil::BackupInfo;
use markbay_core::live_bridge::BookmarkScope;
use markbay_core::model::{BookmarkNode, BookmarksFile, Browser};
use markbay_core::ops;
use markbay_core::service::{self, LoadedAccount, WorkspaceSnapshot};

use crate::i18n::Lang;
use crate::live::BackupPolicy;

mod accounts;
mod copy;
mod display;
mod edit;
mod history;
mod movement;
mod save;
mod search;
mod selection;
#[cfg(test)]
mod tests;

pub use copy::*;
pub use display::*;
pub use search::*;

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn js_focus_root() -> String {
    "setTimeout(() => document.getElementById('app-root')?.focus({preventScroll:true}), 35);"
        .to_string()
}

fn js_focus_search() -> String {
    "setTimeout(() => { const el = document.getElementById('search-input'); if (el) { el.focus(); el.select(); } }, 25);".to_string()
}

fn js_focus_rename() -> String {
    "(function(){ let n=0; const t=setInterval(() => { const el=document.querySelector('.rename-input'); if (el) { el.focus(); el.select(); el.scrollIntoView({block:'nearest'}); clearInterval(t); } if (++n > 40) clearInterval(t); }, 30); })();".to_string()
}

fn js_focus_modal() -> String {
    "(function(){ let n=0; const t=setInterval(() => { const el=document.querySelector('.modal [autofocus]'); if (el) { el.focus(); try { if (el.select) el.select(); } catch (_) {} clearInterval(t); } if (++n > 40) clearInterval(t); }, 30); })();".to_string()
}

fn js_scroll_top() -> String {
    "setTimeout(() => { const el = document.getElementById('list-scroll'); if (el) el.scrollTop = 0; }, 25);"
        .to_string()
}

fn js_scroll_bottom() -> String {
    "setTimeout(() => { const el = document.getElementById('list-scroll'); if (el) el.scrollTop = el.scrollHeight; }, 55);".to_string()
}

fn js_scroll_focus() -> String {
    "setTimeout(() => { const el = document.querySelector('.row.focused'); if (el) el.scrollIntoView({block:'nearest'}); }, 35);".to_string()
}

fn js_copy_clipboard(text: &str) -> String {
    let json = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "(function(){{ const t={json}; if(navigator.clipboard&&navigator.clipboard.writeText){{ navigator.clipboard.writeText(t).catch(()=>{{}}); }} else {{ const a=document.createElement('textarea'); a.value=t; a.style.position='fixed'; a.style.opacity='0'; document.body.appendChild(a); a.select(); try{{document.execCommand('copy');}}catch(_){{}} a.remove(); }} }})();"
    )
}

// ---------------------------------------------------------------------------
// Preferences, account state, dialogs & drag-drop models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Comfortable,
    Compact,
}

impl Density {
    pub fn as_str(self) -> &'static str {
        match self {
            Density::Comfortable => "comfortable",
            Density::Compact => "compact",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    All,
    Duplicates,
    Empty,
    Folder(String),
}

#[derive(Clone)]
pub struct AccountState {
    pub loaded: LoadedAccount,
    pub staged: Option<Arc<BookmarksFile>>,
    pub edit_seq: u64,
    pub sync_problem: Option<String>,
    // The dispatched revision and tree stay fixed while newer edits coalesce.
    in_flight: Option<(u64, Arc<BookmarksFile>)>,
    pub view: View,
    pub expanded: HashSet<String>,
}

impl AccountState {
    pub fn new(loaded: LoadedAccount) -> Self {
        let staged = loaded.file.clone();
        let mut expanded = HashSet::new();
        if let Some(file) = &staged {
            expanded.insert(file.roots.bookmark_bar.id.clone());
        }
        Self {
            loaded,
            staged,
            edit_seq: 0,
            sync_problem: None,
            in_flight: None,
            view: View::All,
            expanded,
        }
    }

    pub fn id(&self) -> &str {
        &self.loaded.info.id
    }

    fn draft_mut(&mut self) -> Option<&mut BookmarksFile> {
        self.staged.as_mut().map(Arc::make_mut)
    }

    pub fn editable(&self) -> bool {
        self.sync_problem.is_none() && !self.loaded.read_only && self.staged.is_some()
    }

    pub fn needs_live_bridge(&self) -> bool {
        self.loaded.info.account_bookmarks || self.loaded.info.sync_enabled
    }

    pub fn link_count(&self) -> usize {
        self.staged.as_deref().map(|f| f.link_count()).unwrap_or(0)
    }

    pub fn display_name(&self) -> String {
        account_display_name(&self.loaded.info)
    }

    pub fn label(&self) -> String {
        account_label(&self.loaded.info)
    }

    pub fn subtitle(&self) -> String {
        account_subtitle(&self.loaded.info)
    }
}

#[derive(Clone)]
struct AcctSnap {
    file: Arc<BookmarksFile>,
}

#[derive(Clone)]
pub struct SyncRequest {
    pub account_id: String,
    pub browser: Browser,
    pub edit_seq: u64,
    pub scope: BookmarkScope,
    pub requires_live: bool,
    pub bookmarks_path: PathBuf,
    pub baseline_sha256: Option<String>,
    pub base_file: Option<Arc<BookmarksFile>>,
    pub desired: Arc<BookmarksFile>,
    pub backup_policy: BackupPolicy,
}

#[derive(Clone)]
pub struct HistEntry {
    snapshots: Vec<(String, AcctSnap)>,
}

#[derive(Clone)]
pub struct RenameState {
    pub id: String,
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
    Success,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastAction {
    Undo,
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub kind: ToastKind,
    pub action: Option<ToastAction>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropPosition {
    Before,
    Inside,
    After,
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub ids: Vec<String>,
    pub hover: Option<(String, DropPosition)>,
}

#[derive(Clone)]
pub struct MoveDialog {
    pub account_id: String,
    pub ids: Vec<String>,
    pub target_folder_id: String,
    pub options: Vec<FolderOption>,
}

#[derive(Clone)]
pub struct NewBookmarkDialog {
    pub folder_id: String,
    pub options: Vec<FolderOption>,
    pub title: String,
    pub url: String,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct EditBookmarkDialog {
    pub id: String,
    pub title: String,
    pub url: String,
    pub folder_path: String,
    pub added_date: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct BackupsDialog {
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct AccountSwitcherDialog {
    pub query: String,
    pub focused: usize,
    pub browser_filter: Option<Browser>,
}

#[derive(Clone)]
pub struct ConfirmDialog {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

#[derive(Clone)]
pub enum ConfirmAction {
    ReplaceBookmarks(Box<CopyDialog>),
    RestoreBackup(Box<BackupInfo>),
}

#[derive(Clone)]
pub enum Modal {
    Copy(CopyDialog),
    Move(MoveDialog),
    NewBookmark(NewBookmarkDialog),
    EditBookmark(EditBookmarkDialog),
    Backups(BackupsDialog),
    AccountSwitcher(AccountSwitcherDialog),
    Help,
    Sync,
    Confirm(ConfirmDialog),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MenuKind {
    New,
    Row,
    Folder(String),
    Language,
    TopMore,
}

#[derive(Clone)]
pub struct MenuState {
    pub kind: MenuKind,
    pub x: f64,
    pub y: f64,
}

/// Everything the desktop workbench needs. One `Signal<AppState>` owns all of
/// it; the UI is a pure function of this state.
pub struct AppState {
    pub accounts: Vec<AccountState>,
    pub current: String,
    /// Rail browser filter: Chrome or Edge (matches the active account by default).
    pub rail_filter: Browser,
    /// Last selected account id per browser, so browser filter switching restores context.
    tab_memory: HashMap<Browser, String>,
    pub hide_empty_accounts: bool,
    pub theme: Theme,
    pub density: Density,
    pub lang: Lang,
    pub search: String,
    pub selection: HashSet<String>,
    pub focus: Option<usize>,
    pub last_click: Option<usize>,
    pub renaming: Option<RenameState>,
    pub modal: Option<Modal>,
    pub menu: Option<MenuState>,
    pub drag: Option<DragState>,
    pub data_dir: PathBuf,
    /// Accounts whose live browser bridge is currently connected. Edits on
    /// these accounts are pushed straight to `chrome.bookmarks`.
    pub live_connected: HashSet<String>,
    pub live_error: Option<String>,
    pub pending_sync: Vec<SyncRequest>,
    pub sync_tick: u64,
    /// Refresh profile identities and request browser snapshots after each scan.
    pub hints_epoch: u64,
    pub warnings: Vec<String>,
    pub warnings_dismissed: bool,
    pub history: Vec<HistEntry>,
    pub future: Vec<HistEntry>,
    pub toast: Option<Toast>,
    pub toast_expires: Option<Instant>,
    pub toast_seq: u64,
    pub backups: Vec<BackupInfo>,
    pub backups_error: Option<String>,
    pub search_focused: bool,
    pub fx_tick: u64,
    pub fx_js: String,
}

impl AppState {
    pub fn load() -> Self {
        let snapshot = service::load_workspace();
        Self::from_snapshot(snapshot)
    }

    pub fn from_snapshot(snapshot: WorkspaceSnapshot) -> Self {
        let accounts: Vec<AccountState> = snapshot
            .accounts
            .into_iter()
            .filter(|a| a.file.is_some() && a.error.is_none() && !a.read_only)
            .map(AccountState::new)
            .collect();
        let current = accounts
            .first()
            .map(|a| a.id().to_string())
            .unwrap_or_default();
        let mut tab_memory = HashMap::new();
        for account in &accounts {
            tab_memory
                .entry(account.loaded.info.browser)
                .or_insert_with(|| account.id().to_string());
        }
        let default_browser = accounts
            .first()
            .map(|a| a.loaded.info.browser)
            .unwrap_or(Browser::Chrome);
        let mut state = Self {
            accounts,
            current,
            rail_filter: default_browser,
            tab_memory,
            hide_empty_accounts: false,
            theme: Theme::Light,
            density: Density::Comfortable,
            lang: Lang::Zh,
            search: String::new(),
            selection: HashSet::new(),
            focus: None,
            last_click: None,
            renaming: None,
            modal: None,
            menu: None,
            drag: None,
            data_dir: snapshot.data_dir,
            live_connected: crate::live::connected_accounts(),
            live_error: crate::live::start_error(),
            pending_sync: Vec::new(),
            sync_tick: 0,
            hints_epoch: 1,
            warnings: snapshot.warnings,
            warnings_dismissed: false,
            history: Vec::new(),
            future: Vec::new(),
            toast: None,
            toast_expires: None,
            toast_seq: 0,
            backups: Vec::new(),
            backups_error: None,
            search_focused: false,
            fx_tick: 0,
            fx_js: String::new(),
        };
        state.set_backups(service::list_backups(&state.data_dir));
        state.ensure_expanded_for_view();
        state
    }

    // -- reactive side effects & preferences -----------------------------------

    pub fn after_render_js(&mut self, js: impl Into<String>) {
        self.fx_tick = self.fx_tick.wrapping_add(1);
        self.fx_js = js.into();
    }

    pub fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        };
        let t = self.theme.as_str();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-theme', '{t}'); }} catch (_) {{}}"
        ));
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn toggle_density(&mut self) {
        self.density = match self.density {
            Density::Comfortable => Density::Compact,
            Density::Compact => Density::Comfortable,
        };
        let d = self.density.as_str();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-density', '{d}'); }} catch (_) {{}}"
        ));
    }

    pub fn set_density(&mut self, density: Density) {
        self.density = density;
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        let code = lang.as_str();
        let title = lang.doc_title();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-lang', '{code}'); }} catch (_) {{}} document.title = '{title}';"
        ));
    }

    pub fn set_lang_silent(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn toggle_hide_empty_accounts(&mut self) {
        self.hide_empty_accounts = !self.hide_empty_accounts;
    }

    // -- toast / menu / modal helpers -----------------------------------------

    pub fn show_toast(
        &mut self,
        text: impl Into<String>,
        kind: ToastKind,
        action: Option<ToastAction>,
    ) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let ms = if action.is_some() { 5200 } else { 3200 };
        self.toast = Some(Toast {
            id: self.toast_seq,
            text: text.into(),
            kind,
            action,
        });
        self.toast_expires = Some(Instant::now() + Duration::from_millis(ms));
    }

    pub fn expire_toast_if_needed(&mut self) {
        if let Some(expires) = self.toast_expires {
            if Instant::now() >= expires {
                self.toast = None;
                self.toast_expires = None;
            }
        }
    }

    pub fn close_toast(&mut self) {
        self.toast = None;
        self.toast_expires = None;
    }

    pub fn toast_action(&mut self) {
        let action = self.toast.as_ref().and_then(|t| t.action);
        self.close_toast();
        match action {
            Some(ToastAction::Undo) => self.undo(),
            None => {}
        }
    }

    pub fn close_modal(&mut self) {
        self.modal = None;
        self.after_render_js(js_focus_root());
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    pub fn open_help(&mut self) {
        self.modal = Some(Modal::Help);
        self.menu = None;
        self.after_render_js(js_focus_modal());
    }

    pub fn open_sync_modal(&mut self) {
        self.modal = Some(Modal::Sync);
        self.menu = None;
        self.after_render_js(js_focus_modal());
    }

    // -- refresh / reload ------------------------------------------------------

    pub fn refresh_clicked(&mut self) {
        self.reload_now();
    }

    pub fn confirm_action(&mut self) {
        let Some(Modal::Confirm(dialog)) = self.modal.clone() else {
            return;
        };
        match dialog.action {
            ConfirmAction::ReplaceBookmarks(copy) => self.apply_copy(*copy),
            ConfirmAction::RestoreBackup(backup) => self.restore_backup(&backup),
        }
    }

    pub fn reload_now(&mut self) {
        if self.is_syncing() {
            self.show_toast(
                crate::i18n::tr(self.lang).live_syncing,
                ToastKind::Info,
                None,
            );
            return;
        }
        self.reload_snapshot(service::load_workspace());
    }

    fn reload_snapshot(&mut self, snapshot: WorkspaceSnapshot) {
        let previous_current = std::mem::take(&mut self.current);
        let previous_filter = self.rail_filter;
        let previous_theme = self.theme;
        let previous_density = self.density;
        let previous_lang = self.lang;
        let previous_hide_empty = self.hide_empty_accounts;
        let mut next = Self::from_snapshot(snapshot);
        // A live acknowledgement can precede Chromium's file flush. Never
        // replace a connected account with an older disk snapshot on rescan.
        for account in &mut next.accounts {
            let Some(old) = self.accounts.iter_mut().find(|a| a.id() == account.id()) else {
                continue;
            };
            if self.live_connected.contains(account.id())
                || next.live_connected.contains(account.id())
            {
                if old.loaded.info.bookmarks_path == account.loaded.info.bookmarks_path {
                    account.staged = old.staged.take();
                    account.loaded.file = old.loaded.file.take();
                    account.loaded.baseline_sha256 = old.loaded.baseline_sha256.take();
                    account.sync_problem = old.sync_problem.take();
                } else {
                    account.sync_problem = Some("书签目录已更改，请重新连接扩展。".into());
                }
            }
        }
        // The UI keeps the last observed ticks across workspace reloads.
        next.sync_tick = self.sync_tick;
        next.hints_epoch = self.hints_epoch.wrapping_add(1);
        next.fx_tick = self.fx_tick;
        next.theme = previous_theme;
        next.density = previous_density;
        next.lang = previous_lang;
        next.hide_empty_accounts = previous_hide_empty;
        next.rail_filter = previous_filter;
        if next.accounts.iter().any(|a| a.id() == previous_current) {
            next.current = previous_current;
            next.ensure_view_valid();
            next.ensure_expanded_for_view();
            next.sync_tab_to_current();
        } else if let Some(cur) = next.current_account() {
            next.rail_filter = cur.loaded.info.browser;
        }
        let count = next.accounts.len();
        *self = next;
        self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_root()));
        if count == 0 {
            self.show_toast("没有发现已加载账号。", ToastKind::Info, None);
        } else {
            self.show_toast(
                format!("已从 Chrome / Edge 重新加载 {count} 个账号。"),
                ToastKind::Success,
                None,
            );
        }
    }

    // -- menu helpers ----------------------------------------------------------

    pub fn open_new_menu(&mut self, x: f64, y: f64) {
        self.menu = Some(MenuState {
            kind: MenuKind::New,
            x,
            y,
        });
    }

    pub fn toggle_lang_menu(&mut self, x: f64, y: f64) {
        if matches!(
            self.menu.as_ref().map(|m| &m.kind),
            Some(MenuKind::Language)
        ) {
            self.menu = None;
        } else {
            self.menu = Some(MenuState {
                kind: MenuKind::Language,
                x,
                y,
            });
        }
    }

    pub fn toggle_top_more_menu(&mut self, x: f64, y: f64) {
        if matches!(self.menu.as_ref().map(|m| &m.kind), Some(MenuKind::TopMore)) {
            self.menu = None;
        } else {
            self.menu = Some(MenuState {
                kind: MenuKind::TopMore,
                x,
                y,
            });
        }
    }

    pub fn open_folder_menu(&mut self, folder_id: &str, x: f64, y: f64) {
        self.renaming = None;
        self.menu = Some(MenuState {
            kind: MenuKind::Folder(folder_id.to_string()),
            x,
            y,
        });
    }

    pub fn open_row_menu(&mut self, row_id: &str, x: f64, y: f64) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        let Some(pos) = rows.iter().position(|r| r.id == row_id) else {
            return;
        };
        if !self.selection.contains(row_id) {
            self.selection.clear();
            self.selection.insert(row_id.to_string());
            self.focus = Some(pos);
            self.last_click = Some(pos);
        }
        self.renaming = None;
        self.menu = Some(MenuState {
            kind: MenuKind::Row,
            x,
            y,
        });
    }

    pub fn menu_open_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 {
            let id = selected[0].id.clone();
            self.open_entry(&id);
        }
    }

    pub fn menu_rename_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 {
            let id = selected[0].id.clone();
            self.start_rename(&id);
        } else if selected.len() > 1 {
            self.show_toast("一次只能重命名一项。", ToastKind::Info, None);
        }
    }

    pub fn menu_edit_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 && !selected[0].is_folder {
            let id = selected[0].id.clone();
            self.open_edit_bookmark(&id);
        }
    }

    pub fn menu_delete_selected(&mut self) {
        self.menu = None;
        self.delete_selected();
    }
}
