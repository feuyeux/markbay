use super::*;

impl AppState {
    // -- history ---------------------------------------------------------------

    pub(super) fn snap_at(&self, i: usize) -> Option<AcctSnap> {
        let account = self.accounts.get(i)?;
        Some(AcctSnap {
            file: account.staged.clone()?,
            dirty: account.dirty,
        })
    }

    pub(super) fn push_history(&mut self, snapshots: Vec<(String, AcctSnap)>) {
        self.history.push(HistEntry { snapshots });
        if self.history.len() > 40 {
            self.history.remove(0);
        }
        self.future.clear();
    }

    // The displaced draft is exactly the snapshot needed for the reverse operation.
    fn swap_snapshots(&mut self, entry: &mut HistEntry) {
        for (id, snap) in &mut entry.snapshots {
            if let Some(i) = self.account_idx(id) {
                let account = &mut self.accounts[i];
                if let Some(file) = &mut account.staged {
                    std::mem::swap(file, &mut snap.file);
                    std::mem::swap(&mut account.dirty, &mut snap.dirty);
                }
            }
        }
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
        self.swap_snapshots(&mut entry);
        self.future.push(entry);
        self.after_time_travel();
    }

    pub fn redo(&mut self) {
        let Some(mut entry) = self.future.pop() else {
            return;
        };
        self.swap_snapshots(&mut entry);
        self.history.push(entry);
        self.after_time_travel();
    }

    pub(super) fn prune_history_for_accounts(
        entries: &mut Vec<HistEntry>,
        saved_ids: &HashSet<String>,
    ) {
        entries.retain_mut(|entry| {
            entry.snapshots.retain(|(id, _)| !saved_ids.contains(id));
            !entry.snapshots.is_empty()
        });
    }
}
