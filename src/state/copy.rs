use super::*;

impl AppState {
    // -- copy to many ----------------------------------------------------------

    pub fn open_copy_dialog(&mut self) {
        let entries = self.top_selected();
        if entries.is_empty() {
            return;
        }
        let ids: Vec<String> = entries.into_iter().map(|e| e.id).collect();
        self.open_copy_dialog_for(&ids);
    }

    pub fn open_copy_dialog_for(&mut self, source_ids: &[String]) {
        if source_ids.is_empty() {
            return;
        }
        let Some(source_i) = self.current_index() else {
            return;
        };
        if self.accounts[source_i].staged.is_none() {
            return;
        }
        let source_account = self.accounts[source_i].id().to_string();
        let targets: Vec<CopyTarget> = self
            .accounts
            .iter()
            .filter(|a| a.id() != source_account && a.editable())
            .map(|a| {
                let file = a
                    .staged
                    .as_deref()
                    .expect("editable account has a staged tree");
                let default_folder = file.roots.bookmark_bar.id.clone();
                CopyTarget {
                    account_id: a.id().to_string(),
                    checked: false,
                    folder_id: default_folder,
                }
            })
            .collect();
        if targets.is_empty() {
            self.show_toast("没有其他可复制的账号。", ToastKind::Error, None);
            return;
        }
        self.menu = None;
        self.renaming = None;
        self.modal = Some(Modal::Copy(CopyDialog {
            source_account,
            source_ids: source_ids.to_vec(),
            targets,
            filter: String::new(),
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn copy_toggle_target(&mut self, account_id: &str) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if let Some(target) = dialog
                .targets
                .iter_mut()
                .find(|t| t.account_id == account_id)
            {
                target.checked = !target.checked;
            }
        }
    }

    pub fn copy_set_folder(&mut self, account_id: &str, folder_id: String) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if let Some(target) = dialog
                .targets
                .iter_mut()
                .find(|t| t.account_id == account_id)
            {
                target.folder_id = folder_id;
            }
        }
    }

    pub fn copy_set_filter(&mut self, filter: String) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            dialog.filter = filter;
        }
    }

    pub fn copy_check_all(&mut self, checked: bool) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            for target in &mut dialog.targets {
                target.checked = checked;
            }
        }
    }

    pub fn copy_check_browser(&mut self, browser: Browser) {
        let matching: HashSet<String> = self
            .accounts
            .iter()
            .filter(|a| a.loaded.info.browser == browser)
            .map(|a| a.id().to_string())
            .collect();
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            for target in &mut dialog.targets {
                target.checked = matching.contains(&target.account_id);
            }
        }
    }

    fn copy_sources(&self, dialog: &CopyDialog) -> Vec<BookmarkNode> {
        let Some(account) = self
            .accounts
            .iter()
            .find(|a| a.id() == dialog.source_account)
            .or_else(|| self.current_account())
        else {
            return Vec::new();
        };
        let Some(file) = account.staged.as_deref() else {
            return Vec::new();
        };
        dialog
            .source_ids
            .iter()
            .filter_map(|id| ops::find_node(file, id).cloned())
            .collect()
    }

    pub fn copy_views(&self, dialog: &CopyDialog) -> Vec<CopyTargetView> {
        let sources = self.copy_sources(dialog);
        let filter_tokens: Vec<String> = dialog
            .filter
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        let mut views = Vec::with_capacity(dialog.targets.len());
        for target in &dialog.targets {
            let Some(account) = self.accounts.iter().find(|a| a.id() == target.account_id) else {
                continue;
            };
            if !filter_tokens.is_empty() {
                let hay = format!(
                    "{} {} {}",
                    account.label().to_lowercase(),
                    account_email(&account.loaded.info).to_lowercase(),
                    account.loaded.info.profile_name.to_lowercase(),
                );
                if !filter_tokens.iter().all(|t| hay.contains(t)) {
                    continue;
                }
            }
            let Some(file) = account.staged.as_deref() else {
                continue;
            };
            let index = TreeIndex::build(file);
            let options = folder_options(&index);
            let valid_folder = ops::find_folder(file, &target.folder_id).is_some();
            let stats = if target.checked && valid_folder {
                ops::copy_preview(file, &target.folder_id, &sources)
            } else {
                ops::CopyStats::default()
            };
            let display_name = account.display_name();
            views.push(CopyTargetView {
                account_id: target.account_id.clone(),
                label: account.label(),
                avatar_initial: avatar_initial(&display_name),
                avatar_color: account_color(account.id()),
                display_name,
                email: account_email(&account.loaded.info),
                browser: account.loaded.info.browser,
                link_count: file.link_count(),
                checked: target.checked,
                folder_id: target.folder_id.clone(),
                running: self.running.is_running(account.loaded.info.browser),
                added: stats.added,
                skipped: stats.skipped,
                valid_folder,
                options,
            });
        }
        views
    }

    pub fn confirm_copy(&mut self) {
        let Some(Modal::Copy(dialog)) = self.modal.clone() else {
            return;
        };
        let sources = self.copy_sources(&dialog);
        if sources.is_empty() {
            self.show_toast("选中的内容已不存在，请重新选择。", ToastKind::Error, None);
            self.modal = None;
            return;
        }
        let mut before: Vec<(String, AcctSnap)> = Vec::new();
        let mut total_added = 0usize;
        let mut total_skipped = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for target in dialog.targets.into_iter().filter(|t| t.checked) {
            let Some(i) = self.account_idx(&target.account_id) else {
                continue;
            };
            if !self.accounts[i].editable() {
                continue;
            }
            let Some(before_snap) = self.snap_at(i) else {
                continue;
            };
            let result = {
                let file = self.accounts[i]
                    .draft_mut()
                    .expect("editable account has a staged tree");
                ops::copy_nodes_to_folder(file, &target.folder_id, &sources)
            };
            match result {
                Ok(stats) if stats.added > 0 => {
                    self.accounts[i].dirty += stats.added;
                    total_added += stats.added;
                    total_skipped += stats.skipped;
                    before.push((target.account_id, before_snap));
                }
                Ok(stats) => {
                    total_skipped += stats.skipped;
                    self.accounts[i].staged = Some(before_snap.file);
                }
                Err(err) => failures.push(err),
            }
        }
        if total_added == 0 {
            let mut msg = "没有可新增的书签：目标里都已存在相同网址。".to_string();
            if !failures.is_empty() {
                msg = format!("复制失败：{}", failures.join("；"));
            }
            self.show_toast(
                msg,
                if failures.is_empty() {
                    ToastKind::Info
                } else {
                    ToastKind::Error
                },
                None,
            );
            return;
        }
        let affected = before.len();
        self.push_history(before);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        let extra = if total_skipped > 0 {
            format!("，跳过重复 {total_skipped} 项")
        } else {
            String::new()
        };
        let mut msg =
            format!("已复制到 {affected} 个账号：新增 {total_added} 项{extra}。已进入未保存更改。");
        if !failures.is_empty() {
            msg.push_str(&format!("（{} 个目标失败）", failures.len()));
        }
        self.show_toast(msg, ToastKind::Success, Some(ToastAction::Undo));
    }
}
