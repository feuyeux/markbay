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

    pub(super) fn snap_at(&self, i: usize) -> Option<AcctSnap> {
        let account = self.accounts.get(i)?;
        Some(AcctSnap {
            file: account.staged.clone()?,
        })
    }

    pub(super) fn push_history(&mut self, snapshots: Vec<(String, AcctSnap)>) {
        self.history.push(HistEntry { snapshots });
        if self.history.len() > 40 {
            self.history.remove(0);
        }
        self.future.clear();
    }

    // The displaced tree is exactly the snapshot needed for the reverse operation.
    fn swap_snapshots(&mut self, entry: &mut HistEntry) -> Vec<usize> {
        let mut touched = Vec::new();
        for (id, snap) in &mut entry.snapshots {
            if let Some(i) = self.account_idx(id) {
                if !self.is_account_editable(&self.accounts[i]) {
                    continue;
                }
                let account = &mut self.accounts[i];
                if let Some(file) = &mut account.staged {
                    std::mem::swap(file, &mut snap.file);
                    touched.push(i);
                }
            }
        }
        touched
    }

    fn after_time_travel(&mut self) {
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

    pub fn undo(&mut self) {
        let Some(mut entry) = self.history.pop() else {
            return;
        };
        let touched = self.swap_snapshots(&mut entry);
        for i in touched {
            self.queue_live_sync(i, BackupPolicy::Throttled);
        }
        self.future.push(entry);
        self.after_time_travel();
    }

    pub fn redo(&mut self) {
        let Some(mut entry) = self.future.pop() else {
            return;
        };
        let touched = self.swap_snapshots(&mut entry);
        for i in touched {
            self.queue_live_sync(i, BackupPolicy::Throttled);
        }
        self.history.push(entry);
        self.after_time_travel();
    }
}
