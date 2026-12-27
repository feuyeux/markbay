use super::*;

pub(super) fn cross_browser_button(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(account) = st.current_account().filter(|a| a.staged.is_some()) else {
        return rsx! {};
    };
    let from = account.loaded.info.browser;
    let to = other_browser(from);
    let t = tr(st.lang);
    rsx! {
        button {
            class: "cross-browser-copy", r#type: "button",
            title: "{t.browser_transfer_note}",
            onclick: move |_| state.write().open_cross_browser_copy(),
            {browser_icon(from, "xs")}
            "{from.label()} → "
            {browser_icon(to, "xs")}
            "{to.label()}"
            span { "{t.copy_sync}" }
        }
    }
}

pub(super) fn destination_tabs(
    lang: Lang,
    mut state: Signal<AppState>,
    dialog: &CopyDialog,
) -> Element {
    let buttons = [None, Some(Browser::Chrome), Some(Browser::Edge)]
        .into_iter()
        .map(|browser| {
            let active = browser == dialog.browser_filter;
            let name = browser.map_or(tr(lang).all, Browser::label);
            let count = dialog.target_count(browser);
            rsx! {
                button {
                    class: if active { "chip-filter active" } else { "chip-filter" },
                    r#type: "button", aria_pressed: "{active}",
                    onclick: move |_| state.write().copy_set_browser(browser),
                    if let Some(browser) = browser { {browser_icon(browser, "xs")} }
                    "{name} ({count})"
                }
            }
        });
    rsx! { div { class: "copy-browser-tabs", for button in buttons { {button} } } }
}

pub(super) fn unavailable_targets(
    st: &AppState,
    mut state: Signal<AppState>,
    dialog: &CopyDialog,
) -> Element {
    let t = tr(st.lang);
    let unavailable = st
        .accounts
        .iter()
        .filter(|account| {
            account.id() != dialog.source_account
                && !account.editable()
                && dialog
                    .browser_filter
                    .is_none_or(|browser| browser == account.loaded.info.browser)
        })
        .map(|account| {
            let reason = account.loaded.error.as_deref().unwrap_or(t.readonly);
            rsx! {
                div { class: "unavailable-target",
                    {icon("lock", "xs")}
                    span { strong { "{account.label()}" } " · {reason}" }
                }
            }
        })
        .collect::<Vec<_>>();
    let empty = dialog.target_count(dialog.browser_filter) == 0;
    if !empty && unavailable.is_empty() {
        return rsx! {};
    }
    let warnings = st
        .warnings
        .iter()
        .filter(|warning| {
            empty
                && dialog
                    .browser_filter
                    .is_none_or(|browser| warning.starts_with(browser.label()))
        })
        .collect::<Vec<_>>();
    let show_hint = empty && warnings.is_empty();
    rsx! {
        div { class: "copy-unavailable",
            for row in unavailable { {row} }
            for warning in warnings { div { "{warning}" } }
            if show_hint { div { "{t.copy_missing}" } }
            button { class: "link-btn", r#type: "button",
                onclick: move |_| state.write().refresh_clicked(),
                "{t.rescan_accounts}"
            }
        }
    }
}

pub(super) fn instructions(
    lang: Lang,
    mut state: Signal<AppState>,
    result: &Result<std::path::PathBuf, String>,
) -> Element {
    let t = tr(lang);
    let path = result
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let open_path = path.clone();
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal wide", role: "dialog", aria_modal: "true", aria_label: "{t.browser_transfer}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.browser_transfer, "")}
                div { class: "modal-body",
                    if let Err(error) = result {
                        div { class: "callout warn", "{error}" }
                    } else {
                        div { class: "callout warn", {icon("info", "sm")} "{t.transfer_prepared}" }
                        ol { class: "sync-steps",
                            for (index, step) in t.transfer_steps.iter().enumerate() {
                                li {
                                    span { class: "sync-step-num", "{index + 1}" }
                                    span { "{step}" }
                                }
                            }
                        }
                        div { class: "transfer-path", code { "{path}" } }
                    }
                }
                div { class: "modal-foot",
                    if result.is_ok() {
                        button { class: "btn", r#type: "button",
                            onclick: move |_| state.write().copy_transfer_path(),
                            "{t.copy_path}"
                        }
                        button { class: "btn", r#type: "button",
                            onclick: move |_| {
                                if let Err(err) = open::that(&open_path) {
                                    state.write().modal = Some(Modal::BrowserTransfer(Err(err.to_string())));
                                }
                            },
                            {icon("folder-open", "xs")} "{t.open_folder}"
                        }
                    }
                    div { class: "grow" }
                    button { class: "btn primary", r#type: "button", autofocus: true, onclick: move |_| state.write().close_modal(), "{t.done}" }
                }
            }
        }
    }
}
