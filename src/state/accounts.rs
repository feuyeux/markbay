#![expect(
    clippy::fn_params_excessive_bools,
    reason = "The quit and bulk-selection commands carry existing boolean UI state; migrating that command surface to enums is deferred from this lint rollout."
)]

use super::*;

impl AppState {
    // -- account accessors -----------------------------------------------------

    pub fn current_index(&self) -> Option<usize> {
        self.accounts.iter().position(|a| a.id() == self.current)
    }

    pub fn current_account(&self) -> Option<&AccountState> {
        self.current_index().map(|i| &self.accounts[i])
    }

    pub(super) fn account_idx(&self, id: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.id() == id)
    }

    pub fn dirty_total(&self) -> usize {
        self.accounts.iter().map(|a| a.dirty).sum()
    }

    pub fn changed_accounts(&self) -> Vec<(usize, usize)> {
        self.accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| a.dirty > 0)
            .map(|(i, a)| (i, a.dirty))
            .collect()
    }

    pub fn empty_account_count(&self) -> usize {
        self.accounts
            .iter()
            .filter(|a| a.link_count() == 0 && a.dirty == 0 && a.id() != self.current)
            .count()
    }

    pub fn rail_visible_accounts(&self) -> Vec<&AccountState> {
        self.accounts
            .iter()
            .filter(|a| a.loaded.info.browser == self.rail_filter)
            .filter(|a| {
                !self.hide_empty_accounts
                    || a.link_count() > 0
                    || a.dirty > 0
                    || a.id() == self.current
            })
            .collect()
    }

    pub fn switcher_matches(&self, dialog: &AccountSwitcherDialog) -> Vec<&AccountState> {
        let tokens: Vec<String> = dialog
            .query
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        self.accounts
            .iter()
            .filter(|a| {
                dialog
                    .browser_filter
                    .map(|b| a.loaded.info.browser == b)
                    .unwrap_or(true)
            })
            .filter(|a| {
                if tokens.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {} {}",
                    a.display_name().to_lowercase(),
                    a.loaded.info.profile_name.to_lowercase(),
                    account_email(&a.loaded.info).to_lowercase(),
                    a.loaded.info.browser.label().to_lowercase(),
                );
                tokens.iter().all(|t| hay.contains(t))
            })
            .collect()
    }

    pub fn backup_account_match(&self, backup: &BackupInfo) -> Option<&AccountState> {
        self.accounts
            .iter()
            .find(|a| same_path(&a.loaded.info.bookmarks_path, &backup.source_path))
    }

    pub fn current_visible(&self) -> Option<(TreeIndex, ListModel)> {
        let account = self.current_account()?;
        let file = account.staged.as_deref()?;
        let index = TreeIndex::build(file);
        let model = ListModel::build(file, &index, &account.view, &self.search);
        Some((index, model))
    }

    pub fn visible_rows(&self) -> Option<Vec<RowInfo>> {
        self.current_visible().map(|(_, model)| model.rows)
    }

    pub fn current_read_only(&self) -> bool {
        self.current_account()
            .map(|a| a.loaded.read_only)
            .unwrap_or(false)
    }

    pub fn current_folder_view(&self) -> Option<String> {
        if !self.search.trim().is_empty() {
            return None;
        }
        let account = self.current_account()?;
        match &account.view {
            View::Folder(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub(super) fn ensure_editable_current(&mut self) -> bool {
        let Some(account) = self.current_account() else {
            return false;
        };
        if !account.editable() {
            let msg = if account.staged.is_none() {
                "这个账号目前无法编辑，请先重新扫描账号或检查账号状态。"
            } else {
                "当前账号为只读，无法进行此操作。"
            };
            self.show_toast(msg, ToastKind::Error, None);
            return false;
        }
        true
    }

    pub(super) fn ensure_view_valid(&mut self) {
        let Some(i) = self.current_index() else {
            return;
        };
        let view = self.accounts[i].view.clone();
        if let View::Folder(folder_id) = view {
            let valid = self.accounts[i]
                .staged
                .as_deref()
                .and_then(|file| ops::find_folder(file, &folder_id))
                .is_some();
            if !valid {
                self.accounts[i].view = View::All;
            }
        }
    }

    pub(super) fn ensure_expanded_for_view(&mut self) {
        let Some(i) = self.current_index() else {
            return;
        };
        let folder_id = match &self.accounts[i].view {
            View::Folder(id) => Some(id.clone()),
            _ => None,
        };
        if let Some(folder_id) = folder_id {
            self.expand_folder(&folder_id);
        }
    }

    pub(super) fn expand_folder(&mut self, folder_id: &str) {
        let Some(i) = self.current_index() else {
            return;
        };
        let path_ids: Vec<String> = self.accounts[i]
            .staged
            .as_deref()
            .map(TreeIndex::build)
            .and_then(|idx| idx.row(folder_id).map(|r| r.path_ids.clone()))
            .unwrap_or_default();
        let account = &mut self.accounts[i];
        for id in path_ids {
            account.expanded.insert(id);
        }
    }

    pub fn toggle_expanded(&mut self, folder_id: &str) {
        let Some(i) = self.current_index() else {
            return;
        };
        let account = &mut self.accounts[i];
        if !account.expanded.remove(folder_id) {
            account.expanded.insert(folder_id.to_string());
        }
    }
    pub fn open_account_switcher(&mut self) {
        self.menu = None;
        self.renaming = None;
        let current_pos = self.current_index().unwrap_or(0);
        self.modal = Some(Modal::AccountSwitcher(AccountSwitcherDialog {
            query: String::new(),
            focused: current_pos,
            browser_filter: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn switcher_set_query(&mut self, query: String) {
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.query = query;
            d.focused = 0;
        }
    }

    pub fn switcher_set_browser(&mut self, browser: Option<Browser>) {
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.browser_filter = browser;
            d.focused = 0;
        }
    }

    pub fn switcher_move(&mut self, delta: i32) {
        let Some(Modal::AccountSwitcher(dialog)) = self.modal.clone() else {
            return;
        };
        let count = self.switcher_matches(&dialog).len();
        if count == 0 {
            return;
        }
        let Ok(count) = i128::try_from(count) else {
            return;
        };
        let Ok(focused) = i128::try_from(dialog.focused) else {
            return;
        };
        let Ok(next) = usize::try_from((focused + i128::from(delta)).rem_euclid(count)) else {
            return;
        };
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.focused = next;
        }
    }

    pub fn switcher_confirm(&mut self) {
        let Some(Modal::AccountSwitcher(dialog)) = self.modal.clone() else {
            return;
        };
        let matches = self.switcher_matches(&dialog);
        let chosen = matches
            .get(dialog.focused)
            .or_else(|| matches.first())
            .map(|a| a.id().to_string());
        if let Some(id) = chosen {
            self.modal = None;
            self.switch_account(&id);
            self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_root()));
        }
    }

    /// Re-run the real process guard right now and tell the user what it saw.
    pub fn recheck_running(&mut self) {
        let running = browser_running();
        self.running = running;
        let msg = format!(
            "Chrome {} · Edge {}",
            if running.chrome {
                "运行中"
            } else {
                "已退出，可保存"
            },
            if running.edge {
                "运行中"
            } else {
                "已退出，可保存"
            }
        );
        self.show_toast(msg, ToastKind::Info, None);
    }

    /// Quit browser via confirmation dialog (real process exit, not just hiding).
    pub fn request_quit_browser(&mut self, browser: Browser, return_to_save: bool) {
        let name = browser.label();
        self.menu = None;
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: format!("退出 {name}？"),
            body: format!(
                "会先向 {name} 窗口发送正常关闭请求（等同于点击窗口右上角 ×），让浏览器自行保存并退出；若 4 秒后仍有后台驻留进程未退出，将清理残留后台进程，确保收藏夹文件不再被覆盖。网页中未提交的表单内容可能会丢失。"
            ),
            confirm_label: format!("确认退出 {name}"),
            action: ConfirmAction::QuitBrowser { browser, return_to_save },
            quitting: false,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn finish_quit_browser(
        &mut self,
        browser: Browser,
        return_to_save: bool,
        result: Result<String, String>,
        running: BrowserRunning,
    ) {
        self.modal = None;
        self.running = running;
        match result {
            Ok(msg) if !self.running.is_running(browser) => {
                self.show_toast(msg, ToastKind::Success, None);
            }
            Ok(msg) | Err(msg) => self.show_toast(msg, ToastKind::Error, None),
        }
        if return_to_save && self.dirty_total() > 0 {
            self.modal = Some(Modal::Save(SaveDialog { error: None }));
            self.after_render_js(js_focus_modal());
        } else {
            self.after_render_js(js_focus_root());
        }
    }

    pub fn quit_browser_now(&mut self, browser: Browser, return_to_save: bool) {
        let result = quit_browser(browser);
        let running = browser_running();
        self.finish_quit_browser(browser, return_to_save, result, running);
    }

    pub fn request_discard_account(&mut self, account_id: &str) {
        let Some(i) = self.account_idx(account_id) else {
            return;
        };
        let dirty = self.accounts[i].dirty;
        if dirty == 0 {
            return;
        }
        let label = self.accounts[i].label();
        self.menu = None;
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: format!("放弃 {label} 的未保存更改？"),
            body: format!("将把该账号的 {dirty} 项未保存更改还原为上次读取/保存时的状态。此操作仍可用 Ctrl+Z 撤销。"),
            confirm_label: "放弃更改".to_string(),
            action: ConfirmAction::DiscardAccount(account_id.to_string()),
            quitting: false,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn discard_account_now(&mut self, account_id: &str) {
        let Some(i) = self.account_idx(account_id) else {
            self.modal = None;
            return;
        };
        let Some(orig) = self.accounts[i].loaded.file.clone() else {
            self.modal = None;
            return;
        };
        let Some(before) = self.snap_at(i) else {
            self.modal = None;
            return;
        };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(orig);
        self.accounts[i].dirty = 0;
        self.push_history(vec![(self.accounts[i].id().to_string(), before)]);
        self.modal = None;
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.ensure_view_valid();
        self.after_render_js(js_focus_root());
        self.show_toast(
            format!("已还原 {label} 的未保存更改。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }

    // -- navigation ------------------------------------------------------------

    pub(super) fn sync_tab_to_current(&mut self) {
        if let Some(browser) = self
            .accounts
            .iter()
            .find(|a| a.id() == self.current)
            .map(|a| a.loaded.info.browser)
        {
            self.tab_memory.insert(browser, self.current.clone());
            self.rail_filter = browser;
        }
    }

    pub fn set_rail_filter(&mut self, browser: Browser) {
        if self.rail_filter == browser
            || !self
                .accounts
                .iter()
                .any(|a| a.loaded.info.browser == browser)
        {
            return;
        }
        self.rail_filter = browser;
        let cur_matches = self
            .current_account()
            .map(|a| a.loaded.info.browser == browser)
            .unwrap_or(false);
        if !cur_matches {
            let remembered = self.tab_memory.get(&browser).cloned().filter(|id| {
                self.accounts
                    .iter()
                    .any(|a| a.id() == id && a.loaded.info.browser == browser)
            });
            let target = remembered.or_else(|| {
                self.accounts
                    .iter()
                    .find(|a| a.loaded.info.browser == browser)
                    .map(|a| a.id().to_string())
            });
            if let Some(id) = target {
                self.switch_account(&id);
            }
        }
    }

    pub fn switch_account(&mut self, id: &str) {
        let Some(browser) = self
            .accounts
            .iter()
            .find(|a| a.id() == id)
            .map(|a| a.loaded.info.browser)
        else {
            return;
        };
        self.tab_memory.insert(browser, id.to_string());
        self.rail_filter = browser;
        if id == self.current {
            return;
        }
        self.current = id.to_string();
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.close_toast();
        self.ensure_view_valid();
        self.ensure_expanded_for_view();
        self.after_render_js(js_scroll_top());
    }

    fn reset_for_view_change(&mut self) {
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.close_toast();
    }

    pub fn navigate_smart(&mut self, view: View) {
        let Some(i) = self.current_index() else {
            return;
        };
        self.reset_for_view_change();
        self.accounts[i].view = view;
        self.after_render_js(js_scroll_top());
    }

    pub fn navigate_folder(&mut self, id: &str) {
        let Some(i) = self.current_index() else {
            return;
        };
        let valid = self.accounts[i]
            .staged
            .as_deref()
            .and_then(|file| ops::find_folder(file, id))
            .is_some();
        if !valid {
            return;
        }
        self.reset_for_view_change();
        self.accounts[i].view = View::Folder(id.to_string());
        self.expand_folder(id);
        self.after_render_js(js_scroll_top());
    }

    /// Jump to the parent folder of `node_id` and highlight/focus that node.
    pub fn reveal_in_folder(&mut self, node_id: &str) {
        let Some(i) = self.current_index() else {
            return;
        };
        let target_folder = self.accounts[i]
            .staged
            .as_deref()
            .map(TreeIndex::build)
            .and_then(|idx| idx.row(node_id).and_then(|r| r.parent_id.clone()));
        let Some(folder_id) = target_folder else {
            return;
        };
        self.reset_for_view_change();
        self.accounts[i].view = View::Folder(folder_id.clone());
        self.expand_folder(&folder_id);
        if let Some(rows) = self.visible_rows() {
            if let Some(pos) = rows.iter().position(|r| r.id == node_id) {
                self.selection.insert(node_id.to_string());
                self.focus = Some(pos);
                self.last_click = Some(pos);
            }
        }
        self.after_render_js(js_scroll_focus());
    }

    pub fn set_search(&mut self, query: String) {
        if self.search == query {
            return;
        }
        self.search = query;
        self.selection.clear();
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.close_toast();
        let has_hits = !self.search.trim().is_empty()
            && self.visible_rows().map(|r| !r.is_empty()).unwrap_or(false);
        self.focus = if has_hits { Some(0) } else { None };
        self.after_render_js(js_scroll_top());
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_search()));
    }

    pub fn focus_search(&mut self) {
        self.menu = None;
        self.after_render_js(js_focus_search());
    }
}
