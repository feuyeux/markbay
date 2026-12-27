use super::*;

// -- Confirm Modal -----------------------------------------------------------

pub(super) fn modal_confirm(
    lang: Lang,
    mut state: Signal<AppState>,
    dialog: &ConfirmDialog,
) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let body = dialog.body.clone();
    let confirm_label = dialog.confirm_label.clone();
    let action = dialog.action.clone();
    let is_busy = dialog.quitting;
    let replacing = matches!(action, ConfirmAction::ReplaceBookmarks(_));
    let btn_label = if is_busy {
        t.quitting_label.to_string()
    } else {
        confirm_label
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, &title, "")}
                div { class: "modal-body",
                    div { class: "callout warn",
                        {icon("warning", "sm")}
                        div { class: "callout-main", style: "white-space: pre-line; overflow-wrap: anywhere", "{body}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", autofocus: replacing, disabled: is_busy, onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button {
                        class: "btn primary danger-solid",
                        r#type: "button",
                        autofocus: !replacing,
                        disabled: is_busy,
                        onclick: move |_| {
                            if let ConfirmAction::QuitBrowser { browser, return_to_save } = action.clone() {
                                state.write().set_confirm_quitting();
                                spawn(async move {
                                    let outcome = spawn_blocking(move || (quit_browser(browser), browser_running())).await;
                                    if let Ok((result, running)) = outcome {
                                        state.write().finish_quit_browser(browser, return_to_save, result, running);
                                    } else {
                                        state.write().finish_quit_browser(
                                            browser,
                                            return_to_save,
                                            Err("后台退出任务中断，请重试。".to_string()),
                                            BrowserRunning { chrome: true, edge: true },
                                        );
                                    }
                                });
                            } else {
                                state.write().confirm_action();
                            }
                        },
                        "{btn_label}"
                    }
                }
            }
        }
    }
}

// -- Help & Shortcuts Modal --------------------------------------------------

fn shortcut_row(keys: &[&str], label: &str) -> Element {
    let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    let label = label.to_string();
    rsx! {
        div { class: "shortcut-row",
            span { "{label}" }
            span { class: "keys",
                for k in keys { kbd { class: "k", "{k}" } }
            }
        }
    }
}

pub(super) fn modal_help(lang: Lang, mut state: Signal<AppState>) -> Element {
    let t = tr(lang);
    let left_shortcuts: Vec<Element> = vec![
        shortcut_row(&["Ctrl", "K"], t.search_aria),
        shortcut_row(&["Ctrl", "J"], t.switch_account),
        shortcut_row(&["↑", "↓"], "↑ / ↓"),
        shortcut_row(&["Shift", "↑/↓"], "Shift + ↑ / ↓"),
        shortcut_row(&["Alt", "↑/↓"], "Alt + ↑ / ↓"),
        shortcut_row(&["Space"], t.select_all),
        shortcut_row(&["Enter"], t.open_link),
        shortcut_row(&["Esc"], t.clear_search),
    ];
    let right_shortcuts: Vec<Element> = vec![
        shortcut_row(&["Ctrl", "N"], t.new_bookmark),
        shortcut_row(&["Ctrl", "Shift", "N"], t.new_folder),
        shortcut_row(&["F2"], t.inline_rename),
        shortcut_row(&["Ctrl", "C"], t.copy_url),
        shortcut_row(&["Ctrl", "Shift", "C"], t.copy_to_others),
        shortcut_row(&["Ctrl", "Shift", "M"], t.move_modal_title),
        shortcut_row(&["Delete"], t.delete),
        shortcut_row(&["Ctrl", "Z", "/", "S"], t.save_changes),
    ];
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal help", role: "dialog", aria_modal: "true", aria_label: "{t.help_shortcuts}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.help_shortcuts, t.help_sub)}
                div { class: "modal-body",
                    div { class: "help-body",
                        div { class: "help-lead",
                            {icon("shield", "sm")}
                            span { "{t.help_lead}" }
                        }
                        div { class: "help-cols",
                            div { class: "help-section",
                                h4 { "{t.help_nav}" }
                                div { class: "shortcut-list",
                                    for row in left_shortcuts { {row} }
                                }
                            }
                            div { class: "help-section",
                                h4 { "{t.help_org}" }
                                div { class: "shortcut-list",
                                    for row in right_shortcuts { {row} }
                                }
                            }
                        }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn primary", r#type: "button", autofocus: true, onclick: move |_| state.write().close_modal(), "{t.got_it}" }
                }
            }
        }
    }
}
