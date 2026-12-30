use super::*;

impl AppState {
    // -- history ---------------------------------------------------------------

    // Whole-tree snapshots cannot be replayed across a browser change or
    // a failed optimistic edit. Keep independent members of batch entries.
    pub(super) fn invalidate_history(&mut self, account_id: &str) {
        for stack in [&mut self.history, &mut self.future] {
            stack.retain_mut(|entry| {
                entry.snapshots.retain(|(id, _)| id != account_id);
                !entry.snapshots.is_empty()
            });
        }
    }

    pub(super) fn snap_at(&self, i: usize) -> Option<Arc<BookmarksFile>> {
        self.accounts.get(i)?.staged.clone()
    }

    pub(super) fn record_edit(&mut self, i: usize, before: Arc<BookmarksFile>) {
        self.push_history(vec![(self.accounts[i].id().to_owned(), before)]);
        self.queue_live_sync(i, BackupPolicy::Throttled);
    }

    pub(super) fn push_history(&mut self, snapshots: Vec<(String, Arc<BookmarksFile>)>) {
        self.history.push(HistEntry { snapshots });
        if self.history.len() > 40 {
            self.history.remove(0);
        }
        self.future.clear();
    }

    pub fn undo(&mut self) {
        self.travel_history(HistoryDirection::Undo);
    }

    pub fn redo(&mut self) {
        self.travel_history(HistoryDirection::Redo);
    }

    fn travel_history(&mut self, direction: HistoryDirection) {
        let (from, to) = match direction {
            HistoryDirection::Undo => (&mut self.history, &mut self.future),
            HistoryDirection::Redo => (&mut self.future, &mut self.history),
        };
        let Some(mut entry) = from.pop() else { return };
        // Check every account before swapping any part of a batch.
        let indices: Option<Vec<_>> = entry
            .snapshots
            .iter()
            .map(|(id, _)| {
                self.accounts
                    .iter()
                    .position(|a| a.id() == id && a.editable())
            })
            .collect();
        let Some(indices) = indices else {
            from.push(entry);
            self.show_toast(
                "涉及的账号暂无法编辑，请恢复同步后重试。",
                ToastKind::Error,
                None,
            );
            return;
        };
        for (&i, (_, snapshot)) in indices.iter().zip(&mut entry.snapshots) {
            if let Some(file) = &mut self.accounts[i].staged {
                std::mem::swap(file, snapshot);
            }
        }
        to.push(entry);
        for i in indices {
            self.queue_live_sync(i, BackupPolicy::Throttled);
        }
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        let existing: HashSet<String> = self
            .current_account()
            .and_then(|a| a.staged.as_deref())
            .map(|file| {
                let mut ids = HashSet::new();
                ops::walk_nodes(file, |node| {
                    ids.insert(node.id.clone());
                });
                ids
            })
            .unwrap_or_default();
        self.selection.retain(|id| existing.contains(id));
        self.focus = None;
        self.last_click = None;
        self.ensure_view_valid();
        self.after_render_js(js_scroll_top());
    }
}

enum HistoryDirection {
    Undo,
    Redo,
}
