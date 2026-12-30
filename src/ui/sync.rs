use super::*;

pub(super) fn bridge_setup(st: &AppState) -> Element {
    let t = tr(st.lang);
    let dir = st.data_dir.join(markbay_core::live_bridge::BRIDGE_DIR_NAME);
    let path = dir.display().to_string();
    rsx! {
        div { class: "callout warn bridge-setup",
            {icon("warning", "sm")}
            div { class: "callout-main",
                if let Some(err) = &st.live_error {
                    "{err}"
                } else {
                    div { "{t.bridge_setup}" }
                    code { "{path}" }
                }
            }
        }
    }
}

/// Full-width cloud-sync overview: which accounts can reach other devices via
/// Chrome Sync / Edge Sync, and how saving local files fits into that flow.
pub(super) fn modal_sync(st: &AppState, mut state: Signal<AppState>) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let total = st.accounts.len();
    let enabled = st
        .accounts
        .iter()
        .filter(|account| account.loaded.info.sync_enabled)
        .count();
    let summary = lang.sync_summary(enabled, total);

    let rows: Vec<Element> = st
        .accounts
        .iter()
        .map(|account| {
            let info = &account.loaded.info;
            let name = account.display_name();
            let initial = avatar_initial(&name);
            let color = account_color(account.id());
            let avatar_src = info.avatar.as_ref().map(|avatar| avatar.data_url.clone());
            let browser = info.browser;
            let sub = if info.signed_in {
                account.subtitle()
            } else {
                lang.account_subtitle_local(browser.label())
            };
            let is_current = st.current == account.id();
            let state_cls = if info.browser_sync && info.account_bookmarks {
                "both"
            } else if info.account_bookmarks {
                "account"
            } else if info.browser_sync {
                "browser"
            } else {
                "local"
            };
            let state_label = match state_cls {
                "both" => t.sync_kind_both,
                "account" => t.sync_kind_account,
                "browser" => t.sync_kind_browser,
                _ => t.sync_kind_local,
            };
            let row_cls = if info.sync_enabled {
                "sync-account on"
            } else {
                "sync-account"
            };
            let is_live = st.live_connected.contains(account.id());
            rsx! {
                div { class: "{row_cls}", key: "{account.id()}",
                    span { class: "sync-avatar", style: "background:{color}",
                        {avatar_face(avatar_src, &initial)}
                    }
                    div { class: "sync-account-main",
                        div { class: "sync-account-name-line",
                            span { class: "sync-account-name", "{name}" }
                            if is_current {
                                span { class: "switcher-cur-tag", "{t.current_tag}" }
                            }
                        }
                        div { class: "sync-account-sub",
                            {browser_icon(browser, "xxs")}
                            span { "{sub}" }
                        }
                    }
                    if let Some(problem) = &account.sync_problem {
                        span { class: "sync-live-badge offline", "{problem}" }
                    }
                    span { class: "sync-state {state_cls}",
                        if info.sync_enabled {
                            {icon("cloud", "xxs")}
                        }
                        "{state_label}"
                    }
                    if is_live {
                        span { class: "sync-live-badge",
                            {icon("cloud", "xxs")}
                            "{t.live_sync}"
                        }
                    } else if account.needs_live_bridge() {
                        span { class: "sync-live-badge offline", "{t.live_disconnected}" }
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
                class: "modal sync-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{t.sync_title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.sync_title, t.sync_sub)}
                div { class: "modal-body",
                    {transfer::cross_browser_button(st, state)}
                    if st.live_error.is_some() || st.accounts.iter().any(|a| !st.live_connected.contains(a.id())) {
                        {bridge_setup(st)}
                    }
                    div { class: "sync-overview",
                        span { class: "sync-overview-label", "{summary}" }
                    }
                    div { class: "sync-list",
                        for row in rows { {row} }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button {
                        class: "btn ghost",
                        r#type: "button",
                        onclick: move |_| state.write().refresh_clicked(),
                        {icon("refresh", "sm")}
                        "{t.rescan_accounts}"
                    }
                    button {
                        class: "btn primary",
                        r#type: "button",
                        autofocus: true,
                        onclick: move |_| state.write().close_modal(),
                        "{t.done}"
                    }
                }
            }
        }
    }
}
