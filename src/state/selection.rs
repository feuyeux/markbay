#![expect(
    clippy::fn_params_excessive_bools,
    reason = "row_click mirrors the DOM ctrl/shift modifiers and handles them together; a bespoke enum would duplicate browser semantics."
)]

use super::*;

impl AppState {
    // -- selection / focus / clipboard ----------------------------------------

    pub fn top_selected(&self) -> Vec<RowInfo> {
        let Some((index, _)) = self.current_visible() else {
            return Vec::new();
        };
        let selected: HashSet<&str> = self.selection.iter().map(String::as_str).collect();
        index
            .rows
            .iter()
            .filter(|row| {
                if !selected.contains(row.id.as_str()) || row.is_root || row.parent_id.is_none() {
                    return false;
                }
                row.ancestor_ids()
                    .iter()
                    .all(|ancestor| !selected.contains(ancestor.as_str()))
            })
            .cloned()
            .collect()
    }

    pub fn row_click(&mut self, id: &str, ctrl: bool, shift: bool) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        let Some(pos) = rows.iter().position(|r| r.id == id) else {
            return;
        };
        if shift {
            if let Some(last) = self.last_click {
                if last < rows.len() {
                    let (start, end) = if last <= pos {
                        (last, pos)
                    } else {
                        (pos, last)
                    };
                    if !ctrl {
                        self.selection.clear();
                    }
                    for row in &rows[start..=end] {
                        self.selection.insert(row.id.clone());
                    }
                }
            } else {
                self.selection.clear();
                self.selection.insert(id.to_string());
            }
        } else if ctrl {
            if !self.selection.remove(id) {
                self.selection.insert(id.to_string());
            }
        } else {
            self.selection.clear();
            self.selection.insert(id.to_string());
        }
        self.focus = Some(pos);
        self.last_click = Some(pos);
        self.renaming = None;
        self.menu = None;
    }

    pub fn toggle_check(&mut self, id: &str, idx: usize) {
        if !self.selection.remove(id) {
            self.selection.insert(id.to_string());
        }
        self.focus = Some(idx);
        self.last_click = Some(idx);
        self.menu = None;
    }

    pub fn select_all(&mut self) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        self.selection = rows.iter().map(|r| r.id.clone()).collect();
        if !rows.is_empty() {
            self.focus = Some(rows.len() - 1);
            self.last_click = Some(rows.len() - 1);
        }
    }

    pub fn toggle_select_all(&mut self) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let all_selected = rows.iter().all(|r| self.selection.contains(&r.id));
        if all_selected {
            self.clear_selection();
        } else {
            self.select_all();
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        if self
            .toast
            .as_ref()
            .map(|t| t.action.is_none())
            .unwrap_or(false)
        {
            self.close_toast();
        }
    }

    /// In Duplicates view: toggle selection of all extra copies (keeping the 1st
    /// copy in every group) for user review. Never auto-deletes.
    pub fn select_duplicate_extras(&mut self) {
        let Some((_, model)) = self.current_visible() else {
            return;
        };
        if model.kind != ListKind::Duplicates || model.groups.is_empty() {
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
        let all_already = extra_ids.iter().all(|id| self.selection.contains(id));
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        if all_already {
            self.close_toast();
            return;
        }
        let count = extra_ids.len();
        for id in extra_ids {
            self.selection.insert(id);
        }
        self.show_toast(
            format!("已勾选 {count} 条多余重复书签（每组保留第 1 条），核对后可点击删除。"),
            ToastKind::Info,
            None,
        );
    }

    /// Select all extra copies (keeping the first) inside one duplicate group.
    pub fn select_group_extras(&mut self, canonical_url: &str) {
        let Some((_, model)) = self.current_visible() else {
            return;
        };
        if model.kind != ListKind::Duplicates {
            return;
        }
        let Some(group) = model.groups.iter().find(|g| g.url == canonical_url) else {
            return;
        };
        let extras: Vec<&str> = group.rows.iter().skip(1).map(|r| r.id.as_str()).collect();
        let all_checked =
            !extras.is_empty() && extras.iter().all(|id| self.selection.contains(*id));
        if all_checked {
            for id in extras {
                self.selection.remove(id);
            }
        } else {
            for id in extras {
                self.selection.insert(id.to_string());
            }
        }
    }

    pub fn toggle_focus_selection(&mut self) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        let Some(idx) = self.focus else { return };
        let Some(row) = rows.get(idx) else { return };
        if !self.selection.remove(&row.id) {
            self.selection.insert(row.id.clone());
        }
        self.last_click = Some(idx);
    }

    pub fn move_focus(&mut self, delta: i32) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let last = rows.len() - 1;
        let Ok(delta) = isize::try_from(delta) else {
            return;
        };
        let next = match self.focus {
            None => {
                if delta >= 0 {
                    0
                } else {
                    last
                }
            }
            Some(cur) => cur.saturating_add_signed(delta).min(last),
        };
        self.focus = Some(next);
        self.after_render_js(js_scroll_focus());
    }

    /// `Shift+ArrowUp` / `Shift+ArrowDown` range selection extension.
    pub fn move_focus_extend(&mut self, delta: i32) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let last = rows.len() - 1;
        let Ok(delta) = isize::try_from(delta) else {
            return;
        };
        let cur = self.focus.unwrap_or(0);
        let anchor = self.last_click.unwrap_or(cur).min(rows.len() - 1);
        let next = cur.saturating_add_signed(delta).min(last);
        let (start, end) = if anchor <= next {
            (anchor, next)
        } else {
            (next, anchor)
        };
        self.selection.clear();
        for row in &rows[start..=end] {
            self.selection.insert(row.id.clone());
        }
        self.focus = Some(next);
        self.last_click = Some(anchor);
        self.after_render_js(js_scroll_focus());
    }

    pub fn copy_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.after_render_js(js_copy_clipboard(trimmed));
        self.show_toast("已复制网址到剪贴板。", ToastKind::Success, None);
    }

    pub fn copy_selected_urls(&mut self) {
        let urls: Vec<String> = self
            .top_selected()
            .into_iter()
            .filter_map(|r| r.url)
            .filter(|u| !u.trim().is_empty())
            .collect();
        if urls.is_empty() {
            return;
        }
        let joined = urls.join("\n");
        let n = urls.len();
        self.after_render_js(js_copy_clipboard(&joined));
        let msg = if n == 1 {
            "已复制网址到剪贴板。".to_string()
        } else {
            format!("已复制 {n} 条网址到剪贴板。")
        };
        self.show_toast(msg, ToastKind::Success, None);
    }

    pub fn open_entry(&mut self, id: &str) {
        let Some(i) = self.current_index() else {
            return;
        };
        let Some(file) = self.accounts[i].staged.as_deref() else {
            return;
        };
        let Some(node) = ops::find_node(file, id) else {
            return;
        };
        if node.is_folder() {
            let folder_id = node.id.clone();
            self.navigate_folder(&folder_id);
            return;
        }
        let url = node.url.clone().unwrap_or_default();
        if url.starts_with("http://") || url.starts_with("https://") {
            if let Err(err) = open::that(&url) {
                self.show_toast(format!("无法打开链接：{err}"), ToastKind::Error, None);
            }
        } else {
            self.show_toast(
                "该链接不是 http/https 协议，仅保留展示，不会在浏览器中打开。",
                ToastKind::Info,
                None,
            );
        }
    }

    pub fn open_focused(&mut self) {
        let Some(rows) = self.visible_rows() else {
            return;
        };
        let Some(idx) = self.focus else { return };
        let Some(row) = rows.get(idx) else { return };
        let id = row.id.clone();
        self.open_entry(&id);
    }
}
