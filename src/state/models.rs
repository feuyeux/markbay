//! Pure UI preference, toast, drag-drop, modal, and menu data models.

use std::path::PathBuf;
use std::sync::Arc;

use markbay_core::fsutil::BackupInfo;
use markbay_core::live_bridge::BookmarkScope;
use markbay_core::model::{BookmarksFile, Browser};

use super::{CopyDialog, FolderOption};
use crate::live::BackupPolicy;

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

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ToastAction {
    Undo,
    SetupAccount(String),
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
    pub hover_account: Option<String>,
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
    pub folder_id: String,
    pub original_folder_id: String,
    pub options: Vec<FolderOption>,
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
    RestoreBackup {
        backup: Box<BackupInfo>,
        account_id: String,
        expected: Arc<BookmarksFile>,
    },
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
