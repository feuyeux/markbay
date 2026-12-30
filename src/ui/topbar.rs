use markbay_core::bridge_setup::ProfileExtensionState;

use super::*;

fn brand() -> Element {
    rsx! {
        div { class: "brand", title: "MarkBay", aria_label: "MarkBay",
            div { class: "brand-mark", {icon("brand", "")} }
        }
    }
}

fn live_status_pill(st: &AppState, mut state: Signal<AppState>) -> Element {
    let t = tr(st.lang);
    if st.is_syncing() {
        return rsx! {
            span { class: "live-pill on syncing",
                {icon("cloud", "xs")}
                span { "{t.live_syncing}" }
            }
        };
    }
    if let Some(account) = st.current_account() {
        let aid = account.id();
        if st.bridge_outdated.contains(aid) {
            let cid = aid.to_owned();
            return rsx! {
                button {
                    class: "live-pill warn",
                    r#type: "button",
                    title: "{t.bridge_outdated_title}",
                    onclick: move |_| state.write().connect_or_install_bridge(&cid),
                    {icon("warning", "xs")}
                    span { "{t.bridge_reload_btn}" }
                }
            };
        }
        if st.live_connected.contains(aid) {
            let connected = st.live_connected.len();
            return rsx! {
                button {
                    class: "live-pill on",
                    r#type: "button",
                    title: "{t.sync_title}",
                    onclick: move |_| state.write().open_sync_modal(),
                    span { class: "live-dot ok" }
                    span { "{t.live_sync}" }
                    if connected > 1 {
                        span { class: "live-pill-count", "{connected}" }
                    }
                }
            };
        }
        if account.needs_live_bridge() {
            let probe = st.bridge_probe(aid);
            let cid = aid.to_owned();
            let (cls, ic, label) = match probe.extension {
                ProfileExtensionState::Installed => {
                    ("live-pill ready", "power", t.bridge_connect_btn)
                }
                ProfileExtensionState::Disabled => {
                    ("live-pill warn", "warning", t.bridge_enable_btn)
                }
                ProfileExtensionState::NotInstalled | ProfileExtensionState::PathMismatch => {
                    ("live-pill warn", "sparkles", t.bridge_install_btn)
                }
            };
            return rsx! {
                button {
                    class: "{cls}",
                    r#type: "button",
                    title: "{t.bridge_setup}",
                    onclick: move |_| state.write().connect_or_install_bridge(&cid),
                    {icon(ic, "xs")}
                    span { "{label}" }
                }
            };
        }
    }
    let connected = st.live_connected.len();
    rsx! {
        button {
            class: "live-pill",
            r#type: "button",
            title: "{t.sync_title}",
            onclick: move |_| state.write().open_sync_modal(),
            {icon("cloud", "xs")}
            span { "{t.sync_title}" }
            if connected > 0 {
                span { class: "live-pill-count", "{connected}" }
            }
        }
    }
}

pub(super) fn topbar(st: &AppState, mut state: Signal<AppState>) -> Element {
    let lang = st.lang;
    let t = tr(lang);

    let has_search = !st.search.is_empty();
    let scope_chip = st
        .current_account()
        .map(|a| (a.loaded.info.browser, a.display_name()));

    let undo_empty = st.history.is_empty();
    let redo_empty = st.future.is_empty();
    let undo_title = lang.undo_title(st.history.len());
    let redo_title = lang.redo_title(st.future.len());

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
                div { class: "top-history-group",
                    button {
                        class: "icon-btn subtle",
                        r#type: "button",
                        disabled: undo_empty,
                        title: "{undo_title}",
                        aria_label: "{t.undo}",
                        onclick: move |_| state.write().undo(),
                        {icon("undo", "xs")}
                    }
                    button {
                        class: "icon-btn subtle",
                        r#type: "button",
                        disabled: redo_empty,
                        title: "{redo_title}",
                        aria_label: "{t.redo}",
                        onclick: move |_| state.write().redo(),
                        {icon("redo", "xs")}
                    }
                }

                {live_status_pill(st, state)}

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
