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

    pub fn current_editable(&self) -> bool {
        self.current_account().is_some_and(AccountState::editable)
    }

    pub fn is_syncing(&self) -> bool {
        !self.pending_sync.is_empty() || self.accounts.iter().any(|a| a.in_flight.is_some())
    }

    pub fn empty_account_count(&self) -> usize {
        self.accounts
            .iter()
            .filter(|a| a.link_count() == 0 && a.id() != self.current)
            .count()
    }

    pub fn rail_visible_accounts(&self) -> Vec<&AccountState> {
        self.accounts
            .iter()
            .filter(|a| {
                self.rail_filter
                    .is_none_or(|browser| a.loaded.info.browser == browser)
            })
            .filter(|a| !self.hide_empty_accounts || a.link_count() > 0 || a.id() == self.current)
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
            self.show_toast("当前账号暂无法编辑，请重新扫描。", ToastKind::Error, None);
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

    // -- navigation ------------------------------------------------------------

    pub(super) fn sync_tab_to_current(&mut self) {
        if let Some(browser) = self
            .accounts
            .iter()
            .find(|a| a.id() == self.current)
            .map(|a| a.loaded.info.browser)
        {
            self.tab_memory.insert(browser, self.current.clone());
            if self.rail_filter.is_some() {
                self.rail_filter = Some(browser);
            }
        }
    }

    pub fn set_rail_filter(&mut self, filter: Option<Browser>) {
        if self.rail_filter == filter {
            return;
        }
        if let Some(browser) = filter {
            if !self
                .accounts
                .iter()
                .any(|a| a.loaded.info.browser == browser)
            {
                return;
            }
        }
        self.rail_filter = filter;
        let Some(browser) = filter else {
            return;
        };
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
        if self.rail_filter.is_some() {
            self.rail_filter = Some(browser);
        }
        if id == self.current {
            return;
        }
        self.current = id.to_string();
        self.reset_for_view_change();
        self.modal = None;
        self.ensure_view_valid();
        self.ensure_expanded_for_view();
        self.after_render_js(js_scroll_top());
    }

    fn reset_for_view_change(&mut self) {
        self.search.clear();
        self.reset_row_interactions();
        self.close_toast();
    }

    pub(super) fn reset_row_interactions(&mut self) {
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        if matches!(
            self.modal,
            Some(Modal::Move(_) | Modal::EditBookmark(_) | Modal::NewBookmark(_))
        ) {
            self.modal = None;
        }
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
