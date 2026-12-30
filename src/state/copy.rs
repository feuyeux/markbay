#![expect(
    clippy::fn_params_excessive_bools,
    reason = "copy_check_all mirrors the select-all and clear-all button states; both call sites already make the boolean intent explicit."
)]

use super::*;
use crate::i18n::tr;
use ops::TreeCopy;

#[derive(Clone)]
pub struct CopyTarget {
    search_text: String,
    pub browser: Browser,
    pub account_id: String,
    pub checked: bool,
}

#[derive(Clone)]
pub struct CopyDialog {
    pub browser_filter: Option<Browser>,
    source: Arc<BookmarksFile>,
    reviewed: HashMap<String, Arc<BookmarksFile>>,
    pub source_account: String,
    pub targets: Vec<CopyTarget>,
    pub filter: String,
}

#[derive(Clone)]
pub struct CopyTargetView {
    pub removed: usize,
    pub account_id: String,
    pub label: String,
    pub display_name: String,
    pub email: String,
    pub browser: Browser,
    pub avatar_color: &'static str,
    pub avatar_initial: String,
    pub avatar_data_url: Option<Arc<str>>,
    pub link_count: usize,
    pub checked: bool,
    pub needs_connection: bool,
    pub added: usize,
}

impl CopyTarget {
    fn matches_search(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|token| self.search_text.contains(token))
    }

    fn matches(&self, browser: Option<Browser>) -> bool {
        browser.is_none_or(|b| b == self.browser)
    }
}

pub fn other_browser(browser: Browser) -> Browser {
    match browser {
        Browser::Chrome => Browser::Edge,
        Browser::Edge => Browser::Chrome,
    }
}

impl CopyDialog {
    /// Always uses the complete source bookmark tree for full replacement.
    pub fn tree(&self) -> &BookmarksFile {
        &self.source
    }

    pub fn target_count(&self, browser: Option<Browser>) -> usize {
        self.targets
            .iter()
            .filter(|target| target.matches(browser))
            .count()
    }

    pub fn note(&self, lang: Lang) -> &'static str {
        let t = tr(lang);
        if self
            .source
            .roots_in_order()
            .iter()
            .all(|r| r.children.is_empty())
        {
            t.copy_empty_warning
        } else {
            t.copy_replace_note
        }
    }
}

impl AppState {
    // -- copy to many (always full replacement) --------------------------------

    pub fn open_copy_dialog(&mut self) {
        self.open_copy(None);
    }

    pub fn open_copy_dialog_for(&mut self, _source_ids: &[String]) {
        self.open_copy(None);
    }

    pub fn open_account_copy(&mut self) {
        self.open_copy(None);
    }

    pub fn open_cross_browser_copy(&mut self) {
        if let Some(source) = self.current_account() {
            self.open_copy(Some(other_browser(source.loaded.info.browser)));
        }
    }

    fn open_copy(&mut self, browser_filter: Option<Browser>) {
        let Some(account) = self.current_account() else {
            return;
        };
        let Some(source) = account.staged.as_ref().map(Arc::clone) else {
            return;
        };
        let source_account = account.id().to_owned();
        let targets: Vec<CopyTarget> = self
            .accounts
            .iter()
            .filter_map(|a| {
                if a.id() == source_account || !self.is_account_editable(a) {
                    return None;
                }
                Some(CopyTarget {
                    search_text: format!(
                        "{} {} {}",
                        a.label(),
                        account_email(&a.loaded.info),
                        a.loaded.info.profile_name
                    )
                    .to_lowercase(),
                    browser: a.loaded.info.browser,
                    account_id: a.id().to_string(),
                    checked: false,
                })
            })
            .collect();
        self.menu = None;
        self.renaming = None;
        self.modal = Some(Modal::Copy(CopyDialog {
            browser_filter,
            source,
            source_account,
            reviewed: HashMap::new(),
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
                .find(|t| t.account_id == account_id && t.matches(dialog.browser_filter))
            {
                target.checked = !target.checked;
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
            let query = dialog.filter.to_lowercase();
            for target in &mut dialog.targets {
                if !checked
                    || (target.matches(dialog.browser_filter) && target.matches_search(&query))
                {
                    target.checked = checked;
                }
            }
        }
    }

    pub fn copy_set_browser(&mut self, browser: Option<Browser>) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            dialog.browser_filter = browser;
            dialog.filter.clear();
            for target in &mut dialog.targets {
                target.checked &= target.matches(browser);
            }
        }
    }

    pub fn copy_views(&self, dialog: &CopyDialog) -> Vec<CopyTargetView> {
        let query = dialog.filter.to_lowercase();
        let mut views = Vec::with_capacity(dialog.targets.len());
        for target in dialog
            .targets
            .iter()
            .filter(|t| t.matches(dialog.browser_filter))
        {
            let Some(account) = self.accounts.iter().find(|a| a.id() == target.account_id) else {
                continue;
            };
            if !target.matches_search(&query) {
                continue;
            }
            let Some(file) = account.staged.as_deref() else {
                continue;
            };
            let changes = if target.checked {
                TreeCopy::Replace.preview(file, dialog.tree())
            } else {
                ops::TreeChanges::default()
            };
            let display_name = account.display_name();
            views.push(CopyTargetView {
                account_id: target.account_id.clone(),
                label: account.label(),
                avatar_initial: avatar_initial(&display_name),
                avatar_color: account_color(account.id()),
                avatar_data_url: account
                    .loaded
                    .info
                    .avatar
                    .as_ref()
                    .map(|avatar| Arc::clone(&avatar.data_url)),
                display_name,
                email: account_email(&account.loaded.info),
                browser: account.loaded.info.browser,
                link_count: file.link_count(),
                checked: target.checked,
                needs_connection: account.needs_live_bridge()
                    && !self.live_connected.contains(account.id()),
                added: changes.added,
                removed: changes.removed,
            });
        }
        views
    }

    pub fn confirm_copy(&mut self) {
        let Some(Modal::Copy(dialog)) = self.modal.clone() else {
            return;
        };
        self.review_replacement(dialog);
    }

    fn copy_waiting_for_bridge(&self, dialog: &CopyDialog) -> bool {
        dialog
            .targets
            .iter()
            .filter(|t| t.checked && t.matches(dialog.browser_filter))
            .any(|target| {
                self.accounts.iter().any(|a| {
                    a.id() == target.account_id
                        && a.needs_live_bridge()
                        && !self.live_connected.contains(a.id())
                })
            })
    }

    fn review_replacement(&mut self, mut dialog: CopyDialog) {
        if self.copy_waiting_for_bridge(&dialog) {
            return;
        }
        let Some(source) = self
            .accounts
            .iter()
            .find(|a| a.id() == dialog.source_account)
        else {
            return;
        };
        let t = tr(self.lang);
        // Include checked accounts hidden by the filter, excluding unchanged trees.
        dialog.filter.clear();
        let names: Vec<_> = self
            .copy_views(&dialog)
            .into_iter()
            .filter(|v| v.added + v.removed > 0)
            .map(|v| {
                let mut label = v.label;
                if !v.email.is_empty() {
                    label.push_str(&format!(" ({})", v.email));
                }
                label
            })
            .collect();
        if names.is_empty() {
            return;
        }
        dialog.reviewed.clear();
        for target in &dialog.targets {
            if target.checked && target.matches(dialog.browser_filter) {
                if let Some(file) = self
                    .account_idx(&target.account_id)
                    .and_then(|i| self.accounts[i].staged.as_ref())
                    .filter(|file| !ops::semantic_equal(file, dialog.tree()))
                {
                    dialog
                        .reviewed
                        .insert(target.account_id.clone(), Arc::clone(file));
                }
            }
        }
        let note = dialog.note(self.lang);
        let body = format!("{} →\n{}\n\n{note}", source.label(), names.join("\n"));
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: t.copy_replace.into(),
            body,
            confirm_label: t.live_apply_btn.into(),
            action: ConfirmAction::ReplaceBookmarks(Box::new(dialog)),
        }));
        self.after_render_js(js_focus_modal());
    }

    pub(super) fn apply_copy(&mut self, dialog: CopyDialog) {
        // The connection may have closed while the confirmation was open.
        if self.copy_waiting_for_bridge(&dialog) {
            self.modal = Some(Modal::Copy(dialog));
            return;
        }
        if self.account_idx(&dialog.source_account).is_none() {
            self.show_toast("选中的内容已不存在，请重新选择。", ToastKind::Error, None);
            self.modal = None;
            return;
        }
        let changed = |id: &str, expected: &BookmarksFile| {
            self.account_idx(id)
                .and_then(|i| self.accounts[i].staged.as_deref())
                .is_none_or(|file| !ops::semantic_equal(file, expected))
        };
        if changed(&dialog.source_account, dialog.tree())
            || dialog.reviewed.iter().any(|(id, file)| changed(id, file))
        {
            self.modal = None;
            self.show_toast("书签已变化，请重新选择并确认复制。", ToastKind::Error, None);
            return;
        }
        let mut before: Vec<(String, AcctSnap)> = Vec::new();
        let mut touched_indices: Vec<usize> = Vec::new();
        let mut failures: Vec<String> = Vec::new();
        for target in dialog
            .targets
            .iter()
            .filter(|t| dialog.reviewed.contains_key(&t.account_id))
        {
            let Some(i) = self.account_idx(&target.account_id) else {
                continue;
            };
            if target.account_id == dialog.source_account
                || !self.is_account_editable(&self.accounts[i])
            {
                continue;
            }
            let Some(before_snap) = self.snap_at(i) else {
                continue;
            };
            let result = {
                let Some(file) = self.accounts[i].draft_mut() else {
                    continue;
                };
                TreeCopy::Replace.apply(file, dialog.tree())
            };
            match result {
                Ok(changes) => {
                    if changes.added + changes.removed == 0 {
                        self.accounts[i].staged = Some(before_snap.file);
                        continue;
                    }
                    touched_indices.push(i);
                    before.push((target.account_id.clone(), before_snap));
                }
                Err(err) => {
                    self.accounts[i].staged = Some(before_snap.file);
                    failures.push(err.to_string());
                }
            }
        }
        if before.is_empty() {
            let mut msg = "没有需要变更的内容。".to_string();
            if !failures.is_empty() {
                msg = format!("同步失败：{}", failures.join("；"));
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
        for i in touched_indices {
            self.queue_live_sync(i, BackupPolicy::Always);
        }
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        let mut msg = self.lang.replaced_accounts(affected);
        if !failures.is_empty() {
            msg.push_str(&format!("（{} 个目标失败）", failures.len()));
        }
        self.show_toast(msg, ToastKind::Info, Some(ToastAction::Undo));
    }
}
