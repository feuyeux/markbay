//! Load/save orchestration.
//!
//! Baselines and drafts share immutable trees until the first edit. This module
//! turns the browser directories into UI-safe snapshots and performs the only
//! operation allowed to touch real `Bookmarks` files: a guarded, backed-up,
//! read-back-verified save.

use std::path::{Path, PathBuf};
use std::{fs, io, sync::Arc};

use crate::fsutil::sha256_hex;

use crate::accounts::{default_browser_roots, discover_accounts, AccountInfo, BrowserRoots};
use crate::guard::{browser_running, BrowserRunning};
use crate::model::{BookmarksFile, Browser};

/// One loaded account. `file` is `None` when the account has no Bookmarks file
/// or when the file failed validation; `error` explains why.
#[derive(Debug, Clone)]
pub struct LoadedAccount {
    pub info: AccountInfo,
    pub file: Option<Arc<BookmarksFile>>,
    pub error: Option<String>,
    /// SHA-256 of the raw bytes that produced `file`. Used as the write baseline.
    pub baseline_sha256: Option<String>,
    pub read_only: bool,
}

impl LoadedAccount {
    pub fn save_target(&self, file: impl Into<Arc<BookmarksFile>>) -> SaveTarget {
        SaveTarget {
            account_id: self.info.id.clone(),
            browser: self.info.browser,
            bookmarks_path: self.info.bookmarks_path.clone(),
            baseline_sha256: self.baseline_sha256.clone(),
            base_file: self.file.clone(),
            file: file.into(),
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
    pub access_denied: Vec<Browser>,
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
    pub base_file: Option<Arc<BookmarksFile>>,
    /// MarkBay's staged tree to write (the semantic edits win over metadata).
    pub file: Arc<BookmarksFile>,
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
    /// Parsed tree whose encoding matched the disk readback. Callers must
    /// adopt this as both baseline and staged state so rebased metadata and
    /// `sync_metadata` are never lost on a subsequent save.
    pub saved_file: Option<BookmarksFile>,
    /// The change was written by the connected browser extension through
    /// `chrome.bookmarks`, not by replacing the Bookmarks file on disk.
    pub via_bridge: bool,
    pub error: Option<String>,
}

/// Load accounts and bookmarks from the system's Chrome / Edge user-data roots.
pub fn load_workspace() -> WorkspaceSnapshot {
    let roots = default_browser_roots();
    let data_dir = crate::fsutil::default_data_dir();
    load_workspace_from(&roots, &data_dir)
}

/// Load accounts and bookmarks from explicit roots (for tests or custom profiles).
pub fn load_workspace_from(roots: &BrowserRoots, data_dir: &Path) -> WorkspaceSnapshot {
    let discovery = discover_accounts(roots);
    let mut warnings = discovery.warnings;
    let accounts: Vec<_> = discovery.accounts.into_iter().map(load_account).collect();

    if accounts.is_empty() && discovery.access_denied.is_empty() {
        warnings.push(
            "没有发现 Chrome / Edge 已加载账号。请确认浏览器已安装并至少打开过一次。".to_string(),
        );
    }

    WorkspaceSnapshot {
        accounts,
        running: browser_running(),
        data_dir: data_dir.to_path_buf(),
        warnings,
        access_denied: discovery.access_denied,
    }
}

fn load_account(info: AccountInfo) -> LoadedAccount {
    let mut account = LoadedAccount {
        info,
        file: None,
        error: None,
        baseline_sha256: None,
        read_only: true,
    };
    if !account.info.has_bookmarks {
        return account;
    }
    let bytes = match fs::read(&account.info.bookmarks_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            account.error = Some(format!("无法读取书签文件：{err}"));
            return account;
        }
    };
    account.baseline_sha256 = Some(sha256_hex(&bytes));
    let parsed = std::str::from_utf8(&bytes)
        .map_err(|err| format!("书签文件不是有效 UTF-8：{err}"))
        .and_then(|text| {
            BookmarksFile::from_json_str(text).map_err(|err| format!("无法读取书签文件：{err}"))
        });
    match parsed {
        Ok(file) => {
            account.file = Some(file.into());
            account.read_only = false;
        }
        Err(err) => account.error = Some(err),
    }
    account
}

/// Save staged account files. Caller must pass a fresh `running` snapshot.
/// Returns one outcome per target; successful targets are independently
/// recorded, and one failed target never rolls back another.
pub fn save_targets(
    targets: &[SaveTarget],
    running: BrowserRunning,
    data_dir: &Path,
) -> Vec<SaveOutcome> {
    if targets.is_empty() {
        return Vec::new();
    }
    // Serialize cooperating MarkBay instances. The browser does not honor this lock.
    let _lock = match lock_saves(data_dir) {
        Ok(lock) => lock,
        Err(err) => {
            return targets
                .iter()
                .map(|t| failed(t, format!("无法获取保存锁：{err}"), None))
                .collect()
        }
    };
    let backup_root = data_dir.join("backups");
    targets
        .iter()
        .map(|target| save_one(target, running, &backup_root, browser_running))
        .collect()
}

fn lock_saves(data_dir: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(data_dir)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join("save.lock"))?;
    lock.try_lock()?;
    Ok(lock)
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

fn failed(
    target: &SaveTarget,
    error: impl Into<String>,
    backup_path: Option<PathBuf>,
) -> SaveOutcome {
    SaveOutcome {
        account_id: target.account_id.clone(),
        label: profile_label_from_target(target),
        ok: false,
        backup_path,
        new_baseline_sha256: None,
        rebased: false,
        saved_file: None,
        via_bridge: false,
        error: Some(error.into()),
    }
}

/// Guarded write of exactly one account. The only place in the codebase that
/// replaces a real `Bookmarks` file with newly encoded content.
fn save_one(
    target: &SaveTarget,
    running: BrowserRunning,
    backup_root: &Path,
    recheck: impl FnOnce() -> BrowserRunning,
) -> SaveOutcome {
    if running.is_running(target.browser) {
        return failed(
            target,
            format!(
                "{} 仍在运行。请先完全退出浏览器（含后台进程），再重试保存。",
                target.browser.label()
            ),
            None,
        );
    }
    if let Err(err) = check_disk_store(&target.bookmarks_path) {
        return failed(target, err.to_string(), None);
    }
    let current_bytes = match fs::read(&target.bookmarks_path) {
        Ok(bytes) => bytes,
        Err(err) => return failed(target, format!("无法读取当前 Bookmarks 文件：{err}"), None),
    };
    let current_hash = sha256_hex(&current_bytes);
    let rebased = target.baseline_sha256.as_deref() != Some(current_hash.as_str());
    if target.baseline_sha256.is_none() && target.base_file.is_none() {
        return failed(
            target,
            "该账号没有可用的读取基线，无法安全保存；请重新加载账号后再试。",
            None,
        );
    }
    let merged;
    let file_to_save = if rebased {
        // The browser usually rewrites Bookmarks when it closes (root names,
        // date_last_used, meta_info, sync_metadata, formatting, checksum…).
        // If the bookmark CONTENT is still the same as our load baseline, we
        // can safely re-apply MarkBay's semantic edits on top of the current
        // file, preserving all browser-owned metadata. If the browser/user
        // actually changed bookmark names/URLs/hierarchy while we edited, we
        // do not guess: fail closed and keep the unsaved draft.
        let current_file = std::str::from_utf8(&current_bytes)
            .ok()
            .and_then(|text| BookmarksFile::from_json_str(text).ok());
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
        merged = crate::ops::rebase_metadata(base_file, &target.file, &current_file);
        &merged
    } else {
        &target.file
    };

    // Encode + self-check before touching disk.
    let encoded = match file_to_save.encode_pretty() {
        Ok(text) => text,
        Err(err) => return failed(target, format!("生成书签文件失败：{err}"), None),
    };
    let saved_file = match BookmarksFile::from_json_str(&encoded) {
        Ok(parsed) => parsed,
        Err(err) => {
            return failed(
                target,
                format!("生成结果未通过自检，已取消写入：{err}"),
                None,
            )
        }
    };
    if rebased && !crate::ops::semantic_equal(&saved_file, &target.file) {
        return failed(
            target,
            "重放元数据后的书签内容与草稿不一致，已取消写入。",
            None,
        );
    }

    // Backup original bytes first.
    let backup = match crate::fsutil::backup_bytes(
        &target.bookmarks_path,
        backup_root,
        &current_bytes,
        current_hash,
    ) {
        Ok(info) => info,
        Err(err) => {
            return failed(
                target,
                format!("创建保存前备份失败，已取消写入：{err}"),
                None,
            )
        }
    };

    let path = &target.bookmarks_path;
    let result = crate::fsutil::atomic_write_checked(path, encoded.as_bytes(), || {
        if recheck().is_running(target.browser) {
            return Err(io::Error::other(format!(
                "{} 已重新启动",
                target.browser.label()
            )));
        }
        check_disk_store(path)?;
        if fs::read(path)? != current_bytes {
            return Err(io::Error::other("保存期间书签文件再次变化"));
        }
        Ok(())
    });
    if let Err(err) = result {
        return failed(
            target,
            format!("未替换书签文件：{err}"),
            Some(backup.backup_path),
        );
    }

    verify_saved(
        target,
        backup.backup_path,
        encoded.as_bytes(),
        saved_file,
        rebased,
    )
}

// Browser-owned backups and encrypted stores are never rewritten by MarkBay.
fn check_disk_store(path: &Path) -> io::Result<()> {
    for candidate in encrypted_candidates(path) {
        if candidate.try_exists()? {
            return Err(io::Error::other("检测到加密书签，请连接实时同步后再保存。"));
        }
    }
    if path.file_name().is_some_and(|name| name == "Bookmarks")
        && path.with_file_name("AccountBookmarks").try_exists()?
    {
        return Err(io::Error::other("账号书签目录已变化，请重新扫描账号。"));
    }
    Ok(())
}

pub fn encrypted_bookmarks_siblings(path: &Path) -> Vec<PathBuf> {
    encrypted_candidates(path)
        .into_iter()
        .filter(|p| p.is_file())
        .collect()
}

fn encrypted_candidates(bookmarks_path: &Path) -> Vec<PathBuf> {
    let Some(parent) = bookmarks_path.parent() else {
        return Vec::new();
    };
    let Some(name) = bookmarks_path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let candidates: &[&str] = match name {
        "AccountBookmarks" => &[
            "EncryptedAccountBookmarks2",
            "EncryptedAccountBookmarks2.bak",
            "EncryptedAccountBookmarks",
            "EncryptedAccountBookmarks.bak",
        ],
        "Bookmarks" => &[
            "EncryptedBookmarks2",
            "EncryptedBookmarks2.bak",
            "EncryptedBookmarks",
            "EncryptedBookmarks.bak",
        ],
        _ => return Vec::new(),
    };
    candidates.iter().map(|file| parent.join(file)).collect()
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "verify_saved carries the rebased outcome flag already computed by save_one; an enum here would only rename a single boolean state."
)]
fn verify_saved(
    target: &SaveTarget,
    backup_path: PathBuf,
    encoded: &[u8],
    saved_file: BookmarksFile,
    rebased: bool,
) -> SaveOutcome {
    // Another writer may own the new contents. Never overwrite an unverified version.
    if fs::read(&target.bookmarks_path).as_deref().ok() != Some(encoded) {
        return failed(
            target,
            "回读校验失败，磁盘内容未确认。已保留备份与草稿，请检查当前文件后再决定是否恢复。",
            Some(backup_path),
        );
    }

    let new_baseline = sha256_hex(encoded);
    SaveOutcome {
        account_id: target.account_id.clone(),
        label: profile_label_from_target(target),
        ok: true,
        backup_path: Some(backup_path),
        new_baseline_sha256: Some(new_baseline),
        rebased,
        saved_file: Some(saved_file),
        via_bridge: false,
        error: None,
    }
}

/// Chrome can defer its disk write beyond an acknowledgement. Preserve raw
/// bytes where possible, otherwise back up the last confirmed live contents.
pub fn backup_live_baseline(
    path: &Path,
    data_dir: &Path,
    base: &BookmarksFile,
) -> io::Result<crate::fsutil::BackupInfo> {
    let disk = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    let snapshot = match disk {
        Some(text)
            if BookmarksFile::from_json_str(&text)
                .is_ok_and(|f| crate::ops::semantic_equal(&f, base)) =>
        {
            text
        }
        _ => base.encode_pretty().map_err(io::Error::other)?,
    };
    let bytes = snapshot.as_bytes();
    crate::fsutil::backup_bytes(path, &data_dir.join("backups"), bytes, sha256_hex(bytes))
}

/// List save backups (newest first) for the UI's "备份与恢复" dialog.
pub fn list_backups(data_dir: &Path) -> Result<Vec<crate::fsutil::BackupInfo>, String> {
    crate::fsutil::list_backups(&data_dir.join("backups")).map_err(|e| e.to_string())
}

/// Load a saved snapshot into an editable tree. The UI can place it into the
/// account's staged state; writing it back still goes through `save_targets`.
pub fn load_backup_snapshot(backup: &crate::fsutil::BackupInfo) -> Result<BookmarksFile, String> {
    let bytes =
        crate::fsutil::verified_snapshot(backup).map_err(|e| format!("无法读取备份文件：{e}"))?;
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
            bookmarks_path: path,
            baseline_sha256: Some(baseline_sha),
            base_file: Some(baseline.into()),
            file: staged.into(),
        };

        let outcome = save_one(
            &target,
            BrowserRunning::default(),
            &data_dir,
            BrowserRunning::default,
        );
        assert!(outcome.ok, "error: {:?}", outcome.error);
        assert!(outcome.rebased);

        let saved = outcome.saved_file.as_ref().expect("saved_file returned");
        assert_eq!(saved.roots.bookmark_bar.name, "书签栏");
        assert_eq!(saved.sync_metadata.as_deref(), Some("sync-meta-v2"));
        assert_eq!(
            saved.roots.extra.get("root_extra"),
            Some(&serde_json::json!(42))
        );
        assert_eq!(
            saved.roots.bookmark_bar.children[0].guid,
            "00000000-0000-4000-a000-000000000099"
        );
        assert_eq!(saved.roots.bookmark_bar.children[0].date_last_used, None);
    }

    fn test_target(dir: &Path) -> SaveTarget {
        let path = dir.join("Bookmarks");
        let file = sample_file(
            "Bar",
            "https://example.org/",
            "00000000-0000-4000-a000-000000000004",
        );
        let original = file.encode_pretty().unwrap();
        fs::write(&path, &original).unwrap();
        SaveTarget {
            account_id: "test".into(),
            browser: Browser::Chrome,
            bookmarks_path: path,
            baseline_sha256: Some(sha256_hex(original.as_bytes())),
            base_file: Some(file.clone().into()),
            file: file.into(),
        }
    }

    #[test]
    fn replaced_account_saves_all_roots_and_backs_up_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut target = test_target(dir.path());
        let original = fs::read(&target.bookmarks_path).unwrap();
        let mut source = sample_file(
            "Favorites bar",
            "https://new.example/",
            &crate::ops::new_guid(),
        );
        let link = source.roots.bookmark_bar.children.remove(0);
        source.roots.synced.children.push(BookmarkNode::folder(
            "5",
            crate::ops::new_guid(),
            "Mobile folder",
            vec![link],
        ));
        source.roots.other.children.push(BookmarkNode::folder(
            "6",
            crate::ops::new_guid(),
            "Empty",
            vec![],
        ));
        crate::ops::TreeCopy::Replace
            .apply(Arc::make_mut(&mut target.file), &source)
            .unwrap();
        let outcome = save_one(
            &target,
            BrowserRunning::default(),
            &dir.path().join("backups"),
            BrowserRunning::default,
        );
        assert!(outcome.ok, "{:?}", outcome.error);
        let saved =
            BookmarksFile::from_json_str(&fs::read_to_string(&target.bookmarks_path).unwrap())
                .unwrap();
        assert!(crate::ops::semantic_equal(&saved, &source));
        assert_eq!(saved.roots.bookmark_bar.name, "Bar");
        assert_eq!(fs::read(outcome.backup_path.unwrap()).unwrap(), original);
    }

    #[test]
    fn live_backup_uses_verified_tree_when_disk_is_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = test_target(dir.path());
        let mut updated = (*target.file).clone();
        updated.roots.bookmark_bar.children.clear();
        let backup = backup_live_baseline(&target.bookmarks_path, dir.path(), &updated).unwrap();
        assert!(crate::ops::semantic_equal(
            &load_backup_snapshot(&backup).unwrap(),
            &updated
        ));
    }

    #[test]
    fn disk_saves_preserve_browser_backups_and_refuse_encrypted_stores() {
        let dir = tempfile::tempdir().unwrap();
        let target = test_target(dir.path());
        let bak = dir.path().join("Bookmarks.bak");
        fs::write(&bak, b"prior backup").unwrap();
        let save = || {
            save_one(
                &target,
                BrowserRunning::default(),
                &dir.path().join("backups"),
                BrowserRunning::default,
            )
        };
        assert!(save().ok);
        assert_eq!(fs::read(&bak).unwrap(), b"prior backup");
        let original = fs::read(&target.bookmarks_path).unwrap();
        for name in [
            "EncryptedBookmarks2",
            "EncryptedBookmarks.bak",
            "AccountBookmarks",
        ] {
            let path = dir.path().join(name);
            fs::write(&path, b"independent").unwrap();
            assert!(!save().ok);
            assert_eq!(fs::read(&target.bookmarks_path).unwrap(), original);
            assert_eq!(fs::read(&path).unwrap(), b"independent");
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn concurrent_saves_are_rejected_until_lock_is_released() {
        let dir = tempfile::tempdir().unwrap();
        let target = test_target(dir.path());
        let lock = lock_saves(dir.path()).unwrap();
        let results = save_targets(&[target], BrowserRunning::default(), dir.path());
        assert!(results[0].error.as_deref().unwrap().contains("保存锁"));
        assert!(!dir.path().join("backups").exists());
        drop(lock);
        lock_saves(dir.path()).unwrap();
    }

    #[test]
    fn failed_readback_preserves_external_change_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let target = test_target(dir.path());
        let path = &target.bookmarks_path;
        let encoded = fs::read(path).unwrap();
        let backup = crate::fsutil::backup_bookmarks(path, &dir.path().join("backups")).unwrap();
        fs::write(path, b"external change").unwrap();
        let result = verify_saved(
            &target,
            backup.backup_path,
            &encoded,
            (*target.file).clone(),
            false,
        );
        assert!(!result.ok);
        assert!(result.new_baseline_sha256.is_none());
        assert_eq!(fs::read(path).unwrap(), b"external change");
        assert_eq!(fs::read(result.backup_path.unwrap()).unwrap(), encoded);
    }

    #[test]
    fn late_changes_or_browser_restart_cancel_replacement() {
        for restart in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut target = test_target(dir.path());
            let path = &target.bookmarks_path;
            let original = fs::read(path).unwrap();
            Arc::make_mut(&mut target.file)
                .roots
                .bookmark_bar
                .children
                .clear();
            let outcome = save_one(
                &target,
                BrowserRunning::default(),
                &dir.path().join("backups"),
                || {
                    if !restart {
                        fs::write(path, b"external change").unwrap();
                    }
                    BrowserRunning {
                        chrome: restart,
                        edge: false,
                    }
                },
            );
            assert!(!outcome.ok);
            assert_eq!(fs::read(outcome.backup_path.unwrap()).unwrap(), original);
            assert_eq!(
                fs::read(path).unwrap(),
                if restart {
                    original
                } else {
                    b"external change".to_vec()
                }
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn restore_rejects_damaged_snapshots_and_changed_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let target = test_target(dir.path());
        let backup =
            crate::fsutil::backup_bookmarks(&target.bookmarks_path, &dir.path().join("backups"))
                .unwrap();
        let original = fs::read(&backup.backup_path).unwrap();
        load_backup_snapshot(&backup).unwrap();
        for changed in [
            String::from_utf8_lossy(&original)
                .replace("example.org", "example.net")
                .into_bytes(),
            [original.as_slice(), b" "].concat(),
        ] {
            fs::write(&backup.backup_path, changed).unwrap();
            assert!(load_backup_snapshot(&backup).unwrap_err().contains("清单"));
        }
        fs::write(&backup.backup_path, original).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&backup.manifest_path).unwrap()).unwrap();
        manifest["sha256"] = "wrong".into();
        fs::write(&backup.manifest_path, manifest.to_string()).unwrap();
        assert!(load_backup_snapshot(&backup).is_err());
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
