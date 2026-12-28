use super::*;
use markbay_core::live_bridge::{file_semantic_digest, merge_live_into_file, ScopeSnapshots};

impl AppState {
    // -- live sync & backups ---------------------------------------------------

    pub(super) fn queue_live_sync(&mut self, account_idx: usize, backup_policy: BackupPolicy) {
        let Some(account) = self.accounts.get_mut(account_idx) else {
            return;
        };
        let Some(desired) = account.staged.clone() else {
            return;
        };
        account.edit_seq = account.edit_seq.wrapping_add(1);
        account.syncing = true;
        let account_id = account.id().to_string();
        let req = SyncRequest {
            account_id: account_id.clone(),
            browser: account.loaded.info.browser,
            edit_seq: account.edit_seq,
            scope: crate::live::scope_for(account),
            bookmarks_path: account.loaded.info.bookmarks_path.clone(),
            baseline_sha256: account.loaded.baseline_sha256.clone(),
            base_file: account.loaded.file.clone(),
            desired,
            backup_policy,
        };
        if let Some(existing) = self
            .pending_sync
            .iter_mut()
            .find(|item| item.account_id == account_id)
        {
            let merged_policy = if existing.backup_policy == BackupPolicy::Always
                || req.backup_policy == BackupPolicy::Always
            {
                BackupPolicy::Always
            } else {
                BackupPolicy::Throttled
            };
            *existing = SyncRequest {
                backup_policy: merged_policy,
                ..req
            };
        } else {
            self.pending_sync.push(req);
        }
        self.sync_tick = self.sync_tick.wrapping_add(1);
    }

    pub fn take_pending_sync(&mut self) -> Vec<SyncRequest> {
        std::mem::take(&mut self.pending_sync)
    }

    pub fn finish_live_sync(
        &mut self,
        account_id: &str,
        edit_seq: u64,
        result: Result<(BookmarksFile, Option<String>), String>,
    ) {
        let Some(i) = self.account_idx(account_id) else {
            return;
        };
        if self.accounts[i].edit_seq != edit_seq {
            return;
        }
        self.accounts[i].syncing = false;
        match result {
            Ok((merged, new_baseline)) => {
                let arc = Arc::new(merged);
                self.accounts[i].staged = Some(Arc::clone(&arc));
                self.accounts[i].loaded.file = Some(arc);
                if new_baseline.is_some() {
                    self.accounts[i].loaded.baseline_sha256 = new_baseline;
                }
                self.hints_epoch = self.hints_epoch.wrapping_add(1);
                if account_id == self.current {
                    self.ensure_view_valid();
                }
            }
            Err(err) => {
                self.accounts[i].staged = self.accounts[i].loaded.file.clone();
                if account_id == self.current {
                    self.selection.clear();
                    self.focus = None;
                    self.last_click = None;
                    self.renaming = None;
                    self.ensure_view_valid();
                }
                self.show_toast(
                    format!("同步到浏览器失败，已恢复原状态：{err}"),
                    ToastKind::Error,
                    None,
                );
            }
        }
    }

    pub fn apply_remote_snapshot(&mut self, account_id: &str, scopes: &ScopeSnapshots) {
        let Some(i) = self.account_idx(account_id) else {
            return;
        };
        if self.accounts[i].syncing
            || self
                .pending_sync
                .iter()
                .any(|req| req.account_id == account_id)
        {
            return;
        }
        let scope = crate::live::scope_for(&self.accounts[i]);
        let Some(live_roots) = scopes.select(scope) else {
            return;
        };
        let merged = merge_live_into_file(
            self.accounts[i].loaded.file.as_deref(),
            self.accounts[i].staged.as_deref(),
            live_roots,
        );
        if merged.validate().is_err() {
            return;
        }
        let next_digest = file_semantic_digest(&merged);
        let cur_digest = self.accounts[i].staged.as_deref().map(file_semantic_digest);
        if cur_digest.as_deref() == Some(next_digest.as_str()) {
            return;
        }
        let arc = Arc::new(merged);
        self.accounts[i].loaded.file = Some(Arc::clone(&arc));
        self.accounts[i].staged = Some(arc);
        self.hints_epoch = self.hints_epoch.wrapping_add(1);
        if account_id == self.current {
            self.ensure_view_valid();
        }
    }

    pub fn set_backups(&mut self, result: Result<Vec<BackupInfo>, String>) {
        match result {
            Ok(list) => {
                self.backups = list;
                self.backups_error = None;
            }
            Err(err) => {
                self.backups.clear();
                self.backups_error = Some(err);
            }
        }
    }

    pub fn open_backups(&mut self) {
        self.menu = None;
        self.set_backups(service::list_backups(&self.data_dir));
        self.modal = Some(Modal::Backups(BackupsDialog { error: None }));
        self.after_render_js(js_focus_modal());
    }

    pub fn backups_reload(&mut self) {
        self.set_backups(service::list_backups(&self.data_dir));
        if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
            dialog.error = None;
        }
    }

    pub fn restore_backup(&mut self, backup_index: usize) {
        let Some(backup) = self.backups.get(backup_index).cloned() else {
            if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                dialog.error = Some("找不到这条备份，请重新载入备份列表。".to_string());
            }
            return;
        };
        let snapshot = match service::load_backup_snapshot(&backup) {
            Ok(file) => file,
            Err(err) => {
                if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                    dialog.error = Some(format!("无法载入这条备份：{err}"));
                }
                return;
            }
        };
        let Some(i) = self.accounts.iter().position(|a| {
            self.is_account_editable(a)
                && same_path(&a.loaded.info.bookmarks_path, &backup.source_path)
        }) else {
            if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                dialog.error = Some("没有找到与这条备份对应的账号。".to_string());
            }
            return;
        };
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(snapshot.into());
        self.push_history(vec![(self.accounts[i].id().to_string(), before)]);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.queue_live_sync(i, BackupPolicy::Always);
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        self.show_toast(
            format!("已将备份恢复并实时同步到 {label}。"),
            ToastKind::Success,
            Some(ToastAction::Undo),
        );
    }
}
