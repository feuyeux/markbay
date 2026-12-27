use super::*;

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
    let live_count = st.live_connected.len();
    let live_summary = if live_count > 0 {
        t.live_connected_summary
    } else {
        t.live_disconnected_summary
    };
    let bridge_dir = st.data_dir.join(markbay_core::live_bridge::BRIDGE_DIR_NAME);
    let bridge_text = bridge_dir.display().to_string();
    let bridge_open = bridge_dir;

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
                    div { class: if live_count > 0 { "live-card connected" } else { "live-card" },
                        div { class: "live-card-head",
                            {icon("cloud", "sm")}
                            strong { "{t.live_help_title}" }
                            if live_count > 0 {
                                span { class: "live-count", "{live_count} / {total}" }
                            }
                        }
                        p { class: "live-card-summary", "{live_summary}" }
                        div { class: "live-actions",
                            button {
                                class: "btn sm soft",
                                r#type: "button",
                                onclick: move |_| state.write().recheck_live_connection(),
                                {icon("refresh", "xs")}
                                "{t.recheck}"
                            }
                        }
                        if let Some(error) = st.live_error.as_deref() {
                            div { class: "callout warn", "{error}" }
                        }
                        if live_count == 0 {
                            ol { class: "sync-steps live-steps",
                                for (index, step) in t.live_help_steps.iter().enumerate() {
                                    li {
                                        span { class: "sync-step-num", "{index + 1}" }
                                        span { "{step}" }
                                    }
                                }
                            }
                            div { class: "transfer-path", code { "{bridge_text}" } }
                            div { class: "live-actions",
                                button {
                                    class: "btn sm soft",
                                    r#type: "button",
                                    onclick: move |_| state.write().copy_live_bridge_path(),
                                    "{t.copy_path}"
                                }
                                button {
                                    class: "btn sm soft",
                                    r#type: "button",
                                    onclick: move |_| {
                                        if let Err(err) = open::that(&bridge_open) {
                                            state.write().show_toast(
                                                format!("无法打开实时同步助手文件夹：{err}"),
                                                ToastKind::Error,
                                                None,
                                            );
                                        }
                                    },
                                    "{t.open_folder}"
                                }
                            }
                        }
                        div { class: "modal-note",
                            {icon("info", "xs")}
                            span { "{t.live_help_note}" }
                        }
                    }
                    div { class: "callout sync-lead",
                        {icon("shield", "sm")}
                        div { class: "callout-main", "{t.sync_lead}" }
                    }
                    {transfer::cross_browser_button(st, state)}
                    div { class: "sync-overview",
                        span { class: "sync-overview-label", "{summary}" }
                    }
                    div { class: "sync-list",
                        for row in rows { {row} }
                    }
                    ol { class: "sync-steps",
                        li {
                            span { class: "sync-step-num", "1" }
                            span { "{t.sync_step_1}" }
                        }
                        li {
                            span { class: "sync-step-num", "2" }
                            span { "{t.sync_step_2}" }
                        }
                        li {
                            span { class: "sync-step-num", "3" }
                            span { "{t.sync_step_3}" }
                        }
                    }
                    div { class: "modal-note",
                        {icon("info", "sm")}
                        span { "{t.sync_note}" }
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
