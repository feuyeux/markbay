#![expect(
    clippy::fn_params_excessive_bools,
    reason = "smart_item's active and warn_badge flags are presentation toggles for fixed sidebar entries; enums would not simplify the three call sites."
)]

use super::*;

// ---------------------------------------------------------------------------
// Top Command Bar
// ---------------------------------------------------------------------------

fn brand() -> Element {
    rsx! {
        div { class: "brand", title: "MarkBay", aria_label: "MarkBay",
            div { class: "brand-mark", {icon("brand", "")} }
        }
    }
}

pub(super) fn topbar(st: &AppState, mut state: Signal<AppState>) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let dirty = st.dirty_total();
    let changed = st.changed_accounts().len();
    let live_count = st.live_connected.len();
    let live_help = if live_count > 0 {
        t.live_connected_summary
    } else {
        t.live_help_lead
    };
    let save_label = lang.save_btn_label(changed, dirty);
    let save_title = lang.save_btn_title(changed, dirty);
    let save_cls = if dirty > 0 {
        "btn primary save-btn has-dirty"
    } else {
        "btn save-btn clean"
    };

    let has_search = !st.search.is_empty();
    let scope_chip = st
        .current_account()
        .map(|a| (a.loaded.info.browser, a.display_name()));

    // Compact Browser Guard Pill state
    let running_count = usize::from(st.running.chrome) + usize::from(st.running.edge);
    let browser_pill_cls = if running_count > 0 {
        "guard-pill running"
    } else {
        "guard-pill ready"
    };
    let browser_pill_label = lang.guard_pill_label(st.running.chrome, st.running.edge);
    let browser_menu_open = matches!(
        st.menu.as_ref().map(|m| &m.kind),
        Some(MenuKind::BrowserStatus)
    );
    let guard_cls = if browser_menu_open {
        format!("{browser_pill_cls} open")
    } else {
        browser_pill_cls.to_string()
    };

    let lang_menu_open = matches!(st.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Language));
    let lang_cls = if lang_menu_open {
        "lang-btn open"
    } else {
        "lang-btn"
    };
    let more_menu_open = matches!(st.menu.as_ref().map(|m| &m.kind), Some(MenuKind::TopMore));
    let more_cls = if more_menu_open {
        "icon-btn subtle open"
    } else {
        "icon-btn subtle"
    };

    rsx! {
        header { class: "topbar",
            {brand()}

            div { class: "searchbox", id: "search-box",
                {icon("search", "search-icon")}
                if let Some((browser, name)) = scope_chip {
                    button {
                        class: "search-scope",
                        r#type: "button",
                        title: "{t.switch_account} (Ctrl+J)",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().open_account_switcher();
                        },
                        {browser_icon(browser, "xs")}
                        span { class: "search-scope-name", "{name}" }
                    }
                }
                input {
                    id: "search-input",
                    r#type: "text",
                    placeholder: "{t.search_placeholder}",
                    aria_label: "{t.search_aria}",
                    autocomplete: "off",
                    spellcheck: "false",
                    value: "{st.search}",
                    oninput: move |evt: FormEvent| state.write().set_search(evt.value()),
                    onfocus: move |_| { state.write().search_focused = true; },
                    onblur: move |_| { state.write().search_focused = false; },
                    onkeydown: move |evt: KeyboardEvent| search_keydown(state, evt),
                }
                if has_search {
                    button {
                        class: "search-clear",
                        r#type: "button",
                        aria_label: "{t.clear_search}",
                        title: "{t.clear_search} (Esc)",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().clear_search();
                        },
                        {icon("close", "xs")}
                    }
                } else {
                    kbd { class: "search-kbd", "Ctrl K" }
                }
            }

            div { class: "top-actions",
                button {
                    class: "{guard_cls}",
                    r#type: "button",
                    title: "{t.guard_tooltip}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_browser_menu(p.x - 160.0, 52.0);
                    },
                    span { class: "guard-dot" }
                    span { class: "guard-text", "{browser_pill_label}" }
                    {icon("chevron", "guard-chev")}
                }

                button {
                    class: if live_count > 0 { "live-pill on" } else { "live-pill" },
                    r#type: "button",
                    title: "{live_help}",
                    aria_label: "{t.live_help_title}",
                    onclick: move |_| state.write().open_sync_modal(),
                    {icon("cloud", "xs")}
                    if live_count > 0 {
                        span { "{t.live_sync} · {live_count}" }
                    } else {
                        span { "{t.live_sync}" }
                    }
                }

                button {
                    class: "{save_cls}",
                    r#type: "button",
                    disabled: dirty == 0,
                    title: "{save_title}",
                    onclick: move |_| state.write().open_save_dialog(),
                    if dirty > 0 {
                        {icon("save", "sm")}
                    } else {
                        {icon("check", "sm")}
                    }
                    span { "{save_label}" }
                }

                button {
                    class: "{lang_cls}",
                    r#type: "button",
                    aria_label: "{t.language}",
                    title: "{t.language}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_lang_menu(p.x - 130.0, 52.0);
                    },
                    {icon("globe", "xs")}
                    span { "{lang.short_label()}" }
                }

                button {
                    class: "{more_cls}",
                    r#type: "button",
                    aria_label: "{t.more_menu}",
                    title: "{t.more_menu}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_top_more_menu(p.x - 180.0, 52.0);
                    },
                    {icon("more", "sm")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Empty / no-account workspace
// ---------------------------------------------------------------------------

pub(super) fn empty_workspace(st: &AppState, mut state: Signal<AppState>) -> Element {
    let t = tr(st.lang);
    let warning_els: Vec<Element> = st
        .warnings
        .iter()
        .map(|w| {
            let text = w.clone();
            rsx! { div { class: "empty-ws-warning", {icon("info", "sm")} span { "{text}" } } }
        })
        .collect();
    let data_dir = st.data_dir.display().to_string();
    rsx! {
        div { class: "empty-workspace",
            div { class: "empty-ws-card",
                div { class: "empty-ws-brand", title: "MarkBay", aria_label: "MarkBay",
                    div { class: "brand-mark", {icon("brand", "")} }
                }
                div { class: "empty-ws-mark", {icon("folder", "")} }
                h1 { "{t.empty_ws_title}" }
                p { "{t.empty_ws_body}" }
                if !warning_els.is_empty() {
                    div { class: "empty-ws-warnings",
                        for el in warning_els { {el} }
                    }
                }
                div { class: "empty-ws-actions",
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().reload_now(),
                        {icon("refresh", "sm")} "{t.rescan_accounts}"
                    }
                    button { class: "btn", r#type: "button", onclick: move |_| state.write().open_help(),
                        {icon("help", "sm")} "{t.help_shortcuts}"
                    }
                }
                div { class: "empty-ws-hint", "{t.empty_ws_hint}" }
                div { class: "empty-ws-path", "{data_dir}" }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Left Loaded-Account Rail
// ---------------------------------------------------------------------------

fn rail_item(st: &AppState, mut state: Signal<AppState>, account: &AccountState) -> Element {
    let id = account.id().to_string();
    let active = st.current == id;
    let pending = account.dirty;
    let name = account.display_name();
    let initial = avatar_initial(&name);
    let color = account_color(&id);
    let avatar_src = account
        .loaded
        .info
        .avatar
        .as_ref()
        .map(|avatar| avatar.data_url.clone());
    let browser = account.loaded.info.browser;
    let bcls = browser.as_str();
    let links = account.link_count();
    let read_only = account.loaded.read_only || account.staged.is_none();
    let is_empty_acct = links == 0 && pending == 0;
    let lang = st.lang;
    let t = tr(lang);
    let title = format!(
        "{} · {} · {}",
        account.label(),
        account.subtitle(),
        lang.count_bookmarks(links)
    );
    let aria = if pending > 0 {
        format!("{} ({})", account.label(), lang.count_dirty(pending))
    } else {
        account.label()
    };
    let mut cls = String::from("rail-item");
    if active {
        cls.push_str(" active");
    }
    if is_empty_acct {
        cls.push_str(" is-empty");
    }
    let pending_label = if pending > 99 {
        "99+".to_string()
    } else {
        pending.to_string()
    };
    let id_click = id.clone();

    rsx! {
        button {
            class: "{cls}",
            r#type: "button",
            aria_label: "{aria}",
            title: "{title}",
            onclick: move |_| state.write().switch_account(&id_click),
            span { class: "rail-active-pill" }
            span { class: "rail-avatar", style: "background:{color}",
                {avatar_face(avatar_src, &initial)}
                span { class: "rail-browser-emblem {bcls}",
                    {browser_icon(browser, "xxs")}
                }
                if read_only {
                    span { class: "rail-lock-badge", title: "{t.readonly}",
                        {icon("lock", "xxs")}
                    }
                }
                if pending > 0 {
                    span { class: "rail-pending", title: "{lang.count_dirty(pending)}", "{pending_label}" }
                }
            }
            span { class: "rail-name", "{name}" }
        }
    }
}

pub(super) fn account_rail(st: &AppState, mut state: Signal<AppState>) -> Element {
    let chrome_count = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .count();
    let edge_count = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Edge)
        .count();
    let chrome_dirty: usize = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .map(|a| a.dirty)
        .sum();
    let edge_dirty: usize = st
        .accounts
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Edge)
        .map(|a| a.dirty)
        .sum();

    let visible = st.rail_visible_accounts();
    let items: Vec<Element> = visible.iter().map(|a| rail_item(st, state, a)).collect();
    let is_empty = visible.is_empty();
    let empty_count = st.empty_account_count();
    let hide_empty = st.hide_empty_accounts;

    let t = tr(st.lang);
    let chr_cls = if st.rail_filter == Browser::Chrome {
        "rail-seg-btn active"
    } else {
        "rail-seg-btn"
    };
    let edg_cls = if st.rail_filter == Browser::Edge {
        "rail-seg-btn active"
    } else {
        "rail-seg-btn"
    };

    rsx! {
        aside { class: "account-rail", aria_label: "{t.bookmarks}",
            div { class: "rail-filter-bar", role: "tablist", aria_label: "{t.switch_account}",
                button {
                    class: "{chr_cls}", r#type: "button", role: "tab",
                    aria_selected: if st.rail_filter == Browser::Chrome { "true" } else { "false" },
                    disabled: chrome_count == 0,
                    title: if chrome_dirty > 0 { format!("Chrome · {chrome_count} ({chrome_dirty})") } else { format!("Chrome ({chrome_count})") },
                    onclick: move |_| state.write().set_rail_filter(Browser::Chrome),
                    {browser_icon(Browser::Chrome, "xs")}
                    span { class: "rail-seg-label", "Chrome" }
                    if chrome_dirty > 0 { span { class: "rail-mini-dot" } }
                }
                button {
                    class: "{edg_cls}", r#type: "button", role: "tab",
                    aria_selected: if st.rail_filter == Browser::Edge { "true" } else { "false" },
                    disabled: edge_count == 0,
                    title: if edge_dirty > 0 { format!("Edge · {edge_count} ({edge_dirty})") } else { format!("Edge ({edge_count})") },
                    onclick: move |_| state.write().set_rail_filter(Browser::Edge),
                    {browser_icon(Browser::Edge, "xs")}
                    span { class: "rail-seg-label", "Edge" }
                    if edge_dirty > 0 { span { class: "rail-mini-dot" } }
                }
            }

            div { class: "rail-scroll",
                for el in items { {el} }
                if is_empty {
                    div { class: "rail-empty", "{t.rail_no_match}" }
                }
            }

            div { class: "rail-footer",
                button {
                    class: "rail-tool-btn",
                    r#type: "button",
                    title: "{t.switch_account} (Ctrl+J)",
                    aria_label: "{t.switch_account}",
                    onclick: move |_| state.write().open_account_switcher(),
                    {icon("switch", "sm")}
                }
                if empty_count > 0 || hide_empty {
                    button {
                        class: if hide_empty { "rail-tool-btn active" } else { "rail-tool-btn" },
                        r#type: "button",
                        title: if hide_empty { t.show_empty } else { t.hide_empty },
                        aria_label: if hide_empty { t.show_empty } else { t.hide_empty },
                        onclick: move |_| state.write().toggle_hide_empty_accounts(),
                        {icon(if hide_empty { "eye" } else { "eye-off" }, "sm")}
                    }
                }
                button {
                    class: "rail-tool-btn",
                    r#type: "button",
                    title: "{t.rescan_accounts}",
                    aria_label: "{t.rescan_accounts}",
                    onclick: move |_| state.write().refresh_clicked(),
                    {icon("refresh", "sm")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Current-Account Sidebar
// ---------------------------------------------------------------------------

fn smart_item(
    mut state: Signal<AppState>,
    icon_name: &'static str,
    label: &'static str,
    count: usize,
    active: bool,
    warn_badge: bool,
    view: View,
) -> Element {
    let cls = if active {
        "side-item side-smart active"
    } else {
        "side-item side-smart"
    };
    let count_cls = if warn_badge && count > 0 && !active {
        "side-count attention"
    } else {
        "side-count"
    };
    rsx! {
        button {
            class: "{cls}", r#type: "button",
            onclick: move |_| state.write().navigate_smart(view.clone()),
            {icon(icon_name, "sm")}
            span { class: "side-label", "{label}" }
            span { class: "{count_cls}", "{count}" }
        }
    }
}

fn side_row_view(
    st: &AppState,
    mut state: Signal<AppState>,
    account: &AccountState,
    side: &SideRow,
) -> Element {
    let row = &side.row;
    let id = row.id.clone();
    let active =
        st.search.trim().is_empty() && matches!(&account.view, View::Folder(fid) if fid == &row.id);
    let hover = st
        .drag
        .as_ref()
        .and_then(|d| d.hover.as_ref())
        .map(|(hid, pos)| hid == &row.id && *pos == DropPosition::Inside)
        .unwrap_or(false);
    let mut cls = String::from("side-item side-tree-row");
    if row.is_root {
        cls.push_str(" root");
    }
    if active {
        cls.push_str(" active");
    }
    if hover {
        cls.push_str(" drop-target");
    }
    let pad = 8 + side.depth * 14;
    let title = format!(
        "{}（{} 条书签）",
        row.path_names.join(" / "),
        row.link_count
    );
    let name = row.name.clone();
    let link_count = row.link_count;
    let id_toggle = id.clone();
    let id_label = id.clone();
    let id_ctx = id.clone();
    let id_over = id.clone();
    let id_leave = id.clone();
    let id_drop = id;
    let chev_cls = if side.expanded {
        "side-chev open"
    } else {
        "side-chev"
    };
    let chev_label = if side.expanded { "收起" } else { "展开" };
    let folder_ic = if active || side.expanded {
        "folder-open"
    } else {
        "folder"
    };

    rsx! {
        div {
            class: "{cls}",
            style: "padding-left:{pad}px",
            oncontextmenu: move |evt: MouseEvent| {
                evt.prevent_default();
                evt.stop_propagation();
                let p = evt.client_coordinates();
                state.write().open_folder_menu(&id_ctx, p.x, p.y);
            },
            ondragover: move |evt: DragEvent| {
                if state.write().drag_over_pos(&id_over, DropPosition::Inside) {
                    evt.prevent_default();
                }
            },
            ondragleave: move |_| { state.write().drag_leave(&id_leave); },
            ondrop: move |evt: DragEvent| {
                evt.prevent_default();
                state.write().drop_on(&id_drop, DropPosition::Inside);
            },
            if side.depth > 0 {
                for d in 0..side.depth {
                    span { class: "tree-guide", key: "{d}", style: format!("left:{}px", 15 + d * 14) }
                }
            }
            if side.has_subfolders {
                button {
                    class: "{chev_cls}", r#type: "button", aria_label: "{chev_label} {name}", title: "{chev_label} {name}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        state.write().toggle_expanded(&id_toggle);
                    },
                    {icon("chevron", "xs")}
                }
            } else {
                span { class: "side-chev-spacer" }
            }
            button {
                class: "side-label-btn", r#type: "button", title: "{title}",
                onclick: move |_| state.write().navigate_folder(&id_label),
                {icon(folder_ic, "folder-ic sm")}
                span { class: "side-label", "{name}" }
                if link_count > 0 {
                    span { class: "side-count", "{link_count}" }
                } else if !row.is_root {
                    span { class: "side-count zero", "空" }
                }
            }
        }
    }
}

pub(super) fn sidebar(
    st: &AppState,
    mut state: Signal<AppState>,
    index: Option<&TreeIndex>,
) -> Element {
    let Some(account) = st.current_account() else {
        return rsx! {};
    };
    let file = account.staged.as_deref();
    let all_count = file.map(|f| f.link_count()).unwrap_or(0);
    let dup_count = file.map(|f| ops::duplicate_groups(f).len()).unwrap_or(0);
    let empty_count = file.map(|f| ops::empty_folder_ids(f).len()).unwrap_or(0);
    let folder_total = index
        .map(|idx| {
            idx.rows
                .iter()
                .filter(|r| r.is_folder && !r.is_root)
                .count()
        })
        .unwrap_or(0);
    let search_empty = st.search.trim().is_empty();
    let active_view = &account.view;
    let all_active = search_empty && matches!(active_view, View::All);
    let dups_active = search_empty && matches!(active_view, View::Duplicates);
    let empty_active = search_empty && matches!(active_view, View::Empty);

    let acct_id = account.id().to_string();
    let name = account.display_name();
    let initial = avatar_initial(&name);
    let color = account_color(&acct_id);
    let avatar_src = account
        .loaded
        .info
        .avatar
        .as_ref()
        .map(|avatar| avatar.data_url.clone());
    let browser = account.loaded.info.browser;
    let pending = account.dirty;
    let editable = account.editable();

    let tree: Vec<SideRow> = index
        .map(|idx| side_rows(idx, &account.expanded))
        .unwrap_or_default();
    let tree_els: Vec<Element> = tree
        .iter()
        .map(|side| side_row_view(st, state, account, side))
        .collect();
    let backup_count = st.backups.len();
    let sync_count = st
        .accounts
        .iter()
        .filter(|account| account.loaded.info.sync_enabled)
        .count();

    let lang = st.lang;
    let t = tr(lang);
    let subtitle = if account.loaded.info.signed_in {
        account.subtitle()
    } else {
        lang.account_subtitle_local(account.loaded.info.browser.label())
    };
    let bm_label = lang.count_bookmarks(all_count);
    let folder_label = lang.count_folders(folder_total);
    let dirty_label = lang.count_dirty(pending);

    rsx! {
        aside { class: "sidebar", aria_label: "{t.bookmarks}",
            div { class: "sidebar-top",
                button {
                    class: "acct-card",
                    r#type: "button",
                    title: "{t.switch_account} (Ctrl+J)",
                    onclick: move |_| state.write().open_account_switcher(),
                    div { class: "acct-avatar", style: "background:{color}",
                        {avatar_face(avatar_src, &initial)}
                    }
                    div { class: "acct-info",
                        div { class: "acct-name-row",
                            span { class: "acct-name", "{name}" }
                            if account.loaded.info.sync_enabled {
                                span { class: "acct-sync-tag", title: "{t.sync_chip_title}",
                                    {icon("cloud", "xxs")}
                                }
                            }
                            if !editable {
                                span { class: "acct-ro-tag", {icon("lock", "xxs")} "{t.readonly}" }
                            }
                        }
                        div { class: "acct-sub",
                            {browser_icon(browser, "xxs")}
                            span { "{subtitle}" }
                        }
                    }
                    span { class: "acct-switch-ic", {icon("switch", "xs")} }
                }
                if pending > 0 {
                    div { class: "acct-dirty-strip",
                        span { class: "acct-dirty-dot" }
                        span { class: "acct-dirty-text", "{dirty_label}" }
                        button {
                            class: "acct-discard-btn",
                            r#type: "button",
                            title: "{t.restore_short}",
                            onclick: move |_| state.write().request_discard_account(&acct_id),
                            "{t.restore_short}"
                        }
                    }
                } else {
                    div { class: "acct-stats-strip",
                        span { "{bm_label}" }
                        span { class: "stats-dot", "·" }
                        span { "{folder_label}" }
                    }
                }
                {transfer::cross_browser_button(st, state)}
            }

            div { class: "sidebar-scroll",
                div { class: "side-section-head",
                    span { class: "side-section-label", "{t.views}" }
                }
                {smart_item(state, "grid", t.all_bookmarks, all_count, all_active, false, View::All)}
                {smart_item(state, "duplicates", t.duplicates, dup_count, dups_active, true, View::Duplicates)}
                {smart_item(state, "empty", t.empty_folders, empty_count, empty_active, true, View::Empty)}

                div { class: "side-section-head tree-head",
                    span { class: "side-section-label", "{t.bookmarks}" }
                    if editable {
                        button {
                            class: "side-add-btn",
                            r#type: "button",
                            title: "{t.new_folder} (Ctrl+Shift+N)",
                            aria_label: "{t.new_folder}",
                            onclick: move |_| state.write().create_new_folder(),
                            {icon("folder-plus", "xs")}
                        }
                    }
                }
                if tree_els.is_empty() {
                    div { class: "side-empty-tree", "{t.side_empty_tree}" }
                }
                for el in tree_els { {el} }
            }

            div { class: "sidebar-foot",
                if file.is_some() {
                    button {
                        class: "foot-btn", r#type: "button",
                        title: "{t.copy_modal_sub}",
                        onclick: move |_| state.write().open_account_copy(),
                        {icon("copy", "sm")}
                        span { "{t.copy_all}" }
                    }
                }
                button {
                    class: "foot-btn", r#type: "button",
                    onclick: move |_| state.write().open_sync_modal(),
                    {icon("cloud", "sm")}
                    span { "{t.sync_title}" }
                    if sync_count > 0 {
                        span { class: "foot-count", "{sync_count}" }
                    }
                }
                button {
                    class: "foot-btn", r#type: "button",
                    onclick: move |_| state.write().open_backups(),
                    {icon("backup", "sm")}
                    span { "{t.backups_restore}" }
                    if backup_count > 0 {
                        span { class: "foot-count", "{backup_count}" }
                    }
                }
            }
        }
    }
}
