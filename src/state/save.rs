use super::*;

impl AppState {
    // -- save ------------------------------------------------------------------

    pub fn open_save_dialog(&mut self) {
        if self.dirty_total() == 0 {
            self.show_toast("还没有未保存更改。", ToastKind::Info, None);
            return;
        }
        self.menu = None;
        self.drag = None;
        self.modal = Some(Modal::Save(SaveDialog { error: None }));
        self.after_render_js(js_focus_modal());
    }

    pub fn blocked_browsers(&self) -> Vec<Browser> {
        let mut blocked: Vec<Browser> = Vec::new();
        for (i, _) in self.changed_accounts() {
            if self.live_connected.contains(self.accounts[i].id()) {
                continue;
            }
            let browser = self.accounts[i].loaded.info.browser;
            if self.running.is_running(browser) && !blocked.contains(&browser) {
                blocked.push(browser);
            }
        }
        blocked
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

    pub fn apply_save_outcomes(&mut self, outcomes: Vec<service::SaveOutcome>) {
        let mut views: Vec<SavedOutcomeView> = Vec::new();
        let mut saved_ids: HashSet<String> = HashSet::new();
        let mut saved_items = 0usize;
        let mut attempted_items = 0usize;
        let mut all_ok = true;
        let mut sync_saved = false;
        for outcome in outcomes {
            let via_bridge = outcome.via_bridge;
            let idx = self.account_idx(&outcome.account_id);
            let label = idx
                .map(|i| self.accounts[i].label())
                .unwrap_or_else(|| outcome.label.clone());
            let item_count = idx.map_or(0, |i| self.accounts[i].dirty);
            attempted_items += item_count;
            if outcome.ok {
                saved_ids.insert(outcome.account_id.clone());
                saved_items += item_count;
                if let Some(i) = idx {
                    let account = &mut self.accounts[i];
                    account.dirty = 0;
                    account.loaded.baseline_sha256 = outcome.new_baseline_sha256;
                    if let Some(saved) = outcome.saved_file {
                        account.staged = Some(Arc::new(saved));
                    }
                    account.loaded.file = account.staged.clone();
                    // A bridge save is written through the browser API and
                    // participates in sync correctly; the old local-file
                    // warning only applies to direct file replacement.
                    sync_saved |= account.loaded.info.sync_enabled && !via_bridge;
                }
            } else {
                all_ok = false;
            }
            views.push(SavedOutcomeView {
                account_id: outcome.account_id,
                label,
                ok: outcome.ok,
                rebased: outcome.rebased,
                via_bridge,
                error: outcome.error,
                backup_path: outcome.backup_path.map(|p| p.display().to_string()),
            });
        }
        let any_ok = !saved_ids.is_empty();
        if all_ok && any_ok {
            self.history.clear();
            self.future.clear();
        } else if any_ok {
            Self::prune_history_for_accounts(&mut self.history, &saved_ids);
            Self::prune_history_for_accounts(&mut self.future, &saved_ids);
        }
        if any_ok && saved_ids.contains(&self.current) {
            self.selection.clear();
            self.focus = None;
            self.last_click = None;
            self.renaming = None;
            self.menu = None;
            self.drag = None;
        }
        // A live apply may adopt browser-assigned IDs for newly created nodes;
        // a folder-only view can therefore point at an ID that no longer exists.
        self.ensure_view_valid();
        self.modal = Some(Modal::Saved(SavedDialog {
            total_items: if any_ok { saved_items } else { attempted_items },
            outcomes: views,
            all_ok: any_ok && all_ok,
            sync_saved,
        }));
        self.after_render_js(js_focus_root());
    }

    pub fn begin_save(&mut self) -> Option<Vec<service::SaveTarget>> {
        if !matches!(self.modal, Some(Modal::Save(_))) {
            return None;
        }
        if !self.blocked_browsers().is_empty()
            && !self
                .changed_accounts()
                .iter()
                .any(|(i, _)| self.live_connected.contains(self.accounts[*i].id()))
        {
            return None;
        }
        let targets: Vec<_> = self
            .accounts
            .iter()
            .filter(|a| a.dirty > 0 && !a.loaded.read_only)
            .filter_map(|a| Some(a.loaded.save_target(a.staged.clone()?)))
            .collect();
        if targets.is_empty() {
            self.modal = None;
            return None;
        }
        self.modal = Some(Modal::Saving);
        Some(targets)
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
            a.editable() && same_path(&a.loaded.info.bookmarks_path, &backup.source_path)
        }) else {
            if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                dialog.error = Some(
                    "没有找到与这条备份对应的、当前已加载且可编辑的账号（该账号可能未加载或为只读）。".to_string(),
                );
            }
            return;
        };
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(snapshot.into());
        self.accounts[i].dirty = self.accounts[i].dirty.saturating_add(1).max(1);
        self.push_history(vec![(self.accounts[i].id().to_string(), before)]);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        self.show_toast(
            format!("已把备份载入 {label} 的未保存更改；检查后再保存才会写回。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }
}
