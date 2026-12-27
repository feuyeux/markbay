#![expect(
    clippy::fn_params_excessive_bools,
    reason = "MenuRow::item is a private constructor for static menu rows where the danger and disabled flags are self-documenting at each definition."
)]

use super::*;

// ---------------------------------------------------------------------------
// Context menus & Browser Guard Popover
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum RowAction {
    Open,
    CopyUrl,
    Rename,
    EditBookmark,
    Copy,
    Move,
    Delete,
}

struct MenuRow {
    sep: bool,
    label: String,
    icon: &'static str,
    shortcut: &'static str,
    danger: bool,
    disabled: bool,
    action: Option<RowAction>,
}

impl MenuRow {
    fn sep() -> Self {
        Self {
            sep: true,
            label: String::new(),
            icon: "",
            shortcut: "",
            danger: false,
            disabled: false,
            action: None,
        }
    }
    fn item(
        label: impl Into<String>,
        icon: &'static str,
        shortcut: &'static str,
        danger: bool,
        disabled: bool,
        action: RowAction,
    ) -> Self {
        Self {
            sep: false,
            label: label.into(),
            icon,
            shortcut,
            danger,
            disabled,
            action: Some(action),
        }
    }
}

fn run_row_action(mut state: Signal<AppState>, action: RowAction) {
    let mut s = state.write();
    s.close_menu();
    match action {
        RowAction::Open => s.menu_open_selected(),
        RowAction::CopyUrl => s.copy_selected_urls(),
        RowAction::Rename => s.menu_rename_selected(),
        RowAction::EditBookmark => s.menu_edit_selected(),
        RowAction::Copy => s.open_copy_dialog(),
        RowAction::Move => s.open_move_dialog(),
        RowAction::Delete => s.menu_delete_selected(),
    }
}

fn row_menu_rows(st: &AppState) -> Vec<MenuRow> {
    let lang = st.lang;
    let t = tr(lang);
    let selected = st.top_selected();
    let editable = st.current_account().map(|a| a.editable()).unwrap_or(false);
    let single = if selected.len() == 1 {
        selected.first()
    } else {
        None
    };
    let mut rows: Vec<MenuRow> = Vec::new();
    if let Some(row) = single {
        rows.push(MenuRow::item(
            if row.is_folder {
                t.open_folder
            } else {
                t.open_in_browser
            },
            if row.is_folder { "open" } else { "external" },
            "Enter",
            false,
            false,
            RowAction::Open,
        ));
        if !row.is_folder {
            rows.push(MenuRow::item(
                t.copy_url,
                "clipboard",
                "Ctrl C",
                false,
                false,
                RowAction::CopyUrl,
            ));
            rows.push(MenuRow::item(
                t.edit_title_url,
                "edit",
                "",
                false,
                !editable,
                RowAction::EditBookmark,
            ));
        }
        rows.push(MenuRow::item(
            t.inline_rename,
            "edit",
            "F2",
            false,
            !editable,
            RowAction::Rename,
        ));
        rows.push(MenuRow::sep());
    } else if selected.iter().any(|r| !r.is_folder) {
        rows.push(MenuRow::item(
            t.copy_url,
            "clipboard",
            "Ctrl C",
            false,
            false,
            RowAction::CopyUrl,
        ));
        rows.push(MenuRow::sep());
    }
    rows.push(MenuRow::item(
        t.copy_to_others,
        "copy",
        "Ctrl Shift C",
        false,
        selected.is_empty(),
        RowAction::Copy,
    ));
    rows.push(MenuRow::item(
        t.move_modal_title,
        "move",
        "Ctrl Shift M",
        false,
        !editable || selected.is_empty(),
        RowAction::Move,
    ));
    rows.push(MenuRow::sep());
    rows.push(MenuRow::item(
        lang.delete_n_label(selected.len()),
        "trash",
        "Delete",
        true,
        !editable || selected.is_empty(),
        RowAction::Delete,
    ));
    rows
}

pub(super) fn menu_layer(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(menu) = st.menu.as_ref() else {
        return rsx! {};
    };
    let lang = st.lang;
    let t = tr(lang);
    let x = menu.x;
    let y = menu.y;

    match &menu.kind {
        MenuKind::Language => {
            let style = format!("right: 54px; top: {y}px; min-width: 168px;");
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", aria_label: "{t.language}", style: "{style}",
                    for option in Lang::ALL {
                        {
                            let active = option == lang;
                            let cls = if active { "menu-item lang-active" } else { "menu-item" };
                            let name = option.native_name();
                            let code = option.short_label();
                            rsx! {
                                button {
                                    class: "{cls}",
                                    key: "{option.as_str()}",
                                    r#type: "button",
                                    role: "menuitemradio",
                                    aria_checked: if active { "true" } else { "false" },
                                    onclick: move |_| {
                                        let mut s = state.write();
                                        s.set_lang(option);
                                        s.close_menu();
                                    },
                                    span { class: "lang-code-pill", "{code}" }
                                    span { class: "menu-label", "{name}" }
                                    if active {
                                        span { class: "menu-check", {icon("check", "xs")} }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        MenuKind::TopMore => {
            let style = format!("right: 14px; top: {y}px; min-width: 224px;");
            let theme_icon = if st.theme == Theme::Light {
                "moon"
            } else {
                "sun"
            };
            let theme_label = if st.theme == Theme::Light {
                t.theme_to_dark
            } else {
                t.theme_to_light
            };
            let density_icon = if st.density == Density::Comfortable {
                "density-compact"
            } else {
                "density-comfort"
            };
            let density_label = if st.density == Density::Comfortable {
                t.density_to_compact
            } else {
                t.density_to_comfort
            };
            let undo_label = t.undo;
            let redo_label = t.redo;
            let undo_empty = st.history.is_empty();
            let redo_empty = st.future.is_empty();
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", aria_label: "{t.more_menu}", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button", disabled: undo_empty, title: "{lang.undo_title(st.history.len())}",
                        onclick: move |_| { state.write().close_menu(); state.write().undo(); },
                        {icon("undo", "sm")}
                        span { class: "menu-label", "{undo_label}" }
                        span { class: "menu-shortcut", "Ctrl Z" }
                    }
                    button {
                        class: "menu-item", r#type: "button", disabled: redo_empty, title: "{lang.redo_title(st.future.len())}",
                        onclick: move |_| { state.write().close_menu(); state.write().redo(); },
                        {icon("redo", "sm")}
                        span { class: "menu-label", "{redo_label}" }
                        span { class: "menu-shortcut", "Ctrl Shift Z" }
                    }
                    div { class: "menu-sep" }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_sync_modal(); },
                        {icon("cloud", "sm")}
                        span { class: "menu-label", "{t.sync_title}" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().toggle_theme(); },
                        {icon(theme_icon, "sm")}
                        span { class: "menu-label", "{theme_label}" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().toggle_density(); },
                        {icon(density_icon, "sm")}
                        span { class: "menu-label", "{density_label}" }
                    }
                    div { class: "menu-sep" }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_backups(); },
                        {icon("backup", "sm")}
                        span { class: "menu-label", "{t.backups_restore}" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_help(); },
                        {icon("help", "sm")}
                        span { class: "menu-label", "{t.help_shortcuts}" }
                        span { class: "menu-shortcut", "?" }
                    }
                }
            }
        }
        MenuKind::New => {
            let style = format!(
                "left: min({x}px, calc(100vw - 230px)); top: min({y}px, calc(100vh - 140px));"
            );
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_new_bookmark(); },
                        {icon("bookmark", "sm")}
                        span { class: "menu-label", "{t.new_bookmark}" }
                        span { class: "menu-shortcut", "Ctrl N" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().create_new_folder(); },
                        {icon("folder-plus", "sm")}
                        span { class: "menu-label", "{t.new_folder}" }
                        span { class: "menu-shortcut", "Ctrl Shift N" }
                    }
                }
            }
        }
        MenuKind::BrowserStatus => {
            let style = format!("right: 20px; top: {y}px;");
            let chrome_run = st.running.chrome;
            let edge_run = st.running.edge;
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "browser-popover", role: "dialog", aria_label: "{t.browser_status}", style: "{style}",
                    div { class: "bp-head",
                        span { class: "bp-title", "{t.browser_status}" }
                        button {
                            class: "bp-recheck", r#type: "button",
                            onclick: move |_| state.write().recheck_running(),
                            {icon("refresh", "xs")} "{t.recheck}"
                        }
                    }
                    div { class: "bp-list",
                        div { class: if chrome_run { "bp-row running" } else { "bp-row ready" },
                            div { class: "bp-info",
                                span { class: "bp-icon-well", {browser_icon(Browser::Chrome, "sm")} }
                                div {
                                    div { class: "bp-name", "Google Chrome" }
                                    div { class: "bp-state",
                                        span { class: "bp-dot" }
                                        if chrome_run { "{t.browser_running_hint}" } else { "{t.browser_stopped_hint}" }
                                    }
                                }
                            }
                            if chrome_run {
                                button {
                                    class: "btn sm bp-quit-btn", r#type: "button",
                                    onclick: move |_| state.write().request_quit_browser(Browser::Chrome, false),
                                    {icon("power", "xs")} "{t.quit}"
                                }
                            }
                        }
                        div { class: if edge_run { "bp-row running" } else { "bp-row ready" },
                            div { class: "bp-info",
                                span { class: "bp-icon-well", {browser_icon(Browser::Edge, "sm")} }
                                div {
                                    div { class: "bp-name", "Microsoft Edge" }
                                    div { class: "bp-state",
                                        span { class: "bp-dot" }
                                        if edge_run { "{t.browser_running_hint}" } else { "{t.browser_stopped_hint}" }
                                    }
                                }
                            }
                            if edge_run {
                                button {
                                    class: "btn sm bp-quit-btn", r#type: "button",
                                    onclick: move |_| state.write().request_quit_browser(Browser::Edge, false),
                                    {icon("power", "xs")} "{t.quit}"
                                }
                            }
                        }
                    }
                    div { class: "bp-foot",
                        {icon("shield", "xs")}
                        span { "{t.guard_footer}" }
                    }
                }
            }
        }
        MenuKind::Folder(folder_id) => {
            let fid = folder_id.clone();
            let style = format!(
                "left: min({x}px, calc(100vw - 236px)); top: min({y}px, calc(100vh - 280px));"
            );
            let editable = st.current_account().map(|a| a.editable()).unwrap_or(false);
            let is_root = st
                .current_account()
                .and_then(|a| a.staged.as_deref())
                .map(TreeIndex::build)
                .and_then(|idx| idx.row(&fid).map(|r| r.is_root))
                .unwrap_or(true);
            let fid_open = fid.clone();
            let fid_new_bm = fid.clone();
            let fid_new_dir = fid.clone();
            let fid_ren = fid.clone();
            let fid_copy = fid.clone();
            let fid_move = fid.clone();
            let fid_del = fid;
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().navigate_folder(&fid_open); },
                        {icon("open", "sm")}
                        span { class: "menu-label", "{t.open_folder}" }
                    }
                    if editable {
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().open_new_bookmark_in(&fid_new_bm); },
                            {icon("plus", "sm")}
                            span { class: "menu-label", "{t.new_bm_here}" }
                        }
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().create_new_folder_in(&fid_new_dir); },
                            {icon("folder-plus", "sm")}
                            span { class: "menu-label", "{t.new_subfolder}" }
                        }
                    }
                    if !is_root {
                        div { class: "menu-sep" }
                        button {
                            class: "menu-item", r#type: "button", disabled: !editable,
                            onclick: move |_| {
                                let mut s = state.write();
                                s.close_menu();
                                s.reveal_in_folder(&fid_ren);
                                s.start_rename(&fid_ren);
                            },
                            {icon("edit", "sm")}
                            span { class: "menu-label", "{t.rename}" }
                        }
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().open_copy_dialog_for(std::slice::from_ref(&fid_copy)); },
                            {icon("copy", "sm")}
                            span { class: "menu-label", "{t.copy_to_others}" }
                        }
                        button {
                            class: "menu-item", r#type: "button", disabled: !editable,
                            onclick: move |_| { state.write().close_menu(); state.write().open_move_dialog_for(std::slice::from_ref(&fid_move)); },
                            {icon("move", "sm")}
                            span { class: "menu-label", "{t.move_modal_title}" }
                        }
                        div { class: "menu-sep" }
                        button {
                            class: "menu-item danger", r#type: "button", disabled: !editable,
                            onclick: move |_| { state.write().close_menu(); state.write().delete_ids(std::slice::from_ref(&fid_del)); },
                            {icon("trash", "sm")}
                            span { class: "menu-label", "{t.delete_folder}" }
                        }
                    }
                }
            }
        }
        MenuKind::Row => {
            let style = format!(
                "left: min({x}px, calc(100vw - 246px)); top: min({y}px, calc(100vh - 340px));"
            );
            let rows = row_menu_rows(st);
            let items: Vec<Element> = rows
                .into_iter()
                .map(|item| {
                    if item.sep {
                        return rsx! { div { class: "menu-sep" } };
                    }
                    let cls = if item.danger { "menu-item danger" } else { "menu-item" };
                    let action = item.action;
                    let label = item.label;
                    let shortcut = item.shortcut;
                    let disabled = item.disabled;
                    rsx! {
                        button {
                            class: "{cls}", r#type: "button", disabled: disabled,
                            onclick: move |_| { if let Some(a) = action { run_row_action(state, a); } },
                            {icon(item.icon, "sm")}
                            span { class: "menu-label", "{label}" }
                            if !shortcut.is_empty() {
                                span { class: "menu-shortcut", "{shortcut}" }
                            }
                        }
                    }
                })
                .collect();
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    for el in items { {el} }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

pub(super) fn toast_view(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(toast) = st.toast.as_ref() else {
        return rsx! {};
    };
    let kind = match toast.kind {
        ToastKind::Info => "info",
        ToastKind::Error => "error",
        ToastKind::Success => "success",
    };
    let cls = format!("toast {kind}");
    let icon_name = match toast.kind {
        ToastKind::Error => "warning",
        ToastKind::Success => "check",
        ToastKind::Info => "info",
    };
    let text = toast.text.clone();
    let has_action = toast.action.is_some();
    let toast_id = toast.id;
    let layer_cls = if !st.selection.is_empty() {
        "toast-layer above-pill"
    } else {
        "toast-layer"
    };
    let t = tr(st.lang);
    rsx! {
        div { class: "{layer_cls}", aria_live: "polite",
            div {
                class: "{cls}",
                key: "{toast_id}",
                role: if toast.kind == ToastKind::Error { "alert" } else { "status" },
                {icon(icon_name, "sm")}
                span { "{text}" }
                if has_action {
                    button { class: "toast-action", r#type: "button", onclick: move |_| state.write().toast_action(), "{t.undo}" }
                }
                button { class: "toast-close", r#type: "button", aria_label: "{t.close}", onclick: move |_| state.write().close_toast(),
                    {icon("close", "xs")}
                }
            }
        }
    }
}
