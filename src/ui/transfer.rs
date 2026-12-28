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
            title: "{t.live_connected_summary}",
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
