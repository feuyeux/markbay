#![expect(
    clippy::fn_params_excessive_bools,
    reason = "List and duplicate-group render helpers take view flags from the main workspace; grouping them into an options struct is deferred from lint adoption."
)]

use std::cell::RefCell;

use super::*;

// ---------------------------------------------------------------------------
// Main Workspace Area
// ---------------------------------------------------------------------------

fn account_prefix(account: &AccountState) -> Element {
    let browser = account.loaded.info.browser;
    let label = account.display_name();
    rsx! {
        div { class: "crumb-prefix",
            {browser_icon(browser, "xs")}
            span { "{label}" }
        }
    }
}

fn crumb_node(mut state: Signal<AppState>, item: (String, String, bool)) -> Element {
    let (id, name, current) = item;
    if current {
        rsx! {
            span { class: "crumb-sep", {icon("chevron", "xxs")} }
            span { class: "crumb-title-static", "{name}" }
        }
    } else {
        rsx! {
            span { class: "crumb-sep", {icon("chevron", "xxs")} }
            button {
                class: "crumb", r#type: "button", title: "回到 {name}",
                onclick: move |_| state.write().navigate_folder(&id),
                "{name}"
            }
        }
    }
}

fn folder_crumbs(state: Signal<AppState>, path_ids: &[String], path_names: &[String]) -> Element {
    let last = path_names.len().saturating_sub(1);
    let items: Vec<(String, String, bool)> = path_names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            (
                path_ids.get(i).cloned().unwrap_or_default(),
                name.clone(),
                i == last,
            )
        })
        .collect();
    rsx! {
        for item in items { {crumb_node(state, item)} }
    }
}

fn main_head(
    st: &AppState,
    mut state: Signal<AppState>,
    account: &AccountState,
    model: &ListModel,
) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let editable = account.editable();
    let has_rows = !model.rows.is_empty();
    let density_icon = match st.density {
        Density::Comfortable => "density-compact",
        Density::Compact => "density-comfort",
    };
    let density_title = match st.density {
        Density::Comfortable => t.density_to_compact,
        Density::Compact => t.density_to_comfort,
    };

    let density_btn = if has_rows {
        let active_compact = st.density == Density::Compact;
        rsx! {
            button {
                class: if active_compact { "btn sm density-btn active" } else { "btn sm density-btn" },
                r#type: "button",
                title: "{density_title}",
                aria_label: "{density_title}",
                onclick: move |_| state.write().toggle_density(),
                {icon(density_icon, "xs")}
                span { if active_compact { "{t.density_compact}" } else { "{t.density_comfort}" } }
            }
        }
    } else {
        rsx! {}
    };

    let new_btn = if editable {
        rsx! {
            button {
                class: "btn sm soft",
                r#type: "button",
                title: "{t.new_bookmark} (Ctrl+N)",
                onclick: move |_| state.write().open_new_bookmark(),
                {icon("plus", "xs")}
                span { "{t.new_bookmark}" }
            }
            button {
                class: "btn sm",
                r#type: "button",
                title: "{t.new_folder} (Ctrl+Shift+N)",
                onclick: move |_| state.write().create_new_folder(),
                {icon("folder-plus", "xs")}
                span { "{t.new_folder}" }
            }
        }
    } else {
        rsx! { span { class: "readonly-pill", {icon("lock", "xxs")} "{t.readonly}" } }
    };

    let head: Element = match model.kind {
        ListKind::Search => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{lang.search_title(&model.query)}" }
                span { class: "head-count", "{lang.count_results(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                button {
                    class: "btn sm",
                    r#type: "button",
                    onclick: move |_| state.write().clear_search(),
                    {icon("close", "xs")} "{t.clear_search}"
                }
            }
        },
        ListKind::Folder => {
            let crumbs = folder_crumbs(state, &model.folder_path_ids, &model.folder_path_names);
            let count = model.rows.len();
            rsx! {
                div { class: "crumbs",
                    {account_prefix(account)}
                    {crumbs}
                    span { class: "head-count", "{lang.count_items(count)}" }
                }
                div { class: "head-actions",
                    {density_btn}
                    {new_btn}
                }
            }
        }
        ListKind::All => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{t.all_bookmarks}" }
                span { class: "head-count", "{lang.count_items(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                {new_btn}
            }
        },
        ListKind::Duplicates => {
            let extra_ids: Vec<&str> = model
                .groups
                .iter()
                .flat_map(|g| g.rows.iter().skip(1).map(|r| r.id.as_str()))
                .collect();
            let extras_count = extra_ids.len();
            let all_extras_selected =
                extras_count > 0 && extra_ids.iter().all(|id| st.selection.contains(*id));
            rsx! {
                div { class: "crumbs",
                    {account_prefix(account)}
                    span { class: "crumb-sep", {icon("chevron", "xxs")} }
                    span { class: "crumb-title-static", "{t.duplicates}" }
                    span { class: "head-count", "{lang.count_groups(model.groups.len())}" }
                }
                div { class: "head-actions",
                    {density_btn}
                    if editable && extras_count > 0 {
                        button {
                            class: if all_extras_selected { "btn sm active" } else { "btn sm" },
                            r#type: "button",
                            onclick: move |_| state.write().select_duplicate_extras(),
                            {icon("check", "xs")}
                            span { "{lang.select_dup_extras_btn(extras_count, all_extras_selected)}" }
                        }
                        button {
                            class: "btn sm primary",
                            r#type: "button",
                            onclick: move |_| state.write().cleanup_duplicate_extras(),
                            {icon("sparkles", "xs")}
                            span { "{lang.cleanup_dup_extras_btn(extras_count)}" }
                        }
                    }
                }
            }
        }
        ListKind::Empty => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{t.empty_folders}" }
                span { class: "head-count", "{lang.count_folders(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                if editable && has_rows {
                    button {
                        class: "btn sm",
                        r#type: "button",
                        onclick: move |_| state.write().toggle_select_all(),
                        {icon("check", "xs")}
                        span { "{t.select_all_empty}" }
                    }
                    button {
                        class: "btn sm primary",
                        r#type: "button",
                        onclick: move |_| state.write().cleanup_empty_folders(),
                        {icon("sparkles", "xs")}
                        span { "{lang.cleanup_empty_folders_btn(model.rows.len())}" }
                    }
                }
            }
        },
    };

    rsx! {
        div { class: "main-head", {head} }
    }
}

fn list_toolbar(
    st: &AppState,
    mut state: Signal<AppState>,
    model: &ListModel,
    editable: bool,
) -> Element {
    if model.rows.is_empty() {
        return rsx! {};
    }
    let lang = st.lang;
    let t = tr(lang);
    let total = model.rows.len();
    let sel_in_view = model
        .rows
        .iter()
        .filter(|r| st.selection.contains(&r.id))
        .count();
    let all_sel = sel_in_view == total && total > 0;
    let partial_sel = sel_in_view > 0 && sel_in_view < total;
    let chk_cls = if all_sel {
        "check master checked"
    } else if partial_sel {
        "check master partial"
    } else {
        "check master"
    };
    let hint = if sel_in_view > 0 {
        lang.selected_of_total(sel_in_view, total)
    } else {
        match model.kind {
            ListKind::Folder if editable => t.hint_folder_edit.to_string(),
            ListKind::Folder => t.hint_folder_ro.to_string(),
            ListKind::All => t.hint_all.to_string(),
            ListKind::Duplicates => t.hint_dups.to_string(),
            ListKind::Empty => t.hint_empty.to_string(),
            ListKind::Search => t.hint_search.to_string(),
        }
    };
    let show_meta = matches!(
        model.kind,
        ListKind::All | ListKind::Duplicates | ListKind::Empty | ListKind::Search
    );

    let toolbar_cls = if model.kind == ListKind::Duplicates {
        "list-toolbar in-cards"
    } else {
        "list-toolbar"
    };

    rsx! {
        div { class: "{toolbar_cls}",
            div { class: "list-toolbar-inner",
                button {
                    class: "{chk_cls}",
                    r#type: "button",
                    role: "checkbox",
                    aria_checked: if all_sel { "true" } else if partial_sel { "mixed" } else { "false" },
                    aria_label: if all_sel { t.unselect_all } else { t.select_all },
                    title: if all_sel { t.unselect_all } else { t.select_all },
                    onclick: move |_| state.write().toggle_select_all(),
                    if all_sel {
                        {icon("check", "")}
                    } else if partial_sel {
                        {icon("minus", "")}
                    }
                }
                span { class: "list-toolbar-hint", "{hint}" }
                if show_meta {
                    span { class: "list-toolbar-col", "{t.folder_col}" }
                }
            }
        }
    }
}

fn main_unavailable(mut state: Signal<AppState>, account: &AccountState) -> Element {
    let info = &account.loaded.info;
    let (icon_name, title, text) = if let Some(err) = account.loaded.error.as_deref() {
        (
            "warning",
            "这个账号的书签暂时无法读取".to_string(),
            format!(
                "{err}\n\n文件可能损坏、加密或格式不受支持。MarkBay 会让它保持只读、不会写入，你仍可管理其他账号。"
            ),
        )
    } else if !info.has_bookmarks {
        (
            "folder",
            "这个账号还没有书签文件".to_string(),
            "Chrome / Edge 还没有为这个账号创建 Bookmarks。在浏览器里添加一条收藏后，回到这里重新扫描即可。"
                .to_string(),
        )
    } else if account.loaded.read_only {
        (
            "shield",
            "这个账号目前为只读".to_string(),
            "该账号的 Bookmarks 文件可能已加密、版本未知或不支持写回。MarkBay 不会修改它，你仍可管理其他账号。"
                .to_string(),
        )
    } else {
        (
            "warning",
            "没有可显示的书签".to_string(),
            "请重新扫描账号后重试。".to_string(),
        )
    };
    let name = account.display_name();
    rsx! {
        main { class: "main",
            div { class: "main-head",
                div { class: "crumbs",
                    {account_prefix(account)}
                    span { class: "crumb-sep", {icon("chevron", "xxs")} }
                    span { class: "crumb-title-static", "{name}" }
                }
            }
            div { class: "list-scroll",
                div { class: "empty-state",
                    div { class: "empty-icon", {icon(icon_name, "")} }
                    div { class: "empty-title", "{title}" }
                    div { class: "empty-text", "{text}" }
                    div { class: "empty-actions",
                        button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().refresh_clicked(),
                            {icon("refresh", "sm")} "重新扫描账号"
                        }
                        button { class: "btn sm ghost", r#type: "button", onclick: move |_| state.write().open_help(), "使用说明" }
                    }
                }
            }
        }
    }
}

pub(super) fn main_area(
    st: &AppState,
    mut state: Signal<AppState>,
    data: Memo<SharedListData>,
    mut list_window: Signal<VirtualWindow>,
) -> Element {
    let Some(account) = st.current_account() else {
        return rsx! {};
    };
    let shared = data();
    let cached = shared.get();
    let tree = cached.tree.get();
    let (Some(_file), Some(_index), Some(model)) = (
        account.staged.as_deref(),
        tree.index.as_ref(),
        cached.model.as_ref(),
    ) else {
        return main_unavailable(state, account);
    };
    let editable = account.editable();
    let head = main_head(st, state, account, model);
    let toolbar = list_toolbar(st, state, model, editable);
    let list = list_view(st, state, account, model, data, list_window);
    let has_selection = !st.selection.is_empty();
    let action = if has_selection {
        floating_action_bar(st, state, account, model.kind)
    } else {
        rsx! {}
    };

    let warn_el: Element =
        if (!st.warnings.is_empty() || !st.access_denied.is_empty()) && !st.warnings_dismissed {
            let warnings: Vec<String> = st.warnings.clone();
            let t = tr(st.lang);
            rsx! {
                div { class: "warn-banner",
                    {icon("warning", "sm")}
                    div { class: "warn-banner-main",
                        if !st.access_denied.is_empty() {
                            div { "{t.browser_access}" }
                            {super::navigation::access_notice(st, state)}
                        }
                        for w in warnings { div { "{w}" } }
                    }
                    button { class: "warn-banner-close", r#type: "button", aria_label: "关闭提示",
                        onclick: move |_| { state.write().warnings_dismissed = true; },
                        {icon("close", "xs")}
                    }
                }
            }
        } else {
            rsx! {}
        };

    let scroll_cls = if has_selection {
        "list-scroll has-selection"
    } else {
        "list-scroll"
    };
    let len = model.rows.len();
    let stride = virtual_row_stride(st.density);
    let on_scroll = move |evt: ScrollEvent| {
        let next = virtual_window_for_scroll(
            evt.scroll_top(),
            f64::from(evt.client_height()),
            stride,
            len,
        );
        if list_window.peek().ne(&next) {
            list_window.set(next);
        }
    };

    rsx! {
        main { class: "main",
            {head}
            {toolbar}
            div { class: "{scroll_cls}", id: "list-scroll", onscroll: on_scroll,
                {warn_el}
                {list}
            }
            {action}
            {toast_view(st, state)}
        }
    }
}

fn empty_state(
    st: &AppState,
    mut state: Signal<AppState>,
    account: &AccountState,
    model: &ListModel,
) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let editable = account.editable();
    let (icon_name, title, text): (&'static str, String, String) = match model.kind {
        ListKind::Folder => (
            "folder",
            t.empty_folder_title.to_string(),
            t.empty_folder_text.to_string(),
        ),
        ListKind::Search => (
            "search",
            lang.no_search_hit(&model.query),
            t.empty_search_text.to_string(),
        ),
        ListKind::Duplicates => (
            "check",
            t.empty_dups_title.to_string(),
            t.empty_dups_text.to_string(),
        ),
        ListKind::Empty => (
            "check",
            t.empty_dirs_title.to_string(),
            t.empty_dirs_text.to_string(),
        ),
        ListKind::All => (
            "bookmark",
            t.empty_all_title.to_string(),
            t.empty_all_text.to_string(),
        ),
    };
    let actions: Element = match model.kind {
        ListKind::Folder | ListKind::All if editable => rsx! {
            div { class: "empty-actions",
                button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().open_new_bookmark(),
                    {icon("plus", "xs")} "{t.new_bookmark}"
                }
                button { class: "btn sm ghost", r#type: "button", onclick: move |_| state.write().create_new_folder(),
                    {icon("folder-plus", "xs")} "{t.new_folder}"
                }
            }
        },
        ListKind::Search => rsx! {
            div { class: "empty-actions",
                button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().clear_search(), "{t.clear_search}" }
            }
        },
        _ => rsx! {},
    };
    rsx! {
        div { class: "empty-state",
            div { class: "empty-icon", {icon(icon_name, "")} }
            div { class: "empty-title", "{title}" }
            div { class: "empty-text", "{text}" }
            {actions}
        }
    }
}

fn list_view(
    st: &AppState,
    state: Signal<AppState>,
    account: &AccountState,
    model: &ListModel,
    data: Memo<SharedListData>,
    list_window: Signal<VirtualWindow>,
) -> Element {
    let editable = account.editable();
    let show_meta = matches!(
        model.kind,
        ListKind::All | ListKind::Duplicates | ListKind::Empty | ListKind::Search
    );
    let can_reorder = model.kind == ListKind::Folder && editable;
    let query = if model.kind == ListKind::Search {
        model.query.as_str()
    } else {
        ""
    };

    let lang = st.lang;
    let t = tr(lang);
    let empty = empty_state(st, state, account, model);
    let readonly_el: Element = if account.loaded.read_only {
        rsx! {
            div { class: "readonly-banner",
                {icon("shield", "sm")}
                span { "{t.ro_banner}" }
            }
        }
    } else {
        rsx! {}
    };

    let body: Element = if model.rows.is_empty() {
        empty
    } else if model.kind == ListKind::Duplicates {
        rsx! {
            div { class: "dup-list",
                for group in model.groups.iter() {
                    {dup_group_card(st, state, group, model, editable)}
                }
            }
        }
    } else {
        let generation = data.peek().get().generation;
        rsx! {
            VirtualRowList {
                key: "{generation}",
                state,
                data,
                show_meta,
                editable,
                can_reorder,
                query: query.to_string(),
                focus: st.focus,
                row_height: virtual_row_height(st.density),
                window: list_window,
            }
        }
    };

    rsx! {
        {readonly_el}
        {body}
    }
}

const VIRTUAL_OVERSCAN: usize = 8;
const VIRTUAL_FALLBACK_ROWS: usize = 48;
const VIRTUAL_ROW_GAP: f64 = 3.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct VirtualWindow {
    first_visible: usize,
    visible_rows: usize,
}

impl Default for VirtualWindow {
    fn default() -> Self {
        Self {
            first_visible: 0,
            visible_rows: VIRTUAL_FALLBACK_ROWS,
        }
    }
}

fn virtual_row_height(density: Density) -> f64 {
    match density {
        Density::Compact => 36.0,
        Density::Comfortable => 50.0,
    }
}

fn virtual_row_stride(density: Density) -> f64 {
    virtual_row_height(density) + VIRTUAL_ROW_GAP
}

pub(super) fn reset_virtual_window(focus: Option<usize>) -> VirtualWindow {
    match focus {
        Some(index) => VirtualWindow {
            first_visible: index.saturating_sub(VIRTUAL_FALLBACK_ROWS / 2),
            visible_rows: VIRTUAL_FALLBACK_ROWS,
        },
        None => VirtualWindow::default(),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "viewport metrics are non-negative and bounded by the page and list length"
)]
fn virtual_window_for_scroll(
    scroll_top: f64,
    client_height: f64,
    stride: f64,
    len: usize,
) -> VirtualWindow {
    if len == 0 {
        return VirtualWindow::default();
    }
    let first_visible = ((scroll_top.max(0.0) / stride).floor() as usize).min(len - 1);
    let visible_rows = if client_height > 0.0 {
        ((client_height / stride).ceil() as usize).saturating_add(1)
    } else {
        VIRTUAL_FALLBACK_ROWS
    };
    VirtualWindow {
        first_visible,
        visible_rows: visible_rows.max(VIRTUAL_FALLBACK_ROWS),
    }
}

#[component]
fn RowView(
    state: Signal<AppState>,
    row: RowInfo,
    idx: usize,
    show_meta: bool,
    editable: bool,
    can_reorder: bool,
    query: String,
    keep_tag: bool,
) -> Element {
    let st = state.read();
    row_view(
        &st,
        state,
        &row,
        idx,
        show_meta,
        editable,
        can_reorder,
        &query,
        keep_tag,
    )
}

/// Windowed version of the flat list. Only rows near the viewport are mounted;
/// top/bottom padding preserves the browser scrollbar and scroll position.
#[expect(
    clippy::cast_precision_loss,
    reason = "row counts are far below the exact integer range of f64 for UI padding"
)]
#[component]
fn VirtualRowList(
    state: Signal<AppState>,
    data: Memo<SharedListData>,
    show_meta: bool,
    editable: bool,
    can_reorder: bool,
    query: String,
    focus: Option<usize>,
    row_height: f64,
    window: Signal<VirtualWindow>,
) -> Element {
    let last_focus = use_hook(|| RefCell::new(None::<usize>));
    let shared = data();
    let Some(model) = shared.get().model.as_ref() else {
        return rsx! {};
    };
    let len = model.rows.len();
    if len == 0 {
        return rsx! {};
    }
    let stride = row_height + VIRTUAL_ROW_GAP;
    let current = window();
    let mut anchored_first = current.first_visible.min(len - 1);
    let focus_changed = {
        let mut last = last_focus.borrow_mut();
        let changed = *last != focus;
        *last = focus;
        changed
    };
    if focus_changed {
        if let Some(focused) = focus {
            let focused = focused.min(len - 1);
            let normal_start = anchored_first.saturating_sub(VIRTUAL_OVERSCAN);
            let normal_end = (anchored_first + current.visible_rows + VIRTUAL_OVERSCAN).min(len);
            if focused < normal_start || focused >= normal_end {
                anchored_first = focused.saturating_sub(current.visible_rows / 2);
            }
        }
    }
    let start = anchored_first.saturating_sub(VIRTUAL_OVERSCAN).min(len);
    let end = (anchored_first + current.visible_rows + VIRTUAL_OVERSCAN).min(len);
    let top_pad = start as f64 * stride;
    let bottom_pad = (len - end) as f64 * stride;

    rsx! {
        div {
            class: "list virtual",
            style: "padding-top: {top_pad}px; padding-bottom: {bottom_pad}px;",
            for idx in start..end {
                RowView {
                    key: "{model.rows[idx].id}",
                    state,
                    row: model.rows[idx].clone(),
                    idx,
                    show_meta,
                    editable,
                    can_reorder,
                    query: query.clone(),
                    keep_tag: false,
                }
            }
        }
    }
}

fn dup_group_card(
    st: &AppState,
    mut state: Signal<AppState>,
    group: &DupGroupView,
    model: &ListModel,
    editable: bool,
) -> Element {
    let url = group.url.clone();
    let url_btn = url.clone();
    let url_clean = url.clone();
    let pretty = ops::pretty_url(&url);
    let count = group.rows.len();
    let all_extras_sel = group.rows.len() > 1
        && group
            .rows
            .iter()
            .skip(1)
            .all(|r| st.selection.contains(&r.id));
    let lang = st.lang;
    let t = tr(lang);
    let badge = site_badge(&url);

    rsx! {
        div { class: "dup-card", key: "{url}",
            div { class: "dup-card-head",
                span { class: "dup-badge {badge.tone}", "{badge.label}" }
                span { class: "dup-card-url", title: "{url}", "{pretty}" }
                span { class: "dup-card-count", "{lang.count_copies(count)}" }
                if editable && count > 1 {
                    button {
                        class: if all_extras_sel { "dup-select-btn active" } else { "dup-select-btn" },
                        r#type: "button",
                        onclick: move |_| state.write().select_group_extras(&url_btn),
                        if all_extras_sel { "{t.dup_unselect_extras}" } else { "{t.dup_select_extras}" }
                    }
                    button {
                        class: "dup-clean-btn",
                        r#type: "button",
                        onclick: move |_| state.write().cleanup_group_extras(&url_clean),
                        "{t.dup_clean_group}"
                    }
                }
            }
            div { class: "dup-card-rows",
                for (g_idx, row) in group.rows.iter().enumerate() {
                    {row_view(
                        st,
                        state,
                        row,
                        model.rows.iter().position(|r| r.id == row.id).unwrap_or(0),
                        true,
                        editable,
                        false,
                        "",
                        g_idx == 0,
                    )}
                }
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Row rendering takes element-specific view flags; grouping them into a struct would add ceremony without sharing reuse."
)]
fn row_view(
    st: &AppState,
    mut state: Signal<AppState>,
    row: &RowInfo,
    idx: usize,
    show_meta: bool,
    editable: bool,
    can_reorder: bool,
    search_query: &str,
    keep_tag: bool,
) -> Element {
    let id = row.id.clone();
    let selected = st.selection.contains(&id);
    let any_selected = !st.selection.is_empty();
    let focused = st.focus == Some(idx);
    let renaming_value: Option<String> = st
        .renaming
        .as_ref()
        .filter(|r| r.id == id)
        .map(|r| r.value.clone());
    let is_renaming = renaming_value.is_some();
    let is_dragging_any = st.drag.is_some();
    let dragging = st
        .drag
        .as_ref()
        .map(|d| d.ids.iter().any(|x| x == &id))
        .unwrap_or(false);
    let hover_pos: Option<DropPosition> = st
        .drag
        .as_ref()
        .and_then(|d| d.hover.as_ref())
        .filter(|(hid, _)| hid == &id)
        .map(|(_, pos)| *pos);

    let mut cls = String::from("row");
    if selected {
        cls.push_str(" selected");
    }
    if any_selected {
        cls.push_str(" sel-mode");
    }
    if focused {
        cls.push_str(" focused");
    }
    if dragging {
        cls.push_str(" dragging");
    }
    match hover_pos {
        Some(DropPosition::Inside) => cls.push_str(" drop-inside"),
        Some(DropPosition::Before) => cls.push_str(" drop-before"),
        Some(DropPosition::After) => cls.push_str(" drop-after"),
        None => {}
    }

    let title = row.name.clone();
    let is_folder = row.is_folder;
    let url_value = row.url.clone().unwrap_or_default();
    let pretty = if is_folder {
        String::new()
    } else {
        ops::pretty_url(&url_value)
    };
    let badge = if is_folder {
        SiteBadge {
            label: String::new(),
            tone: "folder",
        }
    } else {
        site_badge(&url_value)
    };
    let lang = st.lang;
    let t = tr(lang);
    let path = row.folder_path_text();
    let folder_sub = lang.folder_sub(row.link_count, row.child_count);

    let c_click = id.clone();
    let c_dbl = id.clone();
    let c_ctx = id.clone();
    let c_more = id.clone();
    let c_check = id.clone();
    let c_pd = id.clone();
    let c_ds = id.clone();
    let c_over_in = id.clone();
    let c_leave_in = id.clone();
    let c_drop_in = id.clone();
    let c_over_top = id.clone();
    let c_drop_top = id.clone();
    let c_over_bot = id.clone();
    let c_drop_bot = id.clone();
    let c_reveal = id.clone();
    let c_open = id.clone();
    let c_edit = id.clone();
    let c_move = id.clone();
    let c_copy = id.clone();
    let c_del = id.clone();
    let c_key = id;
    let rename_value = renaming_value.unwrap_or_default();
    let can_open_url =
        !is_folder && (url_value.starts_with("http://") || url_value.starts_with("https://"));

    rsx! {
        div {
            class: "{cls}",
            key: "{c_key}",
            role: "option",
            aria_selected: if selected { "true" } else { "false" },
            tabindex: "-1",
            draggable: if editable && !is_renaming { "true" } else { "false" },
            onclick: move |evt: MouseEvent| {
                let m = evt.modifiers();
                state.write().row_click(
                    &c_click,
                    m.contains(Modifiers::CONTROL) || m.contains(Modifiers::META),
                    m.contains(Modifiers::SHIFT),
                );
            },
            ondoubleclick: move |_| { state.write().open_entry(&c_dbl); },
            oncontextmenu: move |evt: MouseEvent| {
                evt.prevent_default();
                let p = evt.client_coordinates();
                state.write().open_row_menu(&c_ctx, p.x, p.y);
            },
            onpointerdown: move |_| {
                if editable {
                    let ids = state.read().drag_ids_for(&c_pd);
                    if !ids.is_empty() {
                        let literal = serde_json::to_string(&ids.join(",")).unwrap_or_default();
                        document::eval(&format!("window.__mnDragIds = {literal};"));
                    }
                }
            },
            ondragstart: move |evt: DragEvent| {
                if editable {
                    state.write().begin_drag(&c_ds);
                    if state.read().drag.is_none() {
                        evt.prevent_default();
                    }
                } else {
                    evt.prevent_default();
                }
            },
            ondragend: move |_| { state.write().end_drag(); },
            ondragover: move |evt: DragEvent| {
                let target_pos = if is_folder { DropPosition::Inside } else { DropPosition::After };
                if state.write().drag_over_pos(&c_over_in, target_pos) {
                    evt.prevent_default();
                }
            },
            ondragleave: move |_| { state.write().drag_leave(&c_leave_in); },
            ondrop: move |evt: DragEvent| {
                evt.prevent_default();
                let fallback = if is_folder { DropPosition::Inside } else { DropPosition::After };
                state.write().drop_on(&c_drop_in, fallback);
            },

            // Invisible drop-reorder strips (active only while dragging inside a folder).
            if is_dragging_any && can_reorder && !dragging {
                div {
                    class: "drop-strip top",
                    ondragover: move |evt: DragEvent| {
                        evt.stop_propagation();
                        if state.write().drag_over_pos(&c_over_top, DropPosition::Before) {
                            evt.prevent_default();
                        }
                    },
                    ondrop: move |evt: DragEvent| {
                        evt.stop_propagation();
                        evt.prevent_default();
                        state.write().drop_on(&c_drop_top, DropPosition::Before);
                    },
                }
                div {
                    class: "drop-strip bottom",
                    ondragover: move |evt: DragEvent| {
                        evt.stop_propagation();
                        if state.write().drag_over_pos(&c_over_bot, DropPosition::After) {
                            evt.prevent_default();
                        }
                    },
                    ondrop: move |evt: DragEvent| {
                        evt.stop_propagation();
                        evt.prevent_default();
                        state.write().drop_on(&c_drop_bot, DropPosition::After);
                    },
                }
            }

            if can_reorder {
                span { class: "drag-grip", aria_hidden: "true", {icon("grip", "xs")} }
            }

            button {
                class: "check",
                r#type: "button",
                role: "checkbox",
                aria_checked: if selected { "true" } else { "false" },
                aria_label: "选择 {title}",
                onclick: move |evt: MouseEvent| {
                    evt.stop_propagation();
                    state.write().toggle_check(&c_check, idx);
                },
                {icon("check", "")}
            }

            if is_folder {
                span { class: "tile folder", {icon("folder", "")} }
            } else {
                span { class: "tile {badge.tone}", "{badge.label}" }
            }

            div { class: "row-main",
                div { class: "row-title",
                    if is_renaming {
                        input {
                            class: "rename-input",
                            r#type: "text",
                            value: "{rename_value}",
                            aria_label: "重命名 {title}",
                            spellcheck: "false",
                            autocomplete: "off",
                            autofocus: true,
                            oninput: move |evt: FormEvent| state.write().set_rename_value(evt.value()),
                            onkeydown: move |evt: KeyboardEvent| {
                                match evt.key() {
                                    Key::Enter => { evt.prevent_default(); state.write().commit_rename(); }
                                    Key::Escape => { evt.prevent_default(); state.write().cancel_rename(); }
                                    _ => {}
                                }
                            },
                            onblur: move |_| { state.write().commit_rename(); },
                            onclick: move |evt: MouseEvent| { evt.stop_propagation(); },
                            onpointerdown: move |evt: PointerEvent| { evt.stop_propagation(); },
                            ondoubleclick: move |evt: MouseEvent| { evt.stop_propagation(); },
                        }
                    } else {
                        span { class: "row-title-text", title: "{title}",
                            {highlighted_text(&title, search_query)}
                        }
                        if keep_tag {
                            span { class: "keep-tag", "{t.keep_tag}" }
                        }
                    }
                }
                div { class: "row-sub",
                    if is_folder {
                        span { class: "folder-sub", "{folder_sub}" }
                    } else {
                        span { class: "url-text", title: "{url_value}",
                            {highlighted_text(&pretty, search_query)}
                        }
                    }
                }
            }

            div { class: "row-right",
                if show_meta && !path.is_empty() {
                    button {
                        class: "row-path-btn",
                        r#type: "button",
                        title: "定位到：{path}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().reveal_in_folder(&c_reveal);
                        },
                        {icon("folder", "xxs")}
                        span { class: "row-path-text",
                            {highlighted_text(&path, search_query)}
                        }
                    }
                }
                div { class: "row-hover-actions",
                    if can_open_url || is_folder {
                        button {
                            class: "row-act", r#type: "button",
                            title: if is_folder { t.open_folder } else { t.open_link },
                            aria_label: if is_folder { t.open_folder } else { t.open_link },
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                state.write().open_entry(&c_open);
                            },
                            {icon(if is_folder { "open" } else { "external" }, "xs")}
                        }
                    }
                    if editable {
                        button {
                            class: "row-act", r#type: "button",
                            title: if is_folder { t.rename } else { t.edit_bookmark },
                            aria_label: if is_folder { t.rename } else { t.edit_bookmark },
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                if is_folder {
                                    state.write().start_rename(&c_edit);
                                } else {
                                    state.write().open_edit_bookmark(&c_edit);
                                }
                            },
                            {icon("edit", "xs")}
                        }
                        button {
                            class: "row-act", r#type: "button",
                            title: "{t.move_to}", aria_label: "{t.move_to}",
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                state.write().open_move_dialog_for(std::slice::from_ref(&c_move));
                            },
                            {icon("move", "xs")}
                        }
                    }
                    button {
                        class: "row-act", r#type: "button", title: "{t.copy_to_others}", aria_label: "{t.copy_to_others}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().open_copy_for_ids(std::slice::from_ref(&c_copy));
                        },
                        {icon("copy", "xs")}
                    }
                    if editable {
                        button {
                            class: "row-act danger", r#type: "button",
                            title: "{t.delete}", aria_label: "{t.delete}",
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                state.write().delete_ids(std::slice::from_ref(&c_del));
                            },
                            {icon("trash", "xs")}
                        }
                    }
                    button {
                        class: "row-act", r#type: "button", aria_label: "{t.more_menu}", title: "{t.more_menu}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            let p = evt.client_coordinates();
                            state.write().open_row_menu(&c_more, p.x - 196.0, p.y + 8.0);
                        },
                        {icon("more", "xs")}
                    }
                }
            }
        }
    }
}

fn floating_action_bar(
    st: &AppState,
    mut state: Signal<AppState>,
    account: &AccountState,
    kind: ListKind,
) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let selected = st.selection.len();
    let editable = account.editable();
    let has_links = st.top_selected().iter().any(|r| !r.is_folder);
    let cleanup_mode = matches!(kind, ListKind::Duplicates | ListKind::Empty);

    rsx! {
        div { class: "action-pill-wrap",
            div { class: "action-pill", role: "toolbar", aria_label: "{t.more_menu}",
                div { class: "pill-count",
                    span { class: "pill-dot" }
                    span { "{lang.selected_count(selected)}" }
                }
                div { class: "pill-sep" }
                div { class: "pill-actions",
                    if has_links {
                        button {
                            class: "pill-btn", r#type: "button", title: "{t.copy_url} (Ctrl+C)",
                            onclick: move |_| state.write().copy_selected_urls(),
                            {icon("link", "xs")}
                            span { "{t.copy_url}" }
                        }
                    }
                    if editable {
                        button {
                            class: "pill-btn", r#type: "button", title: "{t.move_to} (Ctrl+Shift+M)",
                            onclick: move |_| state.write().open_move_dialog(),
                            {icon("move", "xs")}
                            span { "{t.move_to}" }
                        }
                    }
                    button {
                        class: if cleanup_mode { "pill-btn" } else { "pill-btn accent" },
                        r#type: "button",
                        title: "{t.copy_to_others} (Ctrl+Shift+C)",
                        onclick: move |_| state.write().open_copy_selected(),
                        {icon("copy", "xs")}
                        span { "{t.copy_to_others}" }
                    }
                    if editable {
                        button {
                            class: if cleanup_mode { "pill-btn danger-primary" } else { "pill-btn danger" },
                            r#type: "button",
                            title: "{t.delete} (Delete)",
                            onclick: move |_| state.write().delete_selected(),
                            {icon("trash", "xs")}
                            span { "{t.delete}" }
                        }
                    }
                }
                div { class: "pill-sep" }
                button {
                    class: "pill-close", r#type: "button", title: "{t.unselect_all} (Esc)", aria_label: "{t.unselect_all}",
                    onclick: move |_| state.write().clear_selection(),
                    {icon("close", "xs")}
                }
            }
        }
    }
}

#[cfg(test)]
mod virtual_list_tests {
    use super::*;

    #[test]
    fn window_tracks_scroll_and_clamps_to_list_end() {
        let window = virtual_window_for_scroll(531.0, 500.0, 53.0, 10_000);
        assert_eq!(window.first_visible, 10);
        assert_eq!(window.visible_rows, VIRTUAL_FALLBACK_ROWS);

        let tail = virtual_window_for_scroll(1.0e9, 0.0, 53.0, 100);
        assert_eq!(tail.first_visible, 99);
        assert_eq!(tail.visible_rows, VIRTUAL_FALLBACK_ROWS);
    }

    #[test]
    fn compact_density_uses_a_shorter_stride() {
        assert!((virtual_row_stride(Density::Compact) - 39.0).abs() < f64::EPSILON);
        assert!((virtual_row_stride(Density::Comfortable) - 53.0).abs() < f64::EPSILON);
    }
}
