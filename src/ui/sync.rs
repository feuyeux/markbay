use markbay_core::bridge_setup::ProfileExtensionState;

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BridgeActionScope {
    Required,
    Optional,
}

pub(super) fn account_bridge_action(
    st: &AppState,
    mut state: Signal<AppState>,
    account_id: &str,
    scope: BridgeActionScope,
) -> Element {
    let t = tr(st.lang);
    if st.bridge_outdated.contains(account_id) {
        let aid = account_id.to_owned();
        return rsx! {
            button {
                class: "btn sm bridge-act-btn warn",
                r#type: "button",
                onclick: move |evt: MouseEvent| {
                    evt.stop_propagation();
                    state.write().connect_or_install_bridge(&aid);
                },
                {icon("warning", "xxs")}
                "{t.bridge_reload_btn}"
            }
        };
    }
    if st.live_connected.contains(account_id) {
        return rsx! {
            span { class: "sync-live-badge",
                {icon("cloud", "xxs")}
                "{t.live_sync}"
            }
        };
    }
    let probe = st.bridge_probe(account_id);
    if scope == BridgeActionScope::Optional
        && probe.extension == ProfileExtensionState::NotInstalled
    {
        return rsx! {};
    }
    let (cls, ic, label) = match probe.extension {
        ProfileExtensionState::Installed => {
            ("btn sm soft bridge-act-btn", "power", t.bridge_connect_btn)
        }
        ProfileExtensionState::Disabled => {
            ("btn sm bridge-act-btn warn", "warning", t.bridge_enable_btn)
        }
        ProfileExtensionState::PathMismatch => (
            "btn sm primary bridge-act-btn",
            "refresh",
            t.bridge_reinstall_btn,
        ),
        ProfileExtensionState::NotInstalled => (
            "btn sm primary bridge-act-btn",
            "sparkles",
            t.bridge_install_btn,
        ),
    };
    let aid = account_id.to_owned();
    rsx! {
        button {
            class: "{cls}",
            r#type: "button",
            onclick: move |evt: MouseEvent| {
                evt.stop_propagation();
                state.write().connect_or_install_bridge(&aid);
            },
            {icon(ic, "xxs")}
            "{label}"
        }
    }
}

pub(super) fn bridge_setup(st: &AppState, mut state: Signal<AppState>) -> Element {
    let lang = st.lang;
    let t = tr(lang);

    if let Some(err) = &st.live_error {
        return rsx! {
            div { class: "callout warn bridge-setup",
                {icon("warning", "sm")}
                div { class: "callout-main", "{err}" }
            }
        };
    }

    if let Some(active_id) = st.active_setup_account.as_deref() {
        if let Some(acct) = st.accounts.iter().find(|a| a.id() == active_id) {
            let name = acct.display_name();
            let browser = acct.loaded.info.browser;
            let is_connected = st.live_connected.contains(active_id);
            let probe = st.bridge_probe(active_id);

            if is_connected {
                let next_target = st
                    .next_setup_account(active_id)
                    .map(|a| (a.id().to_owned(), a.display_name()));
                let done_msg = lang.bridge_setup_connected_msg(&name);
                return rsx! {
                    div { class: "live-card connected bridge-setup",
                        div { class: "live-card-head",
                            {icon("check", "sm")}
                            strong { "{done_msg}" }
                            button {
                                class: "icon-btn subtle bridge-dismiss",
                                r#type: "button",
                                aria_label: "{t.close}",
                                onclick: move |_| state.write().dismiss_bridge_setup(),
                                {icon("close", "xs")}
                            }
                        }
                        p { class: "live-card-summary", "{t.bridge_auto_upgrade_note}" }
                        if let Some((next_id, next_name)) = next_target {
                            div { class: "live-actions",
                                button {
                                    class: "btn sm primary",
                                    r#type: "button",
                                    onclick: move |_| state.write().connect_or_install_bridge(&next_id),
                                    {icon("sparkles", "xs")}
                                    "{lang.bridge_setup_next_btn(&next_name)}"
                                }
                            }
                        }
                    }
                };
            }
            if st.bridge_outdated.contains(active_id) {
                let reopen_id = active_id.to_owned();
                return rsx! {
                    div { class: "live-card bridge-setup",
                        div { class: "live-card-head",
                            {icon("warning", "sm")}
                            strong { "{name}" }
                            span { class: "bridge-wait-pill", "{t.bridge_outdated_title}" }
                            button {
                                class: "icon-btn subtle bridge-dismiss",
                                r#type: "button",
                                aria_label: "{t.close}",
                                onclick: move |_| state.write().dismiss_bridge_setup(),
                                {icon("close", "xs")}
                            }
                        }
                        p { class: "live-card-summary", "{t.bridge_outdated_help}" }
                        div { class: "live-actions",
                            button {
                                class: "btn sm primary",
                                r#type: "button",
                                onclick: move |_| state.write().reopen_bridge_profile(&reopen_id),
                                {icon("external", "xs")}
                                "{t.bridge_reopen_browser}"
                            }
                        }
                    }
                };
            }

            let reopen_id = active_id.to_owned();
            let is_disabled = probe.extension == ProfileExtensionState::Disabled;
            let step1_text = if probe.developer_mode {
                t.bridge_step1_dev_ready
            } else {
                t.bridge_step1_dev_needed
            };
            let step2_text = match browser {
                Browser::Chrome => t.bridge_step2_chrome,
                Browser::Edge => t.bridge_step2_edge,
            };
            return rsx! {
                div { class: "live-card bridge-setup",
                    div { class: "live-card-head",
                        span { class: "bridge-pulse" }
                        {browser_icon(browser, "xs")}
                        strong { "{name}" }
                        span { class: "bridge-wait-pill", "{t.bridge_waiting_title}" }
                        button {
                            class: "icon-btn subtle bridge-dismiss",
                            r#type: "button",
                            aria_label: "{t.close}",
                            onclick: move |_| state.write().dismiss_bridge_setup(),
                            {icon("close", "xs")}
                        }
                    }
                    if is_disabled {
                        p { class: "live-card-summary", "{t.bridge_disabled_title}" }
                    } else {
                        ol { class: "sync-steps live-steps",
                            li { class: if probe.developer_mode { "step-done" } else { "" },
                                span { class: if probe.developer_mode { "sync-step-num ok" } else { "sync-step-num" },
                                    if probe.developer_mode {
                                        {icon("check", "xxs")}
                                    } else {
                                        "1"
                                    }
                                }
                                span { "{step1_text}" }
                            }
                            li {
                                span { class: "sync-step-num", "2" }
                                span { "{step2_text}" }
                            }
                        }
                    }
                    div { class: "live-actions",
                        button {
                            class: "btn sm soft",
                            r#type: "button",
                            onclick: move |_| state.write().reopen_bridge_profile(&reopen_id),
                            {icon("external", "xs")}
                            "{t.bridge_reopen_browser}"
                        }
                        if !is_disabled {
                            button {
                                class: "btn sm",
                                r#type: "button",
                                onclick: move |_| state.write().reveal_bridge_folder(),
                                {icon("folder-open", "xs")}
                                "{t.bridge_open_folder}"
                            }
                            button {
                                class: "btn sm ghost",
                                r#type: "button",
                                onclick: move |_| state.write().copy_bridge_path(),
                                {icon("clipboard", "xs")}
                                "{t.bridge_copy_path}"
                            }
                        }
                    }
                }
            };
        }
    }

    if let Some(account_id) = st
        .accounts
        .iter()
        .find(|a| st.bridge_outdated.contains(a.id()))
        .map(|a| a.id().to_owned())
    {
        let count = st.bridge_outdated.len();
        return rsx! {
            div { class: "live-card bridge-setup",
                div { class: "live-card-head",
                    {icon("warning", "sm")}
                    strong { "{t.bridge_outdated_title}" }
                    if count > 1 {
                        span { class: "bridge-wait-pill", "{count}" }
                    }
                }
                p { class: "live-card-summary", "{t.bridge_outdated_help}" }
                div { class: "live-actions",
                    button {
                        class: "btn sm primary",
                        r#type: "button",
                        onclick: move |_| state.write().connect_or_install_bridge(&account_id),
                        {icon("refresh", "xs")}
                        "{t.bridge_reload_btn}"
                    }
                }
            }
        };
    }

    let installed_offline = st.installed_offline_accounts().len();
    rsx! {
        div { class: "live-card bridge-setup",
            div { class: "live-card-head",
                {icon("sparkles", "sm")}
                span { class: "bridge-summary-text", "{t.bridge_setup}" }
            }
            if installed_offline > 0 {
                div { class: "live-actions",
                    button {
                        class: "btn sm primary",
                        r#type: "button",
                        onclick: move |_| state.write().connect_all_installed_bridges(),
                        {icon("power", "xs")}
                        "{lang.bridge_connect_all_btn(installed_offline)}"
                    }
                }
            }
        }
    }
}

/// Full-width cloud-sync overview: which accounts can reach other devices via
/// Chrome Sync / Edge Sync, with one-click connect & guided plugin setup.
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
            let avatar_src = info
                .avatar
                .as_ref()
                .map(|avatar| Arc::clone(&avatar.data_url));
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
            let scope = if account.needs_live_bridge() {
                BridgeActionScope::Required
            } else {
                BridgeActionScope::Optional
            };
            let action_el = account_bridge_action(st, state, account.id(), scope);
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
                    {action_el}
                }
            }
        })
        .collect();

    let show_setup = st.live_error.is_some()
        || st.active_setup_account.is_some()
        || !st.bridge_outdated.is_empty()
        || st
            .accounts
            .iter()
            .any(|a| a.needs_live_bridge() && !st.live_connected.contains(a.id()))
        || !st.installed_offline_accounts().is_empty();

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
                    if show_setup {
                        {bridge_setup(st, state)}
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
