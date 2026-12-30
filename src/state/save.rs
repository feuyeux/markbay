use super::*;
use markbay_core::live_bridge::{merge_live_into_file, ScopeSnapshots};

impl AppState {
    // -- live sync & backups ---------------------------------------------------

    pub(super) fn queue_live_sync(&mut self, account_idx: usize, backup_policy: BackupPolicy) {
        let Some(account) = self.accounts.get_mut(account_idx) else {
            return;
        };
        let Some(desired) = account.staged.as_ref().map(Arc::clone) else {
            return;
        };
        account.edit_seq = account.edit_seq.wrapping_add(1);
        let req = SyncRequest {
            account_id: account.id().to_string(),
            browser: account.loaded.info.browser,
            edit_seq: account.edit_seq,
            scope: crate::live::scope_for(&account.loaded),
            requires_live: account.needs_live_bridge(),
            bookmarks_path: account.loaded.info.bookmarks_path.clone(),
            baseline_sha256: account.loaded.baseline_sha256.clone(),
            base_file: account.loaded.file.as_ref().map(Arc::clone),
            desired,
            backup_policy,
        };
        if let Some(existing) = self
            .pending_sync
            .iter_mut()
            .find(|item| item.account_id == req.account_id)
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
        let accounts = &mut self.accounts;
        self.pending_sync
            .extract_if(.., |req| {
                let Some(account) = accounts.iter_mut().find(|a| a.id() == req.account_id) else {
                    return false;
                };
                if account.in_flight.is_some() {
                    return false;
                }
                account.in_flight = Some((req.edit_seq, Arc::clone(&req.desired)));
                true
            })
            .collect()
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
        let account = &mut self.accounts[i];
        let Some((_, sent)) = account.in_flight.take_if(|(seq, _)| *seq == edit_seq) else {
            return;
        };
        match result {
            Ok((merged, new_baseline)) => {
                let arc = Arc::new(merged);
                account.loaded.file = Some(Arc::clone(&arc));
                if new_baseline.is_some() {
                    account.loaded.baseline_sha256 = new_baseline;
                }
                // Advance the rollback point without replacing a newer edit.
                if let Some(next) = self
                    .pending_sync
                    .iter_mut()
                    .find(|r| r.account_id == account_id)
                {
                    if ops::semantic_equal(&sent, &arc) {
                        next.desired = Arc::new(ops::rebase_metadata(&sent, &next.desired, &arc));
                    }
                    next.base_file = Some(arc);
                    next.baseline_sha256 = account.loaded.baseline_sha256.clone();
                    account.staged = Some(Arc::clone(&next.desired));
                    // Wake the dispatcher even if it already polled the queued edit.
                    self.sync_tick = self.sync_tick.wrapping_add(1);
                } else {
                    // Inline rename can outlive the provisional ID assigned
                    // before chrome.bookmarks.create returned its actual ID.
                    if account_id == self.current {
                        if let Some(rename) = self.renaming.as_mut() {
                            if let Some(node) = ops::find_node(&sent, &rename.id) {
                                ops::walk_nodes(&arc, |live| {
                                    if live.guid == node.guid {
                                        rename.id.clone_from(&live.id);
                                    }
                                });
                            }
                        }
                    }
                    account.staged = Some(arc);
                }
                if account_id == self.current {
                    self.ensure_view_valid();
                }
            }
            Err(err) => {
                // A queued full tree also contains the rejected edit. Retrying
                // after reconnect could bypass a disk conflict.
                self.invalidate_history(account_id);
                self.pending_sync.retain(|req| req.account_id != account_id);
                self.accounts[i].staged = self.accounts[i].loaded.file.as_ref().map(Arc::clone);
                if account_id == self.current {
                    self.reset_row_interactions();
                    self.ensure_view_valid();
                }
                let needs_setup = self.accounts[i].needs_live_bridge()
                    && !self.live_connected.contains(account_id);
                let action = needs_setup.then(|| ToastAction::SetupAccount(account_id.to_owned()));
                self.show_toast(
                    format!("同步到浏览器失败，已恢复原状态：{err}"),
                    ToastKind::Error,
                    action,
                );
            }
        }
    }

    pub fn account_syncing(&self, account_id: &str) -> bool {
        self.accounts
            .iter()
            .any(|a| a.id() == account_id && a.in_flight.is_some())
            || self
                .pending_sync
                .iter()
                .any(|req| req.account_id == account_id)
    }

    pub fn apply_remote_snapshot(&mut self, account_id: &str, scopes: &ScopeSnapshots) {
        if self.account_syncing(account_id) {
            return;
        }
        let Some(i) = self.account_idx(account_id) else {
            return;
        };
        let scope = crate::live::scope_for(&self.accounts[i].loaded);
        let Some(live_roots) = scopes.select(scope) else {
            self.reject_snapshot(i, "浏览器未提供该账号的书签目录".into());
            return;
        };
        let merged = merge_live_into_file(
            self.accounts[i].loaded.file.as_deref(),
            self.accounts[i].staged.as_deref(),
            live_roots,
        );
        if let Err(err) = merged.validate() {
            self.reject_snapshot(i, err.to_string());
            return;
        }
        self.accounts[i].sync_problem = None;
        if self.accounts[i]
            .staged
            .as_deref()
            .is_some_and(|f| ops::semantic_equal(f, &merged))
        {
            return;
        }
        self.invalidate_history(account_id);
        let arc = Arc::new(merged);
        self.accounts[i].loaded.file = Some(Arc::clone(&arc));
        self.accounts[i].staged = Some(arc);
        if account_id == self.current {
            self.reset_row_interactions();
            self.ensure_view_valid();
        }
    }

    fn reject_snapshot(&mut self, i: usize, reason: String) {
        let account = &mut self.accounts[i];
        let message = format!(
            "{}：同步暂停，{}。请检查浏览器并重新连接。",
            account.label(),
            reason
        );
        if account.sync_problem.is_none() {
            // Request one new snapshot. A persistently invalid tree remains
            // read-only without turning the UI poll into a retry loop.
            self.hints_epoch = self.hints_epoch.wrapping_add(1);
        }
        if account.sync_problem.as_ref() != Some(&message) {
            account.sync_problem = Some(message.to_owned());
            self.show_toast(message, ToastKind::Error, None);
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

    fn backup_error(&mut self, message: String) {
        self.modal = Some(Modal::Backups(BackupsDialog {
            error: Some(message),
        }));
    }

    pub fn review_backup(&mut self, id: &str) {
        let Some(backup) = self.backups.iter().find(|backup| backup.id == id) else {
            self.backup_error("找不到这条备份，请重新载入备份列表。".into());
            return;
        };
        let Some(account) = self.backup_account_match(backup).filter(|a| a.editable()) else {
            return;
        };
        let Some(expected) = account.staged.clone() else {
            return;
        };
        let t = crate::i18n::tr(self.lang);
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: t.backups_restore.into(),
            body: format!(
                "{} · {}\n{}\n\n{}",
                account.label(),
                backup.created_at,
                backup.source_path.display(),
                t.backups_note
            ),
            confirm_label: t.restore_now.into(),
            // A background save can reorder the backup list during review.
            action: ConfirmAction::RestoreBackup {
                backup: Box::new(backup.clone()),
                account_id: account.id().to_owned(),
                expected,
            },
        }));
        self.after_render_js(js_focus_modal());
    }

    pub(super) fn restore_backup(
        &mut self,
        backup: &BackupInfo,
        account_id: &str,
        expected: &BookmarksFile,
    ) {
        let Some(i) = self.account_idx(account_id).filter(|&i| {
            let account = &self.accounts[i];
            account.editable()
                && same_path(&account.loaded.info.bookmarks_path, &backup.source_path)
        }) else {
            self.backup_error("没有找到与这条备份对应的可编辑账号。".into());
            return;
        };
        let Some(before) = self.snap_at(i) else {
            return;
        };
        if !ops::semantic_equal(&before, expected) {
            self.backup_error("书签已变化，请重新确认恢复备份。".into());
            return;
        }
        let snapshot = match service::load_backup_snapshot(backup) {
            Ok(file) => file,
            Err(err) => {
                self.backup_error(format!("无法载入这条备份：{err}"));
                return;
            }
        };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(snapshot.into());
        self.push_history(vec![(self.accounts[i].id().to_string(), before)]);
        self.reset_row_interactions();
        self.modal = None;
        self.queue_live_sync(i, BackupPolicy::Always);
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        self.show_toast(
            format!("{} · {label}", crate::i18n::tr(self.lang).live_syncing),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }
}
