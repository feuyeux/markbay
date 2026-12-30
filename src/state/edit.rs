use super::*;

impl AppState {
    pub(super) fn remove_node_from_file(
        file: &mut BookmarksFile,
        id: &str,
    ) -> Option<BookmarkNode> {
        fn remove_from(node: &mut BookmarkNode, id: &str) -> Option<BookmarkNode> {
            if let Some(pos) = node.children.iter().position(|c| c.id == id) {
                return Some(node.children.remove(pos));
            }
            for child in &mut node.children {
                if let Some(found) = remove_from(child, id) {
                    return Some(found);
                }
            }
            None
        }
        for root in file.roots.in_order_mut() {
            if let Some(found) = remove_from(root, id) {
                return Some(found);
            }
        }
        None
    }

    // -- rename ----------------------------------------------------------------

    pub fn start_rename(&mut self, id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else {
            return;
        };
        let Some(file) = self.accounts[i].staged.as_deref() else {
            return;
        };
        let Some(node) = ops::find_node(file, id) else {
            return;
        };
        if ops::is_root_id(file, &node.id) {
            self.show_toast("浏览器根文件夹不能重命名。", ToastKind::Info, None);
            return;
        }
        let value = node.name.clone();
        self.renaming = Some(RenameState {
            id: id.to_string(),
            value,
        });
        self.menu = None;
        self.drag = None;
        self.after_render_js(js_focus_rename());
    }

    pub fn set_rename_value(&mut self, value: String) {
        if let Some(ren) = self.renaming.as_mut() {
            ren.value = value;
        }
    }

    pub fn cancel_rename(&mut self) {
        if self.renaming.take().is_some() {
            self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(ren) = self.renaming.take() else {
            return;
        };
        let new_name = ren.value.trim().to_string();
        if new_name.is_empty() {
            self.show_toast("名称不能为空，已保留原名称。", ToastKind::Error, None);
            self.after_render_js(js_focus_root());
            return;
        }
        let Some(i) = self.current_index() else {
            self.after_render_js(js_focus_root());
            return;
        };
        if !self.ensure_editable_current() {
            self.after_render_js(js_focus_root());
            return;
        }
        let current_name = self.accounts[i]
            .staged
            .as_deref()
            .and_then(|f| ops::find_node(f, &ren.id))
            .map(|n| n.name.clone());
        let Some(current_name) = current_name else {
            self.after_render_js(js_focus_root());
            return;
        };
        if current_name == new_name {
            self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
            return;
        }
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let now = ops::now_chromium_micros();
        let mut changed = false;
        if let Some(file) = self.accounts[i].draft_mut() {
            if let Some(node) = ops::find_node_mut(file, &ren.id) {
                node.name = new_name;
                if node.is_folder() {
                    node.date_modified = Some(now);
                }
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.record_edit(i, before);
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
    }

    // -- delete ----------------------------------------------------------------

    pub fn delete_ids(&mut self, raw_ids: &[String]) {
        if raw_ids.is_empty() {
            return;
        }
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else {
            return;
        };
        let ids: Vec<String> = {
            let Some(file) = self.accounts[i].staged.as_deref() else {
                return;
            };
            raw_ids
                .iter()
                .filter(|id| !ops::is_root_id(file, id))
                .cloned()
                .collect()
        };
        if ids.is_empty() {
            self.show_toast("浏览器根文件夹不能删除。", ToastKind::Info, None);
            return;
        }
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let mut removed = 0usize;
        if let Some(file) = self.accounts[i].draft_mut() {
            for id in &ids {
                if Self::remove_node_from_file(file, id).is_some() {
                    removed += 1;
                }
            }
        }
        if removed == 0 {
            return;
        }
        self.record_edit(i, before);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_scroll_top(), js_scroll_focus()));
        self.show_toast(
            format!("已删除 {removed} 项并实时同步到浏览器。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }

    pub fn delete_selected(&mut self) {
        let ids: Vec<String> = self
            .top_selected()
            .into_iter()
            .filter(|r| !r.is_root && r.parent_id.is_some())
            .map(|r| r.id)
            .collect();
        self.delete_ids(&ids);
    }

    // -- create / edit ---------------------------------------------------------

    pub(super) fn default_target_folder_id(&self) -> Option<String> {
        if let Some(fid) = self.current_folder_view() {
            return Some(fid);
        }
        self.current_account()
            .and_then(|a| a.staged.as_deref())
            .map(|f| f.roots.bookmark_bar.id.clone())
    }

    pub fn create_new_folder(&mut self) {
        let Some(folder_id) = self.default_target_folder_id() else {
            return;
        };
        self.create_new_folder_in(&folder_id);
    }

    pub fn create_new_folder_in(&mut self, folder_id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else {
            return;
        };
        let exists = self.accounts[i]
            .staged
            .as_deref()
            .and_then(|f| ops::find_folder(f, folder_id))
            .is_some();
        if !exists {
            return;
        }
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let new_id = self.accounts[i]
            .staged
            .as_deref()
            .map(|f| ops::max_node_id(f).saturating_add(1).max(1).to_string())
            .unwrap_or_else(|| "1".to_string());
        let now = ops::now_chromium_micros();
        let mut node =
            BookmarkNode::folder(new_id.clone(), ops::new_guid(), "新建文件夹", Vec::new());
        node.date_added = Some(now.clone());
        node.date_modified = Some(now);
        let mut inserted = false;
        if let Some(file) = self.accounts[i].draft_mut() {
            if let Some(folder) = ops::find_folder_mut(file, folder_id) {
                folder.children.push(node);
                inserted = true;
            }
        }
        if !inserted {
            return;
        }
        self.record_edit(i, before);
        self.search.clear();
        self.accounts[i].view = View::Folder(folder_id.to_string());
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        self.expand_folder(folder_id);
        self.renaming = Some(RenameState {
            id: new_id,
            value: "新建文件夹".to_string(),
        });
        self.after_render_js(format!("{} {}", js_scroll_bottom(), js_focus_rename()));
    }

    pub fn open_new_bookmark(&mut self) {
        let Some(folder_id) = self.default_target_folder_id() else {
            return;
        };
        self.open_new_bookmark_in(&folder_id);
    }

    pub fn open_new_bookmark_in(&mut self, folder_id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let options = self
            .current_account()
            .and_then(|a| a.staged.as_deref())
            .map(TreeIndex::build)
            .map(|idx| folder_options(&idx))
            .unwrap_or_default();
        if options.is_empty() {
            return;
        }
        let target = if options.iter().any(|o| o.id == folder_id) {
            folder_id.to_string()
        } else {
            options[0].id.clone()
        };
        self.menu = None;
        self.modal = Some(Modal::NewBookmark(NewBookmarkDialog {
            folder_id: target,
            options,
            title: String::new(),
            url: String::new(),
            error: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn submit_new_bookmark(&mut self) {
        let Some(Modal::NewBookmark(dialog)) = self.modal.clone() else {
            return;
        };
        let url = match ops::normalize_http_url(&dialog.url) {
            Some(url) => url,
            None => {
                if let Some(Modal::NewBookmark(d)) = self.modal.as_mut() {
                    d.error = Some(
                        "请输入有效的 http / https 网址，例如 https://example.com。".to_string(),
                    );
                }
                self.after_render_js(js_focus_modal());
                return;
            }
        };
        let Some(i) = self.current_index() else {
            return;
        };
        if !self.ensure_editable_current() {
            self.modal = None;
            return;
        }
        let folder_ok = self.accounts[i]
            .staged
            .as_deref()
            .and_then(|f| ops::find_folder(f, &dialog.folder_id))
            .is_some();
        if !folder_ok {
            self.modal = None;
            return;
        }
        let title = {
            let t = dialog.title.trim();
            if t.is_empty() {
                let host = ops::host_of(&url);
                if host.is_empty() {
                    "未命名书签".to_string()
                } else {
                    host
                }
            } else {
                t.to_string()
            }
        };
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let new_id = self.accounts[i]
            .staged
            .as_deref()
            .map(|f| ops::max_node_id(f).saturating_add(1).max(1).to_string())
            .unwrap_or_else(|| "1".to_string());
        let mut node = BookmarkNode::link(new_id, ops::new_guid(), title.clone(), url);
        node.date_added = Some(ops::now_chromium_micros());
        let mut inserted = false;
        if let Some(file) = self.accounts[i].draft_mut() {
            if let Some(folder) = ops::find_folder_mut(file, &dialog.folder_id) {
                folder.children.push(node);
                inserted = true;
            }
        }
        if !inserted {
            return;
        }
        self.record_edit(i, before);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.modal = None;
        self.after_render_js(format!("{} {}", js_scroll_bottom(), js_focus_root()));
        self.show_toast(
            format!("已添加“{title}”并实时同步到浏览器。"),
            ToastKind::Success,
            Some(ToastAction::Undo),
        );
    }

    pub fn open_edit_bookmark(&mut self, id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else {
            return;
        };
        let Some(file) = self.accounts[i].staged.as_deref() else {
            return;
        };
        let index = TreeIndex::build(file);
        let Some(row) = index.row(id) else { return };
        if row.is_folder {
            self.start_rename(id);
            return;
        }
        let title = row.name.clone();
        let url = row.url.clone().unwrap_or_default();
        let folder_path = row.folder_path_text();
        let added_date = format_chromium_date(row.date_added.as_deref());
        let original_folder_id = row
            .parent_id
            .clone()
            .unwrap_or_else(|| file.roots.bookmark_bar.id.clone());
        let options = folder_options(&index);
        self.menu = None;
        self.modal = Some(Modal::EditBookmark(EditBookmarkDialog {
            id: id.to_string(),
            title,
            url,
            folder_id: original_folder_id.clone(),
            original_folder_id,
            options,
            folder_path,
            added_date,
            error: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn submit_edit_bookmark(&mut self) {
        let Some(Modal::EditBookmark(dialog)) = self.modal.clone() else {
            return;
        };
        let new_title = dialog.title.trim().to_string();
        if new_title.is_empty() {
            if let Some(Modal::EditBookmark(d)) = self.modal.as_mut() {
                d.error = Some("标题不能为空。".to_string());
            }
            return;
        }
        let new_url = match ops::normalize_http_url(&dialog.url) {
            Some(url) => url,
            None => {
                if let Some(Modal::EditBookmark(d)) = self.modal.as_mut() {
                    d.error = Some("请输入有效的 http / https 网址。".to_string());
                }
                return;
            }
        };
        let Some(i) = self.current_index() else {
            return;
        };
        if !self.ensure_editable_current() {
            self.modal = None;
            return;
        }
        let previous = self.accounts[i]
            .staged
            .as_deref()
            .and_then(|f| ops::find_node(f, &dialog.id))
            .map(|n| (n.name.clone(), n.url.clone().unwrap_or_default()));
        let Some((prev_title, prev_url)) = previous else {
            self.modal = None;
            return;
        };
        let moved_folder = dialog.folder_id != dialog.original_folder_id
            && self.accounts[i]
                .staged
                .as_deref()
                .and_then(|f| ops::find_folder(f, &dialog.folder_id))
                .is_some();
        if prev_title == new_title && prev_url == new_url && !moved_folder {
            self.modal = None;
            self.after_render_js(js_focus_root());
            return;
        }
        let Some(before) = self.snap_at(i) else {
            return;
        };
        let mut changed = false;
        if let Some(file) = self.accounts[i].draft_mut() {
            if let Some(node) = ops::find_node_mut(file, &dialog.id) {
                node.name = new_title;
                node.url = Some(new_url);
                changed = true;
            }
            if changed && moved_folder {
                if let Some(node) = Self::remove_node_from_file(file, &dialog.id) {
                    if let Some(target_folder) = ops::find_folder_mut(file, &dialog.folder_id) {
                        target_folder.children.push(node);
                    }
                }
            }
        }
        if !changed {
            self.modal = None;
            return;
        }
        self.record_edit(i, before);
        if moved_folder {
            self.expand_folder(&dialog.folder_id);
        }
        self.modal = None;
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
        self.show_toast(
            "书签已更新并实时同步到浏览器。",
            ToastKind::Success,
            Some(ToastAction::Undo),
        );
    }

    /// One-click safe cleanup: delete all extra duplicate copies (keeping the 1st in each group).
    pub fn cleanup_duplicate_extras(&mut self) {
        let Some((_, model)) = self.current_visible() else {
            return;
        };
        if model.kind != ListKind::Duplicates {
            return;
        }
        let extra_ids: Vec<String> = model
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().skip(1).map(|r| r.id.clone()))
            .collect();
        if extra_ids.is_empty() {
            return;
        }
        self.delete_ids(&extra_ids);
    }

    /// One-click safe cleanup for a single duplicate URL group (keeps the 1st copy).
    pub fn cleanup_group_extras(&mut self, canonical_url: &str) {
        let Some((_, model)) = self.current_visible() else {
            return;
        };
        if model.kind != ListKind::Duplicates {
            return;
        }
        let Some(group) = model.groups.iter().find(|g| g.url == canonical_url) else {
            return;
        };
        let extra_ids: Vec<String> = group.rows.iter().skip(1).map(|r| r.id.clone()).collect();
        if extra_ids.is_empty() {
            return;
        }
        self.delete_ids(&extra_ids);
    }

    /// One-click safe cleanup: delete all non-root empty folders in the current account.
    pub fn cleanup_empty_folders(&mut self) {
        let Some(file) = self
            .current_account()
            .and_then(|account| account.staged.as_deref())
        else {
            return;
        };
        let empty_ids = ops::empty_folder_ids(file);
        if empty_ids.is_empty() {
            return;
        }
        self.delete_ids(&empty_ids);
    }
}
