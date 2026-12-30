#![expect(
    clippy::fn_params_excessive_bools,
    reason = "perform_reorder's after_target flag comes from DropPosition::Before/After, and both call sites state the placement explicitly."
)]

use super::*;

impl AppState {
    // -- move & reorder --------------------------------------------------------

    fn valid_drop_inside(index: &TreeIndex, ids: &[String], target_id: &str) -> bool {
        let Some(target) = index.row(target_id) else {
            return false;
        };
        if !target.is_folder {
            return false;
        }
        ids.iter().any(|id| {
            let Some(entry) = index.row(id) else {
                return false;
            };
            if entry.is_root || entry.parent_id.is_none() {
                return false;
            }
            if entry.is_folder && target.path_ids.iter().any(|p| p == id) {
                return false;
            }
            entry.parent_id.as_deref() != Some(target_id)
        })
    }

    fn valid_drop_reorder(&self, index: &TreeIndex, ids: &[String], target_id: &str) -> bool {
        let Some(folder_id) = self.current_folder_view() else {
            return false;
        };
        if ids.iter().any(|id| id == target_id) {
            return false;
        }
        let Some(target) = index.row(target_id) else {
            return false;
        };
        if target.parent_id.as_deref() != Some(folder_id.as_str()) {
            return false;
        }
        ids.iter().any(|id| {
            index
                .row(id)
                .map(|r| !r.is_root && r.parent_id.as_deref() == Some(folder_id.as_str()))
                .unwrap_or(false)
        })
    }

    pub fn open_move_dialog(&mut self) {
        let entries = self.top_selected();
        if entries.is_empty() {
            return;
        }
        let ids: Vec<String> = entries.into_iter().map(|e| e.id).collect();
        self.open_move_dialog_for(&ids);
    }

    pub fn open_move_dialog_for(&mut self, raw_ids: &[String]) {
        if raw_ids.is_empty() || !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else {
            return;
        };
        let Some(file) = self.accounts[i].staged.as_deref() else {
            return;
        };
        let index = TreeIndex::build(file);
        let entries: Vec<&RowInfo> = raw_ids
            .iter()
            .filter_map(|id| index.row(id))
            .filter(|r| !r.is_root && r.parent_id.is_some())
            .collect();
        if entries.is_empty() {
            return;
        }
        let selected_folder_ids: HashSet<&str> = entries
            .iter()
            .filter(|e| e.is_folder)
            .map(|e| e.id.as_str())
            .collect();
        let mut options: Vec<FolderOption> = Vec::new();
        for folder in folder_options(&index) {
            let is_selected = selected_folder_ids.contains(folder.id.as_str());
            let in_selected_subtree = folder
                .path_ids
                .iter()
                .any(|p| selected_folder_ids.contains(p.as_str()));
            if is_selected || in_selected_subtree {
                continue;
            }
            options.push(folder);
        }
        if options.is_empty() {
            self.show_toast("没有可移动到的其他文件夹。", ToastKind::Error, None);
            return;
        }
        let parent_id = if entries.len() == 1 {
            entries[0].parent_id.clone()
        } else {
            None
        };
        let preferred = options
            .iter()
            .find(|o| Some(&o.id) != parent_id.as_ref())
            .or_else(|| options.first())
            .map(|o| o.id.clone())
            .unwrap_or_default();
        let ids = entries.iter().map(|e| e.id.clone()).collect();
        self.menu = None;
        self.modal = Some(Modal::Move(MoveDialog {
            account_id: self.accounts[i].id().to_string(),
            ids,
            target_folder_id: preferred,
            options,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn set_move_target(&mut self, folder_id: String) {
        if let Some(Modal::Move(dialog)) = self.modal.as_mut() {
            dialog.target_folder_id = folder_id;
        }
    }

    pub fn confirm_move(&mut self) {
        let Some(Modal::Move(dialog)) = self.modal.clone() else {
            return;
        };
        if self.perform_move(&dialog.ids, &dialog.target_folder_id) {
            self.modal = None;
            self.after_render_js(js_focus_root());
        }
    }

    pub fn perform_move(&mut self, ids: &[String], target_folder_id: &str) -> bool {
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(i) = self.current_index() else {
            return false;
        };
        let Some(file) = self.accounts[i].staged.as_deref() else {
            return false;
        };
        let index = TreeIndex::build(file);
        let Some(target) = index.row(target_folder_id) else {
            self.show_toast("目标文件夹不存在。", ToastKind::Error, None);
            return false;
        };
        if !target.is_folder {
            self.show_toast("目标不是文件夹。", ToastKind::Error, None);
            return false;
        }
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let entries: Vec<RowInfo> = index
            .rows
            .iter()
            .filter(|row| selected.contains(row.id.as_str()))
            .filter(|row| !row.is_root && row.parent_id.is_some())
            .filter(|row| row.parent_id.as_deref() != Some(target_folder_id))
            .filter(|row| !(row.is_folder && target.path_ids.iter().any(|p| p == &row.id)))
            .filter(|row| {
                row.ancestor_ids()
                    .iter()
                    .all(|a| !selected.contains(a.as_str()))
            })
            .cloned()
            .collect();
        if entries.is_empty() {
            self.show_toast(
                "不能移动到该位置：选中的项已经在这里，或不能移入自己的子文件夹。",
                ToastKind::Error,
                None,
            );
            return false;
        }
        let Some(before) = self.snap_at(i) else {
            return false;
        };
        let target_name = target.name.clone();
        let target_path = target.path_ids.clone();
        let moved_ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let mut moved = 0usize;
        if let Some(file) = self.accounts[i].draft_mut() {
            for id in moved_ids {
                if let Some(node) = Self::remove_node_from_file(file, &id) {
                    if let Some(folder) = ops::find_folder_mut(file, target_folder_id) {
                        folder.children.push(node);
                        moved += 1;
                    }
                }
            }
        }
        if moved == 0 {
            return false;
        }
        self.record_edit(i, before);
        for id in target_path {
            self.accounts[i].expanded.insert(id);
        }
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_scroll_top(), js_scroll_focus()));
        self.show_toast(
            format!("已移动 {moved} 项到“{target_name}”。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
        true
    }

    /// Intra-folder reorder: move `ids` right before or after `target_id` inside
    /// the currently open folder.
    pub fn perform_reorder(&mut self, ids: &[String], target_id: &str, after_target: bool) -> bool {
        let Some(folder_id) = self.current_folder_view() else {
            return false;
        };
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(i) = self.current_index() else {
            return false;
        };
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if id_set.is_empty() || id_set.contains(target_id) {
            return false;
        }
        let Some(before) = self.snap_at(i) else {
            return false;
        };

        let Some(original) = ops::find_folder(&before, &folder_id) else {
            return false;
        };
        let mut remaining = original
            .children
            .iter()
            .filter(|child| !id_set.contains(child.id.as_str()));
        let Some(pos) = remaining.position(|child| child.id == target_id) else {
            return false;
        };
        let insert_at = pos + usize::from(after_target);
        let Some(folder) = self.accounts[i]
            .draft_mut()
            .and_then(|file| ops::find_folder_mut(file, &folder_id))
        else {
            return false;
        };
        let (extracted, mut remaining): (Vec<_>, Vec<_>) = folder
            .children
            .drain(..)
            .partition(|child| id_set.contains(child.id.as_str()));
        let moved_count = extracted.len();
        let focus_id = extracted.first().map(|n| n.id.clone());
        remaining.splice(insert_at..insert_at, extracted);
        folder.children = remaining;
        if folder
            .children
            .iter()
            .map(|n| &n.id)
            .eq(original.children.iter().map(|n| &n.id))
        {
            self.accounts[i].staged = Some(before);
            return false;
        }
        folder.date_modified = Some(ops::now_chromium_micros());
        self.record_edit(i, before);
        self.drag = None;
        self.menu = None;
        if let (Some(fid), Some(rows)) = (focus_id, self.visible_rows()) {
            if let Some(pos) = rows.iter().position(|r| r.id == fid) {
                self.focus = Some(pos);
                self.last_click = Some(pos);
            }
        }
        self.after_render_js(js_scroll_focus());
        self.show_toast(
            format!("已调整 {moved_count} 项的顺序。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
        true
    }

    /// `Alt+ArrowUp` / `Alt+ArrowDown`: move focused item up/down by 1 in Folder view.
    pub fn nudge_focused(&mut self, delta: i32) -> bool {
        let Some(folder_id) = self.current_folder_view() else {
            return false;
        };
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(rows) = self.visible_rows() else {
            return false;
        };
        let Some(idx) = self.focus else { return false };
        if idx >= rows.len() {
            return false;
        }
        let Ok(delta) = isize::try_from(delta) else {
            return false;
        };
        let Some(next_idx) = idx.checked_add_signed(delta) else {
            return false;
        };
        if next_idx >= rows.len() {
            return false;
        }
        let moved_id = rows[idx].id.clone();
        let Some(i) = self.current_index() else {
            return false;
        };
        let Some(before) = self.snap_at(i) else {
            return false;
        };
        if let Some(file) = self.accounts[i].draft_mut() {
            if let Some(folder) = ops::find_folder_mut(file, &folder_id) {
                if idx < folder.children.len() && next_idx < folder.children.len() {
                    folder.children.swap(idx, next_idx);
                    folder.date_modified = Some(ops::now_chromium_micros());
                } else {
                    return false;
                }
            }
        }
        self.record_edit(i, before);
        self.focus = Some(next_idx);
        self.last_click = Some(next_idx);
        self.selection.clear();
        self.selection.insert(moved_id);
        self.after_render_js(js_scroll_focus());
        true
    }

    // -- drag & drop (same account only) --------------------------------------

    pub fn drag_ids_for(&self, row_id: &str) -> Vec<String> {
        let Some(rows) = self.visible_rows() else {
            return Vec::new();
        };
        let Some(row) = rows.iter().find(|r| r.id == row_id) else {
            return Vec::new();
        };
        if row.is_root || row.parent_id.is_none() {
            return Vec::new();
        }
        if self.selection.contains(row_id) {
            let top: Vec<String> = self.top_selected().into_iter().map(|r| r.id).collect();
            if !top.is_empty() {
                return top;
            }
        }
        vec![row_id.to_string()]
    }

    pub fn begin_drag(&mut self, row_id: &str) {
        if !self.current_editable() {
            return;
        }
        let ids = self.drag_ids_for(row_id);
        if ids.is_empty() {
            return;
        }
        self.menu = None;
        self.renaming = None;
        self.drag = Some(DragState {
            ids,
            hover: None,
            hover_account: None,
        });
    }

    pub fn drag_over_pos(&mut self, target_id: &str, pos: DropPosition) -> bool {
        let Some(drag) = self.drag.clone() else {
            return false;
        };
        let Some((index, _)) = self.current_visible() else {
            return false;
        };
        let valid = match pos {
            DropPosition::Inside => Self::valid_drop_inside(&index, &drag.ids, target_id),
            DropPosition::Before | DropPosition::After => {
                self.valid_drop_reorder(&index, &drag.ids, target_id)
            }
        };
        if valid {
            if let Some(d) = self.drag.as_mut() {
                d.hover_account = None;
                let next = (target_id.to_string(), pos);
                if d.hover.as_ref() != Some(&next) {
                    d.hover = Some(next);
                }
            }
        } else if let Some(d) = self.drag.as_mut() {
            if d.hover.as_ref().map(|(id, _)| id.as_str()) == Some(target_id) {
                d.hover = None;
            }
        }
        valid
    }

    pub fn drag_leave(&mut self, target_id: &str) {
        if let Some(d) = self.drag.as_mut() {
            if d.hover.as_ref().map(|(id, _)| id.as_str()) == Some(target_id) {
                d.hover = None;
            }
        }
    }

    /// Highlight another account in the left rail as a cross-account copy drop target.
    pub fn drag_over_account(&mut self, target_account_id: &str) -> bool {
        if self.drag.is_none() || target_account_id == self.current {
            return false;
        }
        let valid = self
            .accounts
            .iter()
            .any(|a| a.id() == target_account_id && a.editable());
        if valid {
            if let Some(d) = self.drag.as_mut() {
                d.hover = None;
                if d.hover_account.as_deref() != Some(target_account_id) {
                    d.hover_account = Some(target_account_id.to_owned());
                }
            }
        }
        valid
    }

    pub fn drag_leave_account(&mut self, target_account_id: &str) {
        if let Some(d) = self.drag.as_mut() {
            if d.hover_account.as_deref() == Some(target_account_id) {
                d.hover_account = None;
            }
        }
    }

    /// Drop dragged bookmarks/folders directly onto another account in the left rail
    /// to safely append them into its Bookmark Bar (skipping duplicate URLs).
    pub fn drop_on_account(&mut self, target_account_id: &str) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if target_account_id == self.current || drag.ids.is_empty() {
            return false;
        }
        self.quick_copy_ids_to_account(&drag.ids, target_account_id)
    }

    pub fn drop_on(&mut self, target_id: &str, fallback_pos: DropPosition) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        let pos = match &drag.hover {
            Some((id, p)) if id == target_id => *p,
            _ => fallback_pos,
        };
        match pos {
            DropPosition::Inside => self.perform_move(&drag.ids, target_id),
            DropPosition::Before => self.perform_reorder(&drag.ids, target_id, false),
            DropPosition::After => self.perform_reorder(&drag.ids, target_id, true),
        }
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }
}
