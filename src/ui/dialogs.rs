use super::*;

// ---------------------------------------------------------------------------
// Modals
// ---------------------------------------------------------------------------

pub(super) fn modal_head(mut state: Signal<AppState>, title: &str, sub: &str) -> Element {
    let title = title.to_string();
    let sub = sub.to_string();
    let has_sub = !sub.is_empty();
    rsx! {
        div { class: "modal-head",
            div { class: "modal-title-wrap",
                div { class: "modal-title", "{title}" }
                if has_sub { div { class: "modal-sub", "{sub}" } }
            }
            button {
                class: "modal-close", r#type: "button", aria_label: "关闭",
                onclick: move |_| state.write().close_modal(),
                {icon("close", "sm")}
            }
        }
    }
}

pub(super) fn modal_layer(st: &AppState, state: Signal<AppState>) -> Element {
    let Some(modal) = st.modal.as_ref() else {
        return rsx! {};
    };
    let lang = st.lang;
    match modal {
        Modal::Copy(dialog) => modal_copy(st, state, dialog),
        Modal::BrowserTransfer(result) => transfer::instructions(lang, state, result),
        Modal::Move(dialog) => modal_move(st, state, dialog),
        Modal::NewBookmark(dialog) => modal_new_bookmark(lang, state, dialog),
        Modal::EditBookmark(dialog) => modal_edit_bookmark(lang, state, dialog),
        Modal::Save(dialog) => modal_save(st, state, dialog),
        Modal::Saving => rsx! {
            div { class: "modal-backdrop",
                div { class: "modal",
                    div { class: "modal-body", role: "status", "{tr(lang).backup_and_save}…" }
                }
            }
        },
        Modal::Saved(dialog) => modal_saved(lang, state, dialog),
        Modal::Backups(dialog) => modal_backups(st, state, dialog),
        Modal::AccountSwitcher(dialog) => modal_account_switcher(st, state, dialog),
        Modal::Help => modal_help(lang, state),
        Modal::Sync => modal_sync(st, state),
        Modal::Confirm(dialog) => modal_confirm(lang, state, dialog),
    }
}

fn describe_ids(st: &AppState, account_id: &str, ids: &[String]) -> Element {
    let Some(account) = st.accounts.iter().find(|a| a.id() == account_id) else {
        return rsx! { "已选内容" };
    };
    let Some(file) = account.staged.as_deref() else {
        return rsx! { "已选内容" };
    };
    let index = TreeIndex::build(file);
    let rows: Vec<&RowInfo> = ids.iter().filter_map(|id| index.row(id)).collect();
    if rows.len() == 1 {
        let row = rows[0];
        if row.is_folder {
            let n = row.link_count;
            rsx! { strong { "{row.name}" } " · 文件夹（含 {n} 条书签）" }
        } else {
            rsx! { strong { "{row.name}" } " · 书签" }
        }
    } else {
        let folders = rows.iter().filter(|r| r.is_folder).count();
        let links = rows.len() - folders;
        if folders == 0 {
            rsx! { strong { "已选 {links} 条书签" } }
        } else if links == 0 {
            rsx! { strong { "已选 {folders} 个文件夹" } }
        } else {
            let n = rows.len();
            rsx! { strong { "已选 {n} 项" } " · {folders} 个文件夹、{links} 条书签" }
        }
    }
}

// -- Quick Account Switcher (Ctrl+J) -----------------------------------------

fn modal_account_switcher(
    st: &AppState,
    mut state: Signal<AppState>,
    dialog: &AccountSwitcherDialog,
) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let matches = st.switcher_matches(dialog);
    let query = dialog.query.clone();
    let focused = dialog.focused.min(matches.len().saturating_sub(1));
    let total = st.accounts.len();
    let chrome_n = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .count();
    let edge_n = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Edge)
        .count();

    let all_cls = if dialog.browser_filter.is_none() {
        "chip-filter active"
    } else {
        "chip-filter"
    };
    let chr_cls = if dialog.browser_filter == Some(Browser::Chrome) {
        "chip-filter active"
    } else {
        "chip-filter"
    };
    let edg_cls = if dialog.browser_filter == Some(Browser::Edge) {
        "chip-filter active"
    } else {
        "chip-filter"
    };

    let rows: Vec<Element> = matches
        .iter()
        .enumerate()
        .map(|(idx, acct)| {
            let id = acct.id().to_string();
            let is_cur = st.current == id;
            let is_foc = idx == focused;
            let name = acct.display_name();
            let initial = avatar_initial(&name);
            let color = account_color(&id);
            let avatar_src = acct
                .loaded
                .info
                .avatar
                .as_ref()
                .map(|avatar| avatar.data_url.clone());
            let synced = acct.loaded.info.sync_enabled;
            let browser = acct.loaded.info.browser;
            let sub =
                if acct.loaded.info.signed_in { acct.subtitle() } else { lang.account_subtitle_local(browser.label()) };
            let links = acct.link_count();
            let dirty = acct.dirty;
            let ro = !acct.editable();
            let mut cls = String::from("switcher-row");
            if is_foc {
                cls.push_str(" focused");
            }
            if is_cur {
                cls.push_str(" current");
            }
            rsx! {
                button {
                    class: "{cls}",
                    key: "{id}",
                    r#type: "button",
                    onclick: move |_| {
                        state.write().close_modal();
                        state.write().switch_account(&id);
                    },
                    span { class: "switcher-avatar", style: "background:{color}",
                        {avatar_face(avatar_src, &initial)}
                    }
                    div { class: "switcher-info",
                        div { class: "switcher-name-line",
                            span { class: "switcher-name", {highlighted_text(&name, &query)} }
                            if synced {
                                span { class: "switcher-sync-tag", title: "{t.sync_chip_title}",
                                    {icon("cloud", "xxs")}
                                    "{t.sync_chip_short}"
                                }
                            }
                            if is_cur { span { class: "switcher-cur-tag", "{t.current_tag}" } }
                            if ro { span { class: "acct-ro-tag", {icon("lock", "xxs")} "{t.readonly}" } }
                            if dirty > 0 { span { class: "switcher-dirty-tag", "{lang.count_dirty(dirty)}" } }
                        }
                        div { class: "switcher-sub",
                            {browser_icon(browser, "xxs")}
                            span { {highlighted_text(&sub, &query)} }
                        }
                    }
                    span { class: "switcher-count", "{lang.count_bookmarks(links)}" }
                    if is_foc {
                        span { class: "switcher-enter-hint", "↵" }
                    }
                }
            }
        })
        .collect();

    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| state.write().close_modal(),
            div {
                class: "modal switcher-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{t.switch_account}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                div { class: "switcher-search-bar",
                    {icon("search", "sm")}
                    input {
                        class: "switcher-input",
                        r#type: "text",
                        placeholder: "{lang.switcher_placeholder(total)}",
                        autofocus: true,
                        autocomplete: "off",
                        spellcheck: "false",
                        value: "{query}",
                        oninput: move |evt: FormEvent| state.write().switcher_set_query(evt.value()),
                        onkeydown: move |evt: KeyboardEvent| match evt.key() {
                            Key::ArrowDown => { evt.prevent_default(); state.write().switcher_move(1); }
                            Key::ArrowUp => { evt.prevent_default(); state.write().switcher_move(-1); }
                            Key::Enter => { evt.prevent_default(); state.write().switcher_confirm(); }
                            _ => {}
                        },
                    }
                    kbd { class: "k", "Esc" }
                }
                div { class: "switcher-filters",
                    button { class: "{all_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(None), "{t.all} ({total})" }
                    button { class: "{chr_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(Some(Browser::Chrome)),
                        {browser_icon(Browser::Chrome, "xs")} "Chrome ({chrome_n})"
                    }
                    button { class: "{edg_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(Some(Browser::Edge)),
                        {browser_icon(Browser::Edge, "xs")} "Edge ({edge_n})"
                    }
                }
                div { class: "switcher-list",
                    if rows.is_empty() {
                        div { class: "switcher-empty", "{t.no_match_accounts}" }
                    } else {
                        for row in rows { {row} }
                    }
                }
                div { class: "switcher-foot",
                    span { kbd { class: "k", "↑" } " " kbd { class: "k", "↓" } " {t.switcher_select}" }
                    span { kbd { class: "k", "Enter" } " {t.switcher_enter}" }
                    span { class: "grow" }
                    span { "{t.switcher_keep_hint}" }
                }
            }
        }
    }
}

// -- Copy to Many Modal ------------------------------------------------------

fn copy_target_row(
    lang: Lang,
    mut state: Signal<AppState>,
    view: &CopyTargetView,
    mode: CopyMode,
) -> Element {
    let replacing = mode == CopyMode::Tree(ops::TreeCopy::Replace);
    let t = tr(lang);
    let aid_chk = view.account_id.clone();
    let aid_sel = view.account_id.clone();
    let is_noop = view.checked && view.valid_folder && view.added + view.removed == 0;
    let cls = if is_noop {
        "target-row checked noop"
    } else if view.checked {
        "target-row checked"
    } else {
        "target-row"
    };
    let brow = view.browser.label();
    let label = view.label.clone();
    let folder_id = view.folder_id.clone();
    let options: Vec<(String, String, bool)> = view
        .options
        .iter()
        .map(|o| (o.id.clone(), o.label.clone(), o.id == view.folder_id))
        .collect();
    let checked = view.checked;
    let email = view.email.clone();
    let sub_line = if email.is_empty() {
        lang.account_subtitle_local(brow)
    } else {
        format!("{brow} · {email}")
    };
    let added = view.added;
    let skipped = view.skipped;
    let running = view.running;
    let valid_folder = view.valid_folder;
    let color = view.avatar_color;
    let initial = view.avatar_initial.clone();
    let avatar_src = view.avatar_data_url.clone();
    let display_name = view.display_name.clone();
    let links = view.link_count;

    rsx! {
        div { class: "{cls}", key: "{view.account_id}",
            div { class: "target-top",
                label { class: "target-check-label",
                    input {
                        r#type: "checkbox",
                        checked: checked,
                        onchange: move |_| state.write().copy_toggle_target(&aid_chk),
                    }
                    span { class: "check-ui", {icon("check", "")} }
                    span { class: "target-avatar", style: "background:{color}",
                        {avatar_face(avatar_src, &initial)}
                    }
                    div { class: "target-meta",
                        div { class: "target-profile",
                            span { class: "target-name", "{display_name}" }
                            span { class: "target-links", "{lang.count_bookmarks(links)}" }
                        }
                        div { class: "target-email-line",
                            {browser_icon(view.browser, "xxs")}
                            span { class: "target-email", "{sub_line}" }
                        }
                    }
                }
                if mode == CopyMode::Folder {
                    div { class: "target-folder",
                        select {
                            class: "target-select",
                            value: "{folder_id}",
                            disabled: !checked,
                            aria_label: "{label}",
                            onchange: move |evt: FormEvent| state.write().copy_set_folder(&aid_sel, evt.value()),
                            for opt in options {
                                option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                            }
                        }
                    }
                } else if replacing && view.dirty > 0 {
                    span { class: "diff-pill skip", "{lang.count_dirty(view.dirty)}" }
                }
            }
            if checked || mode == CopyMode::Folder {
                div { class: "target-preview",
                    if !checked {
                        span { class: "muted", "{t.copy_unchecked_hint}" }
                    } else if !valid_folder {
                        span { class: "skipped", "{t.copy_invalid_folder}" }
                    } else {
                        if replacing && is_noop {
                            span { class: "diff-pill zero", "{t.copy_same}" }
                        } else if replacing {
                            span { class: "diff-pill skip", "{lang.count_items(view.removed)} → {lang.count_items(added)}" }
                        } else if added > 0 {
                            span { class: "diff-pill add", "{lang.diff_add(added)}" }
                        } else {
                            span { class: "diff-pill zero", "{t.copy_noop}" }
                        }
                        if skipped > 0 {
                            span { class: "diff-pill skip", "{lang.diff_skip(skipped)}" }
                        }
                        if running {
                            span { class: "diff-pill run",
                                span { class: "guard-dot" }
                                "{lang.browser_running_later(brow)}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn modal_copy(st: &AppState, mut state: Signal<AppState>, dialog: &CopyDialog) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let views = st.copy_views(dialog);
    let source_label = st
        .accounts
        .iter()
        .find(|a| a.id() == dialog.source_account)
        .map(|a| a.label())
        .unwrap_or_default();
    let replacing = dialog.mode == CopyMode::Tree(ops::TreeCopy::Replace);
    let whole = dialog.source_ids.is_empty() || replacing;
    let title = if whole { t.copy_all } else { t.copy_to_others };
    let title = match (st.current_account(), dialog.browser_filter) {
        (Some(account), Some(to)) => format!(
            "{} → {} · {title}",
            account.loaded.info.browser.label(),
            to.label()
        ),
        _ => title.to_owned(),
    };
    let desc = if whole {
        let links = dialog.tree().link_count();
        let folders = dialog.tree().node_count() - dialog.tree().roots_in_order().len() - links;
        rsx! { "{lang.count_bookmarks(links)} · {lang.count_folders(folders)}" }
    } else {
        describe_ids(st, &dialog.source_account, &dialog.source_ids)
    };
    let note = dialog.note(lang);
    let mode_buttons = [
        (CopyMode::Tree(ops::TreeCopy::Append), t.copy_original),
        (CopyMode::Folder, t.copy_folder),
        (CopyMode::Tree(ops::TreeCopy::Replace), t.copy_replace),
    ]
    .into_iter()
    .filter(|(mode, _)| !dialog.source_ids.is_empty() || *mode != CopyMode::Folder)
    .map(|(mode, label)| {
        let active = dialog.mode == mode;
        rsx! {
            button {
                class: if active { "rail-seg-btn active" } else { "rail-seg-btn" },
                aria_pressed: "{active}", r#type: "button",
                onclick: move |_| state.write().copy_set_mode(mode),
                "{label}"
            }
        }
    })
    .collect::<Vec<_>>();
    let total_targets = dialog.target_count(dialog.browser_filter);
    let show_filter = total_targets > 4;
    let filter_val = dialog.filter.clone();

    let all_views = if dialog.filter.is_empty() {
        views.clone()
    } else {
        let mut unfiltered = dialog.clone();
        unfiltered.filter.clear();
        st.copy_views(&unfiltered)
    };
    let checked_count = all_views.iter().filter(|v| v.checked).count();
    let total_added: usize = all_views
        .iter()
        .filter(|v| v.checked)
        .map(|v| v.added)
        .sum();
    let total_skipped: usize = all_views
        .iter()
        .filter(|v| v.checked)
        .map(|v| v.skipped)
        .sum();
    let total_removed: usize = all_views.iter().map(|v| v.removed).sum();
    let affected = all_views.iter().filter(|v| v.added + v.removed > 0).count();
    let can_copy = affected > 0;
    let all_selected_live = checked_count > 0
        && all_views
            .iter()
            .filter(|v| v.checked)
            .all(|v| st.live_connected.contains(&v.account_id));
    let btn_label = if replacing {
        if all_selected_live {
            t.live_apply_btn.to_owned()
        } else {
            t.local_draft.to_owned()
        }
    } else {
        lang.copy_btn_label(checked_count, total_added)
    };

    let rows: Vec<Element> = views
        .iter()
        .map(|v| copy_target_row(lang, state, v, dialog.mode))
        .collect();

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal wide", role: "dialog", aria_modal: "true", aria_label: "{title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, &title, if replacing && all_selected_live { t.live_connected_summary } else if replacing { t.browser_transfer_note } else { t.copy_modal_sub })}
                div { class: "modal-body",
                    div { class: "copy-source",
                        {icon("copy", "sm")}
                        span { strong { "{source_label}" } " · " {desc} }
                    }
                    div { class: "copy-modes", for button in mode_buttons { {button} } }
                    div { class: if replacing { "callout warn" } else { "modal-note" },
                        {icon(if replacing { "warning" } else { "info" }, "xs")}
                        span { "{note}" }
                    }
                    {transfer::destination_tabs(lang, state, dialog)}
                    if show_filter {
                        div { class: "copy-filter-wrap",
                            {icon("search", "xs")}
                            input {
                                class: "copy-filter-input",
                                r#type: "text",
                                placeholder: "{t.copy_filter_placeholder}",
                                value: "{filter_val}",
                                oninput: move |evt: FormEvent| state.write().copy_set_filter(evt.value()),
                            }
                        }
                    }
                    div { class: "copy-targets-head",
                        span { class: "copy-targets-label", "{lang.copy_targets_label(total_targets)}" }
                        div { class: "copy-quick-btns",
                            button { class: "quick-chip", r#type: "button", disabled: views.is_empty(), onclick: move |_| state.write().copy_check_all(true), "{t.select_all}" }
                            button { class: "quick-chip", r#type: "button", disabled: checked_count == 0, onclick: move |_| state.write().copy_check_all(false), "{t.unselect_all}" }
                        }
                    }
                    div { class: "target-list",
                        if rows.is_empty() && total_targets > 0 {
                            div { class: "switcher-empty", "{t.no_match_accounts}" }
                        } else {
                            for row in rows { {row} }
                        }
                    }
                    {transfer::unavailable_targets(st, state, dialog)}
                }
                div { class: "modal-foot",
                    div { class: "grow copy-foot-summary",
                        if checked_count == 0 {
                            span { class: "muted", "{t.copy_pick_target}" }
                        } else if replacing && !can_copy {
                            span { "{lang.selected_count(checked_count)}" }
                        } else if replacing {
                            span { "{lang.selected_count(checked_count)} · {lang.count_items(total_removed)} → {lang.count_items(total_added)}" }
                        } else {
                            span { strong { "{checked_count}" } " · " {lang.diff_add(total_added)} }
                            if total_skipped > 0 {
                                span { class: "muted", " ({lang.diff_skip(total_skipped)})" }
                            }
                        }
                    }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button {
                        class: if replacing && !all_selected_live { "btn" } else { "btn primary" },
                        r#type: "button",
                        disabled: !can_copy,
                        onclick: move |_| state.write().confirm_copy(),
                        "{btn_label}"
                    }
                    if replacing && !all_selected_live {
                        button { class: "btn primary", r#type: "button", disabled: checked_count == 0,
                            onclick: move |_| state.write().prepare_browser_transfer(),
                            "{t.browser_transfer}"
                        }
                    }
                }
            }
        }
    }
}

// -- Move Modal --------------------------------------------------------------

fn modal_move(st: &AppState, mut state: Signal<AppState>, dialog: &MoveDialog) -> Element {
    let t = tr(st.lang);
    let desc = describe_ids(st, &dialog.account_id, &dialog.ids);
    let options: Vec<(String, String, bool)> = dialog
        .options
        .iter()
        .map(|o| {
            (
                o.id.clone(),
                o.label.clone(),
                o.id == dialog.target_folder_id,
            )
        })
        .collect();
    let current = dialog.target_folder_id.clone();
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.move_modal_title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.move_modal_title, t.move_modal_sub)}
                div { class: "modal-body",
                    div { class: "copy-source", {icon("move", "sm")} span { {desc} } }
                    div { class: "form-field",
                        label { class: "field-label", r#for: "move-folder-select", "{t.target_folder}" }
                        select {
                            class: "text-input", id: "move-folder-select", value: "{current}", autofocus: true,
                            onchange: move |evt: FormEvent| state.write().set_move_target(evt.value()),
                            for opt in options {
                                option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                            }
                        }
                    }
                    div { class: "modal-note",
                        {icon("info", "xs")}
                        span { "{t.move_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().confirm_move(), "{t.move_confirm}" }
                }
            }
        }
    }
}

// -- New Bookmark Modal ------------------------------------------------------

fn modal_new_bookmark(
    lang: Lang,
    mut state: Signal<AppState>,
    dialog: &NewBookmarkDialog,
) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let url = dialog.url.clone();
    let folder_id = dialog.folder_id.clone();
    let options: Vec<(String, String, bool)> = dialog
        .options
        .iter()
        .map(|o| (o.id.clone(), o.label.clone(), o.id == dialog.folder_id))
        .collect();
    let error_el: Element = match &dialog.error {
        Some(err) => rsx! { div { class: "field-error show", "{err}" } },
        None => rsx! {},
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.new_bookmark}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.new_bookmark, t.new_bm_sub)}
                form {
                    class: "modal-form",
                    onsubmit: move |evt: FormEvent| { evt.prevent_default(); state.write().submit_new_bookmark(); },
                    div { class: "modal-body",
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-title", "{t.title_label}" }
                            input {
                                id: "new-bookmark-title", class: "text-input", r#type: "text",
                                placeholder: "Rust Docs", autocomplete: "off", autofocus: true, value: "{title}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.title = evt.value(); }
                                },
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-url", "{t.url_label}" }
                            input {
                                id: "new-bookmark-url", class: "text-input mono", r#type: "text",
                                placeholder: "https://example.com", autocomplete: "off", spellcheck: "false", value: "{url}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.url = evt.value(); d.error = None; }
                                },
                            }
                            {error_el}
                            div { class: "field-hint", "{t.url_hint}" }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-folder", "{t.folder_label}" }
                            select {
                                id: "new-bookmark-folder", class: "text-input", value: "{folder_id}",
                                onchange: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.folder_id = evt.value(); }
                                },
                                for opt in options {
                                    option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                                }
                            }
                        }
                    }
                    div { class: "modal-foot",
                        div { class: "grow" }
                        button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                        button { class: "btn primary", r#type: "submit", "{t.new_bm_submit}" }
                    }
                }
            }
        }
    }
}

// -- Unified Edit Bookmark Modal ---------------------------------------------

fn modal_edit_bookmark(
    lang: Lang,
    mut state: Signal<AppState>,
    dialog: &EditBookmarkDialog,
) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let url = dialog.url.clone();
    let url_copy = url.clone();
    let folder_path = dialog.folder_path.clone();
    let added_date = dialog.added_date.clone();
    let error_el: Element = match &dialog.error {
        Some(err) => rsx! { div { class: "field-error show", "{err}" } },
        None => rsx! {},
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.edit_bookmark}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.edit_bookmark, t.edit_bm_sub)}
                form {
                    class: "modal-form",
                    onsubmit: move |evt: FormEvent| { evt.prevent_default(); state.write().submit_edit_bookmark(); },
                    div { class: "modal-body",
                        div { class: "edit-meta-strip",
                            span { class: "edit-meta-item", {icon("folder", "xxs")} "{folder_path}" }
                            if let Some(date) = added_date {
                                span { class: "edit-meta-item", "{lang.added_on(&date)}" }
                            }
                            button {
                                class: "link-btn edit-copy-url",
                                r#type: "button",
                                onclick: move |_| state.write().copy_url(&url_copy),
                                "{t.copy_url}"
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "edit-bookmark-title", "{t.title_label}" }
                            input {
                                id: "edit-bookmark-title", class: "text-input", r#type: "text",
                                autocomplete: "off", autofocus: true, value: "{title}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::EditBookmark(d)) = state.write().modal.as_mut() { d.title = evt.value(); d.error = None; }
                                },
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "edit-bookmark-url", "{t.url_label}" }
                            input {
                                id: "edit-bookmark-url", class: "text-input mono", r#type: "text",
                                autocomplete: "off", spellcheck: "false", value: "{url}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::EditBookmark(d)) = state.write().modal.as_mut() { d.url = evt.value(); d.error = None; }
                                },
                            }
                            {error_el}
                            div { class: "field-hint", "{t.url_hint}" }
                        }
                    }
                    div { class: "modal-foot",
                        div { class: "grow" }
                        button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                        button { class: "btn primary", r#type: "submit", "{t.edit_bm_submit}" }
                    }
                }
            }
        }
    }
}
