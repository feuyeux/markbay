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
    pub folder_id: String,
}

#[derive(Clone)]
pub struct CopyDialog {
    pub browser_filter: Option<Browser>,
    pub mode: CopyMode,
    source: Arc<BookmarksFile>,
    selection: Option<Arc<BookmarksFile>>,
    pub source_account: String,
    pub source_ids: Vec<String>,
    pub targets: Vec<CopyTarget>,
    pub filter: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    Folder,
    Tree(ops::TreeCopy),
}

#[derive(Clone)]
pub struct CopyTargetView {
    pub removed: usize,
    pub dirty: usize,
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
    pub folder_id: String,
    pub running: bool,
    pub added: usize,
    pub skipped: usize,
    pub valid_folder: bool,
    pub options: Vec<FolderOption>,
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
    /// The replacement path always uses the complete, unfiltered source snapshot.
    pub fn tree(&self) -> &BookmarksFile {
        match self.mode {
            CopyMode::Tree(TreeCopy::Replace) => &self.source,
            _ => self.selection.as_deref().unwrap_or(&self.source),
        }
    }

    pub fn target_count(&self, browser: Option<Browser>) -> usize {
        self.targets
            .iter()
            .filter(|target| target.matches(browser))
            .count()
    }

    pub fn note(&self, lang: Lang) -> &'static str {
        let t = tr(lang);
        match self.mode {
            CopyMode::Folder => t.copy_note,
            CopyMode::Tree(TreeCopy::Append) => t.copy_tree_note,
            CopyMode::Tree(TreeCopy::Replace) => {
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
    }
}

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
        self.open_copy(source_ids, None);
    }

    pub fn open_account_copy(&mut self) {
        self.open_copy(&[], None);
    }

    pub fn open_cross_browser_copy(&mut self) {
        if let Some(source) = self.current_account() {
            self.open_copy(&[], Some(other_browser(source.loaded.info.browser)));
        }
    }

    fn open_copy(&mut self, source_ids: &[String], browser_filter: Option<Browser>) {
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
                if a.id() == source_account || !a.editable() {
                    return None;
                }
                let file = a.staged.as_deref()?;
                let default_folder = file.roots.bookmark_bar.id.clone();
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
                    folder_id: default_folder,
                })
            })
            .collect();
        let selection = (!source_ids.is_empty()).then(|| {
            let mut selected = source.as_ref().clone();
            ops::retain_selection(&mut selected, source_ids);
            Arc::new(selected)
        });
        self.menu = None;
        self.renaming = None;
        self.modal = Some(Modal::Copy(CopyDialog {
            browser_filter,
            mode: if browser_filter.is_some() {
                CopyMode::Tree(TreeCopy::Replace)
            } else {
                CopyMode::Tree(TreeCopy::Append)
            },
            source,
            selection,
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
                .find(|t| t.account_id == account_id && t.matches(dialog.browser_filter))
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
                .find(|t| t.account_id == account_id && t.matches(dialog.browser_filter))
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

    pub fn copy_set_mode(&mut self, mode: CopyMode) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if mode != CopyMode::Folder || dialog.selection.is_some() {
                dialog.mode = mode;
            }
        }
    }

    fn copy_sources(dialog: &CopyDialog) -> Vec<BookmarkNode> {
        if dialog.mode != CopyMode::Folder {
            return Vec::new();
        }
        dialog
            .source_ids
            .iter()
            .filter_map(|id| ops::find_node(dialog.tree(), id).cloned())
            .collect()
    }

    pub fn copy_views(&self, dialog: &CopyDialog) -> Vec<CopyTargetView> {
        let sources = Self::copy_sources(dialog);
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
            let (options, valid_folder, added, skipped, removed) = match dialog.mode {
                CopyMode::Folder => {
                    let options = folder_options(&TreeIndex::build(file));
                    let valid = ops::find_folder(file, &target.folder_id).is_some();
                    let stats = if target.checked && valid {
                        ops::copy_preview(file, &target.folder_id, &sources)
                    } else {
                        ops::CopyStats::default()
                    };
                    (options, valid, stats.added, stats.skipped, 0)
                }
                CopyMode::Tree(mode) => {
                    let changes = if target.checked {
                        mode.preview(file, dialog.tree())
                    } else {
                        ops::TreeChanges::default()
                    };
                    (Vec::new(), true, changes.added, 0, changes.removed)
                }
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
                folder_id: target.folder_id.clone(),
                running: self.running.is_running(account.loaded.info.browser),
                added,
                skipped,
                removed,
                dirty: account.dirty,
                valid_folder,
                options,
            });
        }
        views
    }

    /// This prepares a review page only. The target browser owns the actual edit.
    pub fn prepare_browser_transfer(&mut self) {
        use markbay_core::browser_transfer::{prepare, Target};
        let Some(Modal::Copy(dialog)) = &self.modal else {
            return;
        };
        if dialog.mode != CopyMode::Tree(TreeCopy::Replace) {
            return;
        }
        let Some(source) = self
            .accounts
            .iter()
            .find(|a| a.id() == dialog.source_account)
        else {
            return;
        };
        let targets: Vec<_> = dialog
            .targets
            .iter()
            .filter(|t| t.checked && t.matches(dialog.browser_filter))
            .filter_map(|t| {
                let account = self.accounts.iter().find(|a| a.id() == t.account_id)?;
                if account.id() == source.id() || !account.editable() {
                    return None;
                }
                let info = &account.loaded.info;
                Some(Target {
                    browser: info.browser,
                    label: format!("{} ({})", account.label(), info.profile_name),
                    baseline: account.loaded.file.as_deref()?,
                })
            })
            .collect();
        let result = prepare(&self.data_dir, &source.label(), dialog.tree(), &targets);
        self.modal = Some(Modal::BrowserTransfer(result));
        self.after_render_js(js_focus_modal());
    }

    pub fn copy_transfer_path(&mut self) {
        if let Some(Modal::BrowserTransfer(Ok(dir))) = &self.modal {
            self.after_render_js(js_copy_clipboard(&dir.to_string_lossy()));
        }
    }

    pub fn confirm_copy(&mut self) {
        let Some(Modal::Copy(dialog)) = self.modal.clone() else {
            return;
        };
        if dialog.mode == CopyMode::Tree(TreeCopy::Replace) {
            self.review_replacement(dialog);
        } else {
            self.apply_copy(dialog);
        }
    }

    fn review_replacement(&mut self, mut dialog: CopyDialog) {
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
                if v.dirty > 0 {
                    label.push_str(&format!(" · {}", self.lang.count_dirty(v.dirty)));
                }
                label
            })
            .collect();
        if names.is_empty() {
            return;
        }
        let note = dialog.note(self.lang);
        let body = format!("{} →\n{}\n\n{note}", source.label(), names.join("\n"));
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: t.copy_replace.into(),
            body,
            confirm_label: t.copy_replace.into(),
            action: ConfirmAction::ReplaceBookmarks(Box::new(dialog)),
            quitting: false,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub(super) fn apply_copy(&mut self, dialog: CopyDialog) {
        let replacing = dialog.mode == CopyMode::Tree(TreeCopy::Replace);
        let sources = Self::copy_sources(&dialog);
        if self.account_idx(&dialog.source_account).is_none()
            || (dialog.mode == CopyMode::Folder && sources.is_empty())
        {
            self.show_toast("选中的内容已不存在，请重新选择。", ToastKind::Error, None);
            self.modal = None;
            return;
        }
        let mut before: Vec<(String, AcctSnap)> = Vec::new();
        let mut total_added = 0usize;
        let mut total_skipped = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for target in dialog
            .targets
            .iter()
            .filter(|t| t.checked && t.matches(dialog.browser_filter))
        {
            let Some(i) = self.account_idx(&target.account_id) else {
                continue;
            };
            if target.account_id == dialog.source_account || !self.accounts[i].editable() {
                continue;
            }
            let Some(before_snap) = self.snap_at(i) else {
                continue;
            };
            let result = {
                let Some(file) = self.accounts[i].draft_mut() else {
                    continue;
                };
                match dialog.mode {
                    CopyMode::Folder => {
                        ops::copy_nodes_to_folder(file, &target.folder_id, &sources)
                            .map(|stats| (stats.added, stats.skipped, 0))
                    }
                    CopyMode::Tree(mode) => mode
                        .apply(file, dialog.tree())
                        .map(|changes| (changes.added, 0, changes.removed)),
                }
            };
            match result {
                Ok((added, skipped, removed)) => {
                    total_skipped += skipped;
                    if added + removed == 0 {
                        self.accounts[i].staged = Some(before_snap.file);
                        continue;
                    }
                    self.accounts[i].dirty += added + removed;
                    total_added += added;
                    before.push((target.account_id.clone(), before_snap));
                }
                Err(err) => {
                    self.accounts[i].staged = Some(before_snap.file);
                    failures.push(err);
                }
            }
        }
        if before.is_empty() {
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
        let all_affected_live = replacing
            && before
                .iter()
                .all(|(account_id, _)| self.live_connected.contains(account_id));
        self.push_history(before);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        if all_affected_live {
            self.modal = Some(Modal::Save(SaveDialog { error: None }));
            self.after_render_js(js_focus_modal());
        } else {
            self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        }
        let extra = if total_skipped > 0 {
            format!("，跳过重复 {total_skipped} 项")
        } else {
            String::new()
        };
        let mut msg = if replacing {
            self.lang.replaced_accounts(affected)
        } else {
            format!("已复制到 {affected} 个账号：新增 {total_added} 项{extra}。已进入未保存更改。")
        };
        if !failures.is_empty() {
            msg.push_str(&format!("（{} 个目标失败）", failures.len()));
        }
        self.show_toast(msg, ToastKind::Success, Some(ToastAction::Undo));
    }
}
