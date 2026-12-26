use super::*;

// ---------------------------------------------------------------------------
// Keyboard handling
// ---------------------------------------------------------------------------

pub(super) fn search_keydown(mut state: Signal<AppState>, evt: KeyboardEvent) {
    match evt.key() {
        Key::ArrowDown => {
            evt.prevent_default();
            state.write().move_focus(1);
        }
        Key::ArrowUp => {
            evt.prevent_default();
            state.write().move_focus(-1);
        }
        Key::Enter => {
            evt.prevent_default();
            if state.read().focus.is_none() {
                state.write().move_focus(1);
            }
            state.write().open_focused();
        }
        _ => {}
    }
}

pub(super) fn key_shortcut(mut state: Signal<AppState>, evt: KeyboardEvent) {
    let key = evt.key();
    let mods = evt.modifiers();
    let ctrl = mods.contains(Modifiers::CONTROL) || mods.contains(Modifiers::META);
    let shift = mods.contains(Modifiers::SHIFT);
    let alt = mods.contains(Modifiers::ALT);
    let lower = match &key {
        Key::Character(c) => c.to_lowercase(),
        _ => String::new(),
    };

    // Escape closes layers top-down, then clears search / selection.
    if key == Key::Escape {
        let mut s = state.write();
        if s.modal.is_some() {
            s.close_modal();
            evt.prevent_default();
            return;
        }
        if s.menu.is_some() {
            s.close_menu();
            evt.prevent_default();
            return;
        }
        if s.renaming.is_some() {
            return;
        }
        if !s.search.is_empty() {
            s.clear_search();
            evt.prevent_default();
            return;
        }
        if !s.selection.is_empty() {
            s.clear_selection();
            evt.prevent_default();
        }
        return;
    }

    let search_focused = {
        let s = state.read();
        if s.renaming.is_some() || s.modal.is_some() {
            return;
        }
        s.search_focused
    };
    if search_focused {
        if ctrl && lower == "k" {
            evt.prevent_default();
            state.write().focus_search();
        } else if ctrl && lower == "j" {
            evt.prevent_default();
            state.write().open_account_switcher();
        }
        return;
    }

    if ctrl {
        match lower.as_str() {
            "k" => {
                evt.prevent_default();
                state.write().focus_search();
                return;
            }
            "j" => {
                evt.prevent_default();
                state.write().open_account_switcher();
                return;
            }
            "s" => {
                evt.prevent_default();
                state.write().open_save_dialog();
                return;
            }
            "z" => {
                evt.prevent_default();
                if shift {
                    state.write().redo();
                } else {
                    state.write().undo();
                }
                return;
            }
            "y" => {
                evt.prevent_default();
                state.write().redo();
                return;
            }
            "a" => {
                evt.prevent_default();
                state.write().select_all();
                return;
            }
            "c" if shift => {
                evt.prevent_default();
                state.write().open_copy_dialog();
                return;
            }
            "c" => {
                if !state.read().selection.is_empty() {
                    evt.prevent_default();
                    state.write().copy_selected_urls();
                    return;
                }
            }
            "m" if shift => {
                evt.prevent_default();
                state.write().open_move_dialog();
                return;
            }
            "n" if shift => {
                evt.prevent_default();
                state.write().create_new_folder();
                return;
            }
            "n" => {
                evt.prevent_default();
                state.write().open_new_bookmark();
                return;
            }
            _ => {}
        }
    }

    if alt {
        match key {
            Key::ArrowUp => {
                evt.prevent_default();
                state.write().nudge_focused(-1);
                return;
            }
            Key::ArrowDown => {
                evt.prevent_default();
                state.write().nudge_focused(1);
                return;
            }
            _ => {}
        }
    }

    match key {
        Key::F2 => {
            evt.prevent_default();
            let selected = state.read().top_selected();
            if selected.len() == 1 {
                let id = selected[0].id.clone();
                state.write().start_rename(&id);
            } else {
                state
                    .write()
                    .show_toast("一次只能重命名一项。", ToastKind::Info, None);
            }
        }
        Key::Delete => {
            evt.prevent_default();
            state.write().delete_selected();
        }
        Key::ArrowDown => {
            evt.prevent_default();
            if shift {
                state.write().move_focus_extend(1);
            } else {
                state.write().move_focus(1);
            }
        }
        Key::ArrowUp => {
            evt.prevent_default();
            if shift {
                state.write().move_focus_extend(-1);
            } else {
                state.write().move_focus(-1);
            }
        }
        Key::Enter => {
            if state.read().focus.is_some() {
                evt.prevent_default();
                state.write().open_focused();
            }
        }
        Key::Character(ref c) if c == " " => {
            if state.read().focus.is_some() {
                evt.prevent_default();
                state.write().toggle_focus_selection();
            }
        }
        Key::Character(ref c) if c == "?" => {
            evt.prevent_default();
            state.write().open_help();
        }
        _ => {}
    }
}
