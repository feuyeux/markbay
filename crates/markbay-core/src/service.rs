//! Load/save orchestration. Owned by lead.
//!
//! The UI deliberately holds its own staged `BookmarksFile` clones. This module
//! turns the browser directories into UI-safe snapshots and performs the only
//! operation allowed to touch real `Bookmarks` files: a guarded, backed-up,
//! read-back-verified save.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::accounts::{default_browser_roots, discover_accounts, AccountInfo, BrowserRoots};
use crate::guard::{browser_running, BrowserRunning};
use crate::model::{BookmarksFile, Browser};

/// One loaded account. `file` is `None` when the account has no Bookmarks file
/// or when the file failed validation; `error` explains why.
#[derive(Debug, Clone)]
pub struct LoadedAccount {
    pub info: AccountInfo,
    pub file: Option<BookmarksFile>,
    pub error: Option<String>,
    /// SHA-256 of the raw bytes that produced `file`. Used as the write baseline.
    pub baseline_sha256: Option<String>,
    pub read_only: bool,
}

impl LoadedAccount {
    pub fn save_target(&self, file: BookmarksFile) -> SaveTarget {
        SaveTarget {
            account_id: self.info.id.clone(),
            browser: self.info.browser,
            bookmarks_path: self.info.bookmarks_path.clone(),
            baseline_sha256: self.baseline_sha256.clone(),
            base_file: self.file.clone(),
            file,
        }
    }
}

/// Everything the UI needs after a scan.
#[derive(Debug, Clone)]
pub struct WorkspaceSnapshot {
    pub accounts: Vec<LoadedAccount>,
    pub running: BrowserRunning,
    pub data_dir: PathBuf,
    pub warnings: Vec<String>,
}

/// One account's staged file to persist.
#[derive(Debug, Clone)]
pub struct SaveTarget {
    pub account_id: String,
    pub browser: Browser,
    pub bookmarks_path: PathBuf,
    pub baseline_sha256: Option<String>,
    /// The parsed tree that produced `baseline_sha256`, used to recognize and
    /// safely replay metadata-only rewrites made by the browser while the app
    /// was open. `None` means legacy/external target: mismatches fail closed.
    pub base_file: Option<BookmarksFile>,
    /// MarkBay's staged tree to write (the semantic edits win over metadata).
    pub file: BookmarksFile,
}

/// Per-account result of a save attempt. Never auto-retried.
#[derive(Debug, Clone)]
pub struct SaveOutcome {
    pub account_id: String,
    pub label: String,
    pub ok: bool,
    pub backup_path: Option<PathBuf>,
    pub new_baseline_sha256: Option<String>,
    /// True when the current file had been rewritten by the browser with only
    /// metadata/formatting changes, and MarkBay re-applied its edits on top
    /// of that current file before writing.
    pub rebased: bool,
    /// Verified tree read back from disk after a successful save. Callers must
    /// adopt this as both baseline and staged state so rebased metadata and
    /// `sync_metadata` are never lost on a subsequent save.
    pub saved_file: Option<BookmarksFile>,
    pub error: Option<String>,
}

/// Load accounts and bookmarks from the system's Chrome / Edge user-data roots.
pub fn load_workspace() -> WorkspaceSnapshot {
    let roots = default_browser_roots();
    let data_dir = crate::fsutil::default_data_dir();
    load_workspace_from(&roots, &data_dir)
}

/// Load accounts and bookmarks from explicit roots (for tests or custom profiles).
pub fn load_workspace_from(_roots: &BrowserRoots, _data_dir: &Path) -> WorkspaceSnapshot {
    let discovery = discover_accounts(_roots);
    let mut accounts = Vec::with_capacity(discovery.accounts.len());
    let mut warnings = discovery.warnings;

    for info in discovery.accounts {
        if !info.has_bookmarks {
            accounts.push(LoadedAccount {
                info,
                file: None,
                error: None,
                baseline_sha256: None,
                read_only: true,
            });
            continue;
        }
        match fs::read(&info.bookmarks_path) {
            Ok(bytes) => {
                let baseline = sha256_hex(&bytes);
                match String::from_utf8(bytes) {
                    Ok(text) => match BookmarksFile::from_json_str(&text) {
                        Ok(file) => accounts.push(LoadedAccount {
                            info,
                            file: Some(file),
                            error: None,
                            baseline_sha256: Some(baseline),
                            read_only: false,
                        }),
                        Err(err) => accounts.push(LoadedAccount {
                            info,
                            file: None,
                            error: Some(format!("无法读取书签文件：{err}")),
                            baseline_sha256: Some(baseline),
                            read_only: true,
                        }),
                    },
                    Err(err) => accounts.push(LoadedAccount {
                        info,
                        file: None,
                        error: Some(format!("书签文件不是有效 UTF-8：{err}")),
                        baseline_sha256: Some(baseline),
                        read_only: true,
                    }),
                }
            }
            Err(err) => accounts.push(LoadedAccount {
                info,
                file: None,
                error: Some(format!("无法读取书签文件：{err}")),
                baseline_sha256: None,
                read_only: true,
            }),
        }
    }

    if accounts.is_empty() {
        warnings.push("没有发现 Chrome / Edge 已加载账号。请确认浏览器已安装并至少打开过一次。".to_string());
    }

    WorkspaceSnapshot {
        accounts,
        running: browser_running(),
        data_dir: _data_dir.to_path_buf(),
        warnings,
    }
}

/// Save staged account files. Caller must pass a fresh `running` snapshot.
/// Returns one outcome per target; successful targets are independently
/// recorded, and one failed target never rolls back another.
pub fn save_targets(targets: &[SaveTarget], running: BrowserRunning, data_dir: &Path) -> Vec<SaveOutcome> {
    let backup_root = data_dir.join("backups");
    targets
        .iter()
        .enumerate()
        .map(|(idx, target)| {
            let effective_running = if idx == 0 {
                running
            } else {
                let fresh = browser_running();
                BrowserRunning {
                    chrome: running.chrome || fresh.chrome,
                    edge: running.edge || fresh.edge,
                }
            };
            save_one(target, effective_running, &backup_root)
        })
        .collect()
}

fn profile_label_from_target(target: &SaveTarget) -> String {
    let profile = target
        .bookmarks_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("profile");
    format!("{} · {}", target.browser.label(), profile)
}

fn failed(target: &SaveTarget, error: impl Into<String>, backup_path: Option<PathBuf>) -> SaveOutcome {
    SaveOutcome {
        account_id: target.account_id.clone(),
        label: profile_label_from_target(target),
        ok: false,
        backup_path,
        new_baseline_sha256: None,
        rebased: false,
        saved_file: None,
        error: Some(error.into()),
    }
}

/// Guarded write of exactly one account. The only place in the codebase that
/// replaces a real `Bookmarks` file with newly encoded content.
fn save_one(target: &SaveTarget, running: BrowserRunning, backup_root: &Path) -> SaveOutcome {
    if running.is_running(target.browser) {
        return failed(
            target,
            format!("{} 仍在运行。请先完全退出浏览器（含后台进程），再重试保存。", target.browser.label()),
            None,
        );
    }
    let Some(baseline) = target.baseline_sha256.as_deref() else {
        return failed(target, "该账号没有可用的读取基线，无法安全保存；请重新加载账号后再试。", None);
    };
    let current_bytes = match fs::read(&target.bookmarks_path) {
        Ok(bytes) => bytes,
        Err(err) => return failed(target, format!("无法读取当前 Bookmarks 文件：{err}"), None),
    };
    let current_hash = sha256_hex(&current_bytes);
    let mut file_to_save = target.file.clone();
    let mut rebased = false;
    if current_hash != baseline {
        // The browser usually rewrites Bookmarks when it closes (root names,
        // date_last_used, meta_info, sync_metadata, formatting, checksum…).
        // If the bookmark CONTENT is still the same as our load baseline, we
        // can safely re-apply MarkBay's semantic edits on top of the current
        // file, preserving all browser-owned metadata. If the browser/user
        // actually changed bookmark names/URLs/hierarchy while we edited, we
        // do not guess: fail closed and keep the unsaved draft.
        let current_file = String::from_utf8(current_bytes.clone())
            .ok()
            .and_then(|text| BookmarksFile::from_json_str(&text).ok());
        let Some(current_file) = current_file else {
            return failed(
                target,
                "文件在编辑期间发生了变化，且当前内容无法通过校验；本次没有写入，未保存更改仍保留。请重新加载该账号后再整理。",
                None,
            );
        };
        let Some(base_file) = target.base_file.as_ref() else {
            return failed(
                target,
                "文件在编辑期间发生了变化，但本次没有可用于重放的读取基线；本次没有写入。请重新加载该账号后再整理。",
                None,
            );
        };
        if !crate::ops::semantic_equal(base_file, &current_file) {
            return failed(
                target,
                "文件在编辑期间被浏览器或其它程序改动了书签内容（新增、删除、改名、移动等）。当前版本不会猜测合并；本次没有写入，未保存更改仍保留。请先重新加载该账号，再重新整理。",
                None,
            );
        }
        file_to_save = crate::ops::rebase_metadata(base_file, &file_to_save, &current_file);
        rebased = true;
    }

    // Encode + self-check before touching disk.
    let encoded = match file_to_save.encode_pretty() {
        Ok(text) => text,
        Err(err) => return failed(target, format!("生成书签文件失败：{err}"), None),
    };
    match BookmarksFile::from_json_str(&encoded) {
        Ok(parsed) => {
            if rebased && !crate::ops::semantic_equal(&parsed, &target.file) {
                return failed(
                    target,
                    "重放浏览器元数据后的书签内容与草稿不一致，已取消写入；未保存更改仍保留。",
                    None,
                );
            }
        }
        Err(err) => return failed(target, format!("生成结果未通过自检，已取消写入：{err}"), None),
    }

    // Backup original bytes first.
    let backup = match crate::fsutil::backup_bookmarks(&target.bookmarks_path, backup_root) {
        Ok(info) => info,
        Err(err) => return failed(target, format!("创建保存前备份失败，已取消写入：{err}"), None),
    };

    if let Err(err) = crate::fsutil::atomic_write(&target.bookmarks_path, encoded.as_bytes()) {
        return failed(
            target,
            format!("写入 Bookmarks 文件失败，原始文件未被替换：{err}"),
            Some(backup.backup_path.clone()),
        );
    }

    // Read back and verify the actual bytes written to disk. If this fails and
    // the browser is still closed, restore the exact backup bytes; never retry blindly.
    let readback = fs::read(&target.bookmarks_path);
    let verified_file = match &readback {
        Ok(bytes) if bytes.as_slice() == encoded.as_bytes() => {
            std::str::from_utf8(bytes)
                .ok()
                .and_then(|text| BookmarksFile::from_json_str(text).ok())
        }
        _ => None,
    };
    let Some(saved_file) = verified_file else {
        let mut message = "写入后的回读校验失败。没有自动重试，请检查备份并使用恢复。".to_string();
        let still_closed = !crate::guard::browser_running().is_running(target.browser);
        if still_closed {
            if let Ok(backup_bytes) = backup_snapshot_bytes(&backup) {
                match crate::fsutil::atomic_write(&target.bookmarks_path, &backup_bytes) {
                    Ok(()) => message.push_str(" 已尝试从备份恢复原始文件；请核对后再重试。"),
                    Err(restore_err) => {
                        message.push_str(&format!(" 自动恢复也失败：{restore_err}。请手动使用备份。"))
                    }
                }
            }
        } else {
            message.push_str(" 浏览器已被重新打开，未尝试自动恢复；请先关闭浏览器再使用备份。");
        }
        return failed(target, message, Some(backup.backup_path.clone()));
    };

    let new_baseline = sha256_hex(encoded.as_bytes());
    SaveOutcome {
        account_id: target.account_id.clone(),
        label: profile_label_from_target(target),
        ok: true,
        backup_path: Some(backup.backup_path.clone()),
        new_baseline_sha256: Some(new_baseline),
        rebased,
        saved_file: Some(saved_file),
        error: None,
    }
}

/// Read the raw bytes stored in a backup. Prefer `backup_path` when it points
/// at the snapshot file; tolerate a directory layout by looking for a common
/// snapshot filename.
fn backup_snapshot_bytes(backup: &crate::fsutil::BackupInfo) -> std::io::Result<Vec<u8>> {
    if backup.backup_path.is_file() {
        return fs::read(&backup.backup_path);
    }
    for name in ["AccountBookmarks", "Bookmarks", "Bookmarks.raw", "bookmarks.json"] {
        let candidate = backup.backup_path.join(name);
        if candidate.is_file() {
            return fs::read(candidate);
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::NotFound, "backup snapshot file not found"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// List save backups (newest first) for the UI's "备份与恢复" dialog.
pub fn list_backups(data_dir: &Path) -> Result<Vec<crate::fsutil::BackupInfo>, String> {
    crate::fsutil::list_backups(&data_dir.join("backups")).map_err(|e| e.to_string())
}

/// Load a saved snapshot into an editable tree. The UI can place it into the
/// account's staged state; writing it back still goes through `save_targets`.
pub fn load_backup_snapshot(backup: &crate::fsutil::BackupInfo) -> Result<BookmarksFile, String> {
    let bytes = backup_snapshot_bytes(backup).map_err(|e| format!("无法读取备份文件：{e}"))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("备份不是有效 UTF-8：{e}"))?;
    BookmarksFile::from_json_str(&text).map_err(|e| format!("备份文件校验失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BookmarkNode, BookmarkRoots};

    fn sample_file(root_name: &str, child_url: &str, child_guid: &str) -> BookmarksFile {
        BookmarksFile {
            version: 1,
            roots: BookmarkRoots {
                bookmark_bar: BookmarkNode::folder(
                    "1",
                    "00000000-0000-4000-a000-000000000001",
                    root_name,
                    vec![BookmarkNode::link("4", child_guid, "Item", child_url)],
                ),
                other: BookmarkNode::folder(
                    "2",
                    "00000000-0000-4000-a000-000000000002",
                    "Other",
                    vec![],
                ),
                synced: BookmarkNode::folder(
                    "3",
                    "00000000-0000-4000-a000-000000000003",
                    "Mobile",
                    vec![],
                ),
                extra: Default::default(),
            },
            checksum: String::new(),
            checksum_sha256: None,
            sync_metadata: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn save_one_rebases_and_returns_verified_saved_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let path = tmp.path().join("Bookmarks");
        let data_dir = tmp.path().join("data");

        let baseline = sample_file(
            "Bookmarks bar",
            "https://example.com/",
            "00000000-0000-4000-a000-000000000004",
        );
        let baseline_json = baseline.encode_pretty().unwrap();
        fs::write(&path, baseline_json.as_bytes()).unwrap();
        let baseline_sha = sha256_hex(baseline_json.as_bytes());

        // Browser rewrites metadata only (localized root name, roots.extra, sync_metadata).
        let mut current = baseline.clone();
        current.roots.bookmark_bar.name = "书签栏".to_string();
        current
            .roots
            .extra
            .insert("root_extra".into(), serde_json::json!(42));
        current.sync_metadata = Some("sync-meta-v2".to_string());
        current.roots.bookmark_bar.children[0].date_last_used = Some("555".to_string());
        fs::write(&path, current.encode_pretty().unwrap().as_bytes()).unwrap();

        // User deletes id=4 and inserts a new link reusing id=4.
        let staged = sample_file(
            "Bookmarks bar",
            "https://new.example/",
            "00000000-0000-4000-a000-000000000099",
        );
        let target = SaveTarget {
            account_id: "chrome:Default".to_string(),
            browser: Browser::Chrome,
            bookmarks_path: path.clone(),
            baseline_sha256: Some(baseline_sha),
            base_file: Some(baseline),
            file: staged,
        };

        let outcomes = save_targets(&[target], BrowserRunning::default(), &data_dir);
        assert_eq!(outcomes.len(), 1);
        let outcome = &outcomes[0];
        assert!(outcome.ok, "error: {:?}", outcome.error);
        assert!(outcome.rebased);

        let saved = outcome.saved_file.as_ref().expect("saved_file returned");
        assert_eq!(saved.roots.bookmark_bar.name, "书签栏");
        assert_eq!(saved.sync_metadata.as_deref(), Some("sync-meta-v2"));
        assert_eq!(saved.roots.extra.get("root_extra"), Some(&serde_json::json!(42)));
        assert_eq!(
            saved.roots.bookmark_bar.children[0].guid,
            "00000000-0000-4000-a000-000000000099"
        );
        assert_eq!(saved.roots.bookmark_bar.children[0].date_last_used, None);
    }

    #[test]
    fn list_backups_reports_io_error_instead_of_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let data_dir = tmp.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        // Create a file where the `backups` directory should be so read_dir errors.
        fs::write(data_dir.join("backups"), b"not a directory").unwrap();
        assert!(list_backups(&data_dir).is_err());
    }
}
