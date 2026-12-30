#![expect(
    clippy::fn_params_excessive_bools,
    reason = "smart_item's active and warn_badge flags are presentation toggles for fixed sidebar entries; enums would not simplify the three call sites."
)]

use super::*;

// ---------------------------------------------------------------------------
// Empty / no-account workspace
// ---------------------------------------------------------------------------

fn reveal_current_app_bundle() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        let target = exe
            .ancestors()
            .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("app"))
            .unwrap_or(exe.as_path());
        std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|err| format!("无法在访达中显示应用：{err}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

pub(super) fn access_notice(st: &AppState, mut state: Signal<AppState>) -> Element {
    let t = tr(st.lang);
    let names = st
        .access_denied
        .iter()
        .map(|browser| browser.label())
        .collect::<Vec<_>>()
        .join(" / ");
    rsx! {
        div { class: "empty-ws-warnings",
            div { class: "empty-ws-warning", {icon("info", "sm")} span { "{names}" } }
            if cfg!(target_os = "macos") {
                p { "{t.mac_access_help}" }
                div { class: "empty-ws-access-actions",
                    button { class: "btn soft", r#type: "button",
                        onclick: move |_| {
                            if let Err(err) = open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders") {
                                state.write().show_toast(err.to_string(), ToastKind::Error, None);
                            }
                        },
                        {icon("folder-open", "sm")} "{t.mac_access_settings}"
                    }
                    button { class: "btn", r#type: "button",
                        onclick: move |_| {
                            if let Err(err) = open::that("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles") {
                                state.write().show_toast(err.to_string(), ToastKind::Error, None);
                            }
                        },
                        {icon("shield", "sm")} "{t.mac_access_fda}"
                    }
                    button { class: "btn", r#type: "button",
                        onclick: move |_| {
                            if let Err(err) = reveal_current_app_bundle() {
                                state.write().show_toast(err, ToastKind::Error, None);
                            }
                        },
                        {icon("external", "sm")} "{t.mac_access_reveal_app}"
                    }
                }
            } else {
                p { "{t.generic_access_help}" }
            }
            div { class: "empty-ws-auto-note", "{t.access_auto_note}" }
        }
    }
}

pub(super) fn empty_workspace(st: &AppState, mut state: Signal<AppState>) -> Element {
    let t = tr(st.lang);
    if st.loading {
        return rsx! {
            div { class: "empty-workspace",
                div { class: "empty-ws-card",
                    div { class: "empty-ws-brand", title: "MarkBay", aria_label: "MarkBay",
                        div { class: "brand-mark", {icon("brand", "")} }
                    }
                    div { class: "empty-ws-mark is-loading", {icon("refresh", "")} }
                    h1 { "{t.loading_accounts_title}" }
                    p { "{t.loading_accounts_body}" }
                }
            }
        };
    }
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
                if st.access_denied.is_empty() {
                    h1 { "{t.empty_ws_title}" }
                    p { "{t.empty_ws_body}" }
                } else {
                    h1 { "{t.browser_access}" }
                    {access_notice(st, state)}
                }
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
                if st.access_denied.is_empty() {
                    div { class: "empty-ws-hint", "{t.empty_ws_hint}" }
                    div { class: "empty-ws-path", "{data_dir}" }
                }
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
    let is_empty_acct = links == 0;
    let is_live = st.live_connected.contains(&id);
    let needs_live = account.needs_live_bridge();
    let is_drop_hover =
        st.drag.as_ref().and_then(|d| d.hover_account.as_deref()) == Some(id.as_str());
    let lang = st.lang;
    let title = format!(
        "{} · {} · {}",
        account.label(),
        account.subtitle(),
        lang.count_bookmarks(links)
    );
    let aria = account.label();
    let mut cls = String::from("rail-item");
    if active {
        cls.push_str(" active");
    }
    if is_empty_acct {
        cls.push_str(" is-empty");
    }
    if is_drop_hover {
        cls.push_str(" drop-target");
    }
    let id_click = id.clone();
    let id_over = id.clone();
    let id_leave = id.clone();
    let id_drop = id;

    rsx! {
        button {
            class: "{cls}",
            r#type: "button",
            aria_label: "{aria}",
            title: "{title}",
            onclick: move |_| state.write().switch_account(&id_click),
            ondragover: move |evt: DragEvent| {
                if state.write().drag_over_account(&id_over) {
                    evt.prevent_default();
                }
            },
            ondragleave: move |_| { state.write().drag_leave_account(&id_leave); },
            ondrop: move |evt: DragEvent| {
                evt.prevent_default();
                state.write().drop_on_account(&id_drop);
            },
            span { class: "rail-active-pill" }
            span { class: "rail-avatar", style: "background:{color}",
                {avatar_face(avatar_src, &initial)}
                span { class: "rail-browser-emblem {bcls}",
                    {browser_icon(browser, "xxs")}
                }
                if is_live {
                    span { class: "rail-status-dot ok", title: "{tr(lang).live_sync}" }
                } else if needs_live {
                    span { class: "rail-status-dot warn" }
                }
            }
            div { class: "rail-text",
                span { class: "rail-name", "{name}" }
                span { class: "rail-count", "{links}" }
            }
        }
    }
}

pub(super) fn account_rail(st: &AppState, mut state: Signal<AppState>) -> Element {
    let total_count = st.accounts.len();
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

    let visible = st.rail_visible_accounts();
    let items: Vec<Element> = visible.iter().map(|a| rail_item(st, state, a)).collect();
    let is_empty = visible.is_empty();
    let empty_count = st.empty_account_count();
    let hide_empty = st.hide_empty_accounts;
    let is_dragging = st.drag.is_some();

    let t = tr(st.lang);
    let all_cls = if st.rail_filter.is_none() {
        "rail-seg-btn active"
    } else {
        "rail-seg-btn"
    };
    let chr_cls = if st.rail_filter == Some(Browser::Chrome) {
        "rail-seg-btn active"
    } else {
        "rail-seg-btn"
    };
    let edg_cls = if st.rail_filter == Some(Browser::Edge) {
        "rail-seg-btn active"
    } else {
        "rail-seg-btn"
    };

    rsx! {
        aside { class: "account-rail", aria_label: "{t.bookmarks}",
            div { class: "rail-filter-bar", role: "tablist", aria_label: "{t.switch_account}",
                if chrome_count > 0 && edge_count > 0 {
                    button {
                        class: "{all_cls}", r#type: "button", role: "tab",
                        aria_selected: if st.rail_filter.is_none() { "true" } else { "false" },
                        title: format!("{} ({total_count})", t.all),
                        onclick: move |_| state.write().set_rail_filter(None),
                        span { class: "rail-seg-label", "{t.all}" }
                    }
                }
                button {
                    class: "{chr_cls}", r#type: "button", role: "tab",
                    aria_selected: if st.rail_filter == Some(Browser::Chrome) { "true" } else { "false" },
                    disabled: chrome_count == 0,
                    title: format!("Chrome ({chrome_count})"),
                    onclick: move |_| state.write().set_rail_filter(Some(Browser::Chrome)),
                    {browser_icon(Browser::Chrome, "xs")}
                    if chrome_count == 0 || edge_count == 0 {
                        span { class: "rail-seg-label", "Chrome" }
                    }
                }
                button {
                    class: "{edg_cls}", r#type: "button", role: "tab",
                    aria_selected: if st.rail_filter == Some(Browser::Edge) { "true" } else { "false" },
                    disabled: edge_count == 0,
                    title: format!("Edge ({edge_count})"),
                    onclick: move |_| state.write().set_rail_filter(Some(Browser::Edge)),
                    {browser_icon(Browser::Edge, "xs")}
                    if chrome_count == 0 || edge_count == 0 {
                        span { class: "rail-seg-label", "Edge" }
                    }
                }
            }

            if is_dragging {
                div { class: "rail-drop-hint", "{t.rail_drop_hint}" }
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
    let id_add = id.clone();
    let id_drop = id;
    let editable = account.editable();
    let add_title = tr(st.lang).new_bm_here;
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
            if editable {
                button {
                    class: "side-row-add",
                    r#type: "button",
                    title: "{add_title}",
                    aria_label: "{add_title}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        state.write().open_new_bookmark_in(&id_add);
                    },
                    {icon("plus", "xxs")}
                }
            }
        }
    }
}

pub(super) fn sidebar(st: &AppState, mut state: Signal<AppState>, data: &ListData) -> Element {
    let Some(account) = st.current_account() else {
        return rsx! {};
    };
    let file = account.staged.as_deref();
    let tree_data = data.tree.get();
    let all_count = tree_data.all_count;
    let dup_count = tree_data.duplicate_count;
    let empty_count = tree_data.empty_folder_count;
    let folder_total = tree_data.folder_total;
    let index = tree_data.index.as_ref();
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
                div { class: "acct-stats-strip",
                    span { "{bm_label}" }
                    span { class: "stats-dot", "·" }
                    span { "{folder_label}" }
                }
                if account.needs_live_bridge() && !st.live_connected.contains(account.id()) {
                    {
                        use markbay_core::bridge_setup::ProfileExtensionState;
                        let probe = st.bridge_probe(account.id());
                        let cid = account.id().to_owned();
                        let (btn_cls, btn_ic, btn_label) = match probe.extension {
                            ProfileExtensionState::Installed => {
                                ("sync-live-action ready", "power", t.bridge_sidebar_connect)
                            }
                            ProfileExtensionState::Disabled => {
                                ("sync-live-action warn", "warning", t.bridge_sidebar_enable)
                            }
                            ProfileExtensionState::NotInstalled
                            | ProfileExtensionState::PathMismatch => {
                                ("sync-live-action", "sparkles", t.bridge_sidebar_install)
                            }
                        };
                        rsx! {
                            button {
                                class: "{btn_cls}", r#type: "button",
                                onclick: move |_| state.write().connect_or_install_bridge(&cid),
                                {icon(btn_ic, "xxs")}
                                span { "{btn_label}" }
                            }
                        }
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
                        onclick: move |_| state.write().open_copy_dialog(),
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
