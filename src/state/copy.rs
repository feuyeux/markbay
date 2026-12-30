#![expect(
    clippy::fn_params_excessive_bools,
    reason = "copy_check_all mirrors the select-all and clear-all button states; both call sites already make the boolean intent explicit."
)]

use super::*;
use crate::i18n::tr;
use ops::TreeCopy;

/// Whether the copy dialog operates on the whole source account or specific selected items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyScope {
    WholeTree,
    Selection,
}

/// Safe additive merge vs full destructive replacement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyMode {
    Merge,
    Replace,
}

/// Which root folder in destination accounts receives copied selection items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetRootRole {
    BookmarkBar,
    Other,
}

impl TargetRootRole {
    fn folder_id(self, file: &BookmarksFile) -> &str {
        match self {
            Self::BookmarkBar => &file.roots.bookmark_bar.id,
            Self::Other => &file.roots.other.id,
        }
    }
}

#[derive(Clone)]
pub struct CopyTarget {
    search_text: String,
    pub browser: Browser,
    pub account_id: String,
    pub checked: bool,
}

#[derive(Clone)]
pub struct CopyDialog {
    pub scope: CopyScope,
    pub mode: CopyMode,
    pub target_root: TargetRootRole,
    pub browser_filter: Option<Browser>,
    source: Arc<BookmarksFile>,
    pub source_nodes: Vec<BookmarkNode>,
    reviewed: HashMap<String, Arc<BookmarksFile>>,
    pub source_account: String,
    pub targets: Vec<CopyTarget>,
    pub filter: String,
}

#[derive(Clone)]
pub struct CopyTargetView {
    pub removed: usize,
    pub skipped: usize,
    pub account_id: String,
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

fn preview_whole_merge(target: &BookmarksFile, source: &BookmarksFile) -> ops::CopyStats {
    let mut total = ops::CopyStats::default();
    let pairs = [
        (
            &target.roots.bookmark_bar.id,
            &source.roots.bookmark_bar.children,
        ),
        (&target.roots.other.id, &source.roots.other.children),
        (&target.roots.synced.id, &source.roots.synced.children),
    ];
    for (root_id, children) in pairs {
        let stats = ops::copy_preview(target, root_id, children);
        total.added += stats.added;
        total.skipped += stats.skipped;
        total.folders += stats.folders;
        total.links += stats.links;
    }
    total
}

fn apply_whole_merge(
    target: &mut BookmarksFile,
    source: &BookmarksFile,
) -> Result<ops::CopyStats, ops::CopyError> {
    let mut total = ops::CopyStats::default();
    let root_ids = [
        target.roots.bookmark_bar.id.to_owned(),
        target.roots.other.id.to_owned(),
        target.roots.synced.id.to_owned(),
    ];
    let src_roots = source.roots_in_order();
    for (root_id, src_root) in root_ids.iter().zip(src_roots) {
        let stats = ops::copy_nodes_to_folder(target, root_id, &src_root.children)?;
        total.added += stats.added;
        total.skipped += stats.skipped;
        total.folders += stats.folders;
        total.links += stats.links;
    }
    Ok(total)
}

fn count_nodes_links_folders(nodes: &[BookmarkNode]) -> (usize, usize) {
    fn walk(list: &[BookmarkNode], links: &mut usize, folders: &mut usize) {
        for n in list {
            if n.is_folder() {
                *folders += 1;
                walk(&n.children, links, folders);
            } else {
                *links += 1;
            }
        }
    }
    let mut links = 0;
    let mut folders = 0;
    walk(nodes, &mut links, &mut folders);
    (links, folders)
}

impl CopyDialog {
    /// Complete source tree snapshot (used for WholeTree copy and freshness checks).
    pub fn tree(&self) -> &BookmarksFile {
        &self.source
    }

    pub fn source_counts(&self) -> (usize, usize) {
        match self.scope {
            CopyScope::WholeTree => {
                let links = self.source.link_count();
                let folders = self.source.node_count() - self.source.roots_in_order().len() - links;
                (links, folders)
            }
            CopyScope::Selection => count_nodes_links_folders(&self.source_nodes),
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
        if self.mode == CopyMode::Merge {
            return match self.scope {
                CopyScope::Selection => t.copy_merge_selection_note,
                CopyScope::WholeTree => t.copy_merge_all_note,
            };
        }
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
    // -- copy to many (supports both safe selection/merge & full replacement) ---

    pub fn open_copy_dialog(&mut self) {
        self.open_copy_with(
            CopyScope::WholeTree,
            CopyMode::Replace,
            None,
            Vec::new(),
            None,
        );
    }

    pub fn open_cross_browser_copy(&mut self) {
        if let Some(source) = self.current_account() {
            let target = other_browser(source.loaded.info.browser);
            self.open_copy_with(
                CopyScope::WholeTree,
                CopyMode::Replace,
                Some(target),
                Vec::new(),
                None,
            );
        }
    }

    /// Context-aware copy: copies currently selected items safely in Merge mode,
    /// falling back to whole-tree copy when nothing is selected.
    pub fn open_copy_selected(&mut self) {
        let ids: Vec<String> = self.top_selected().into_iter().map(|r| r.id).collect();
        if ids.is_empty() {
            self.open_copy_dialog();
        } else {
            self.open_copy_for_ids(&ids);
        }
    }

    /// Copy specific bookmark/folder IDs safely in Merge mode into chosen accounts.
    pub fn open_copy_for_ids(&mut self, ids: &[String]) {
        let nodes = self.extract_source_nodes(ids);
        if nodes.is_empty() {
            self.open_copy_dialog();
            return;
        }
        self.open_copy_with(CopyScope::Selection, CopyMode::Merge, None, nodes, None);
    }

    fn extract_source_nodes(&self, ids: &[String]) -> Vec<BookmarkNode> {
        let Some(file) = self
            .current_account()
            .and_then(|account| account.staged.as_deref())
        else {
            return Vec::new();
        };
        let index = TreeIndex::build(file);
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        index
            .rows
            .iter()
            .filter(|row| {
                selected.contains(row.id.as_str())
                    && !row.is_root
                    && row.parent_id.is_some()
                    && row
                        .ancestor_ids()
                        .iter()
                        .all(|anc| !selected.contains(anc.as_str()))
            })
            .filter_map(|row| ops::find_node(file, &row.id).cloned())
            .collect()
    }

    fn open_copy_with(
        &mut self,
        scope: CopyScope,
        mode: CopyMode,
        browser_filter: Option<Browser>,
        source_nodes: Vec<BookmarkNode>,
        precheck_target: Option<&str>,
    ) {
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
                    checked: precheck_target == Some(a.id()),
                })
            })
            .collect();
        self.menu = None;
        self.renaming = None;
        self.modal = Some(Modal::Copy(CopyDialog {
            scope,
            mode,
            target_root: TargetRootRole::BookmarkBar,
            browser_filter,
            source,
            source_nodes,
            source_account,
            reviewed: HashMap::new(),
            targets,
            filter: String::new(),
        }));
        self.after_render_js(js_focus_modal());
    }

    /// Direct drag-and-drop onto an account in the left rail:
    /// safely copies items into that account's Bookmark Bar (deduplicating URLs),
    /// or opens the Copy dialog pre-checked if that cloud account still needs connection.
    pub(super) fn quick_copy_ids_to_account(
        &mut self,
        ids: &[String],
        target_account_id: &str,
    ) -> bool {
        let nodes = self.extract_source_nodes(ids);
        if nodes.is_empty() {
            return false;
        }
        let Some(target_idx) = self.account_idx(target_account_id) else {
            return false;
        };
        if !self.accounts[target_idx].editable() {
            self.show_toast("目标账号当前不可编辑。", ToastKind::Error, None);
            return false;
        }
        let needs_conn = self.accounts[target_idx].needs_live_bridge()
            && !self.live_connected.contains(target_account_id);
        if needs_conn {
            self.open_copy_with(
                CopyScope::Selection,
                CopyMode::Merge,
                None,
                nodes,
                Some(target_account_id),
            );
            return false;
        }
        let Some(before_snap) = self.snap_at(target_idx) else {
            return false;
        };
        let target_label = self.accounts[target_idx].display_name();
        let root_id = before_snap.roots.bookmark_bar.id.as_str();
        let result = {
            let Some(file) = self.accounts[target_idx].draft_mut() else {
                return false;
            };
            ops::copy_nodes_to_folder(file, root_id, &nodes)
        };
        match result {
            Ok(stats) if stats.added == 0 => {
                self.accounts[target_idx].staged = Some(before_snap);
                self.show_toast(
                    self.lang.copy_drag_all_duplicate(&target_label),
                    ToastKind::Info,
                    None,
                );
                false
            }
            Ok(stats) => {
                self.push_history(vec![(target_account_id.to_owned(), before_snap)]);
                self.queue_live_sync(target_idx, BackupPolicy::Throttled);
                self.show_toast(
                    self.lang
                        .copy_drag_done(&target_label, stats.added, stats.skipped),
                    ToastKind::Success,
                    Some(ToastAction::Undo),
                );
                true
            }
            Err(err) => {
                self.accounts[target_idx].staged = Some(before_snap);
                self.show_toast(err.to_string(), ToastKind::Error, None);
                false
            }
        }
    }

    pub fn copy_set_mode(&mut self, mode: CopyMode) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if dialog.scope == CopyScope::WholeTree {
                dialog.mode = mode;
            }
        }
    }

    pub fn copy_set_target_root(&mut self, role: TargetRootRole) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            dialog.target_root = role;
        }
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
            let (added, removed, skipped) = if !target.checked {
                (0, 0, 0)
            } else if dialog.mode == CopyMode::Replace {
                let c = TreeCopy::Replace.preview(file, dialog.tree());
                (c.added, c.removed, 0)
            } else if dialog.scope == CopyScope::Selection {
                let root_id = dialog.target_root.folder_id(file);
                let s = ops::copy_preview(file, root_id, &dialog.source_nodes);
                (s.added, 0, s.skipped)
            } else {
                let s = preview_whole_merge(file, dialog.tree());
                (s.added, 0, s.skipped)
            };
            let display_name = account.display_name();
            views.push(CopyTargetView {
                account_id: target.account_id.clone(),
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
                added,
                removed,
                skipped,
            });
        }
        views
    }

    pub fn confirm_copy(&mut self) {
        let Some(Modal::Copy(dialog)) = self.modal.clone() else {
            return;
        };
        if dialog.mode == CopyMode::Merge {
            self.apply_merge_copy(dialog);
        } else {
            self.review_replacement(dialog);
        }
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

    fn apply_merge_copy(&mut self, dialog: CopyDialog) {
        if self.copy_waiting_for_bridge(&dialog) {
            return;
        }
        let mut before: Vec<(String, Arc<BookmarksFile>)> = Vec::new();
        let mut touched_indices: Vec<usize> = Vec::new();
        let mut failures: Vec<String> = Vec::new();
        let mut total_added = 0usize;
        let mut total_skipped = 0usize;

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
            let root_id = dialog.target_root.folder_id(&before_snap).to_owned();
            let result = {
                let Some(file) = self.accounts[i].draft_mut() else {
                    continue;
                };
                match dialog.scope {
                    CopyScope::Selection => {
                        ops::copy_nodes_to_folder(file, &root_id, &dialog.source_nodes)
                    }
                    CopyScope::WholeTree => apply_whole_merge(file, dialog.tree()),
                }
            };
            match result {
                Ok(stats) => {
                    total_skipped += stats.skipped;
                    if stats.added == 0 {
                        self.accounts[i].staged = Some(before_snap);
                        continue;
                    }
                    total_added += stats.added;
                    touched_indices.push(i);
                    before.push((target.account_id.clone(), before_snap));
                }
                Err(err) => {
                    self.accounts[i].staged = Some(before_snap);
                    failures.push(err.to_string());
                }
            }
        }
        if before.is_empty() {
            let msg = if !failures.is_empty() {
                format!("同步失败：{}", failures.join("；"))
            } else {
                tr(self.lang).copy_all_duplicates.to_owned()
            };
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
        self.reset_row_interactions();
        self.modal = None;
        for i in touched_indices {
            self.queue_live_sync(i, BackupPolicy::Always);
        }
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        let mut msg = self
            .lang
            .merged_accounts(affected, total_added, total_skipped);
        if !failures.is_empty() {
            msg.push_str(&format!("（{} 个目标失败）", failures.len()));
        }
        self.show_toast(msg, ToastKind::Success, Some(ToastAction::Undo));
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
        dialog.filter.clear();
        let mut names = Vec::new();
        dialog.reviewed.clear();
        for target in &dialog.targets {
            if !target.checked || !target.matches(dialog.browser_filter) {
                continue;
            }
            let Some(i) = self.account_idx(&target.account_id) else {
                continue;
            };
            let account = &self.accounts[i];
            let Some(file) = account.staged.as_ref() else {
                continue;
            };
            if ops::semantic_equal(file, dialog.tree()) {
                continue;
            }
            let mut label = account.label();
            let email = account_email(&account.loaded.info);
            if !email.is_empty() {
                label.push_str(&format!(" ({email})"));
            }
            names.push(label);
            dialog
                .reviewed
                .insert(target.account_id.clone(), Arc::clone(file));
        }
        if names.is_empty() {
            return;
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
        if self.copy_waiting_for_bridge(&dialog) {
            self.modal = Some(Modal::Copy(dialog));
            return;
        }
        let changed = |id: &str, expected: &BookmarksFile| {
            self.account_idx(id)
                .filter(|&i| self.accounts[i].editable())
                .and_then(|i| self.accounts[i].staged.as_deref())
                .is_none_or(|file| !ops::semantic_equal(file, expected))
        };
        if changed(&dialog.source_account, dialog.tree())
            || dialog.reviewed.iter().any(|(id, file)| changed(id, file))
        {
            self.modal = None;
            self.show_toast(
                "书签或账号状态已变化，请重新选择并确认复制。",
                ToastKind::Error,
                None,
            );
            return;
        }
        let mut before: Vec<(String, Arc<BookmarksFile>)> = Vec::new();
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
                TreeCopy::Replace.apply(file, dialog.tree())
            };
            match result {
                Ok(changes) => {
                    if changes.added + changes.removed == 0 {
                        self.accounts[i].staged = Some(before_snap);
                        continue;
                    }
                    touched_indices.push(i);
                    before.push((target.account_id.clone(), before_snap));
                }
                Err(err) => {
                    self.accounts[i].staged = Some(before_snap);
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
        self.reset_row_interactions();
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
