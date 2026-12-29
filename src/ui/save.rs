use super::*;
use markbay_core::service;

// -- Instant Live Sync Runner ------------------------------------------------

pub(super) fn run_live_sync_batch(
    mut state: Signal<AppState>,
    data_dir: std::path::PathBuf,
    requests: Vec<SyncRequest>,
) {
    if requests.is_empty() {
        return;
    }
    spawn(async move {
        let fallback_keys: Vec<(String, u64)> = requests
            .iter()
            .map(|req| (req.account_id.clone(), req.edit_seq))
            .collect();
        let result = spawn_blocking(move || {
            let outcomes = crate::live::apply_batch_blocking(&data_dir, requests);
            let any_backed_up = outcomes
                .iter()
                .any(|o| matches!(&o.result, Ok(res) if res.backed_up));
            let backups = any_backed_up.then(|| service::list_backups(&data_dir));
            (outcomes, backups)
        })
        .await;
        let mut st = state.write();
        match result {
            Ok((outcomes, backups)) => {
                if let Some(backups) = backups {
                    st.set_backups(backups);
                }
                for outcome in outcomes {
                    st.finish_live_sync(
                        &outcome.account_id,
                        outcome.edit_seq,
                        outcome.result.map(|res| (res.file, res.baseline_sha256)),
                    );
                }
            }
            Err(_) => {
                for (account_id, edit_seq) in fallback_keys {
                    st.finish_live_sync(
                        &account_id,
                        edit_seq,
                        Err("同步任务中断，请重试。".to_string()),
                    );
                }
            }
        }
    });
}

// -- Backups Modal -----------------------------------------------------------

#[expect(
    clippy::cast_precision_loss,
    reason = "Backup sizes are displayed with one decimal place; the bounded display-only conversion from bytes to f64 does not affect any calculation."
)]
fn format_bytes(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

pub(super) fn modal_backups(
    st: &AppState,
    mut state: Signal<AppState>,
    dialog: &BackupsDialog,
) -> Element {
    let t = tr(st.lang);
    let backups = &st.backups;
    let error_el: Element = match dialog.error.as_deref().or(st.backups_error.as_deref()) {
        Some(err) => rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main", "{err}" }
            }
        },
        None => rsx! {},
    };
    let list_el: Element = if backups.is_empty() {
        let note = st
            .backups_error
            .clone()
            .unwrap_or_else(|| t.backups_empty_note.to_string());
        rsx! {
            div { class: "backup-empty",
                div { class: "empty-icon", {icon("backup", "")} }
                div { class: "empty-title", "{t.backups_empty_title}" }
                div { class: "empty-text", "{note}" }
            }
        }
    } else {
        let rows: Vec<Element> = backups
            .iter()
            .map(|backup| {
                let matched = st.backup_account_match(backup);
                let id = backup.id.clone();
                let can_restore = matched.is_some_and(AccountState::editable);
                let title = backup.created_at.clone();
                let source = backup.source_path.display().to_string();
                let size = format_bytes(backup.byte_len);
                let path = backup.backup_path.display().to_string();
                let acct_badge = matched.map(|a| {
                    (
                        a.label(),
                        a.loaded.info.browser,
                        account_color(a.id()),
                        avatar_initial(&a.display_name()),
                        a.loaded
                            .info
                            .avatar
                            .as_ref()
                            .map(|avatar| avatar.data_url.clone()),
                    )
                });
                rsx! {
                    div { class: "backup-row", key: "{path}",
                        if let Some((_, _, color, initial, avatar_src)) = &acct_badge {
                            span { class: "backup-avatar", style: "background:{color}",
                                {avatar_face(avatar_src.clone(), initial)}
                            }
                        } else {
                            span { class: "backup-avatar fallback", {icon("backup", "xs")} }
                        }
                        div { class: "backup-main",
                            div { class: "backup-title",
                                if let Some((label, browser, _, _, _)) = &acct_badge {
                                    span { class: "backup-acct",
                                        {browser_icon(*browser, "xxs")}
                                        "{label}"
                                    }
                                }
                                span { class: "backup-time", "{title}" }
                                span { class: "backup-size", "{size}" }
                            }
                            div { class: "backup-meta", title: "{source}", "{source}" }
                        }
                        button {
                            class: "btn sm soft", r#type: "button",
                            disabled: !can_restore,
                            onclick: move |_| state.write().review_backup(&id),
                            "{t.restore_now}"
                        }
                    }
                }
            })
            .collect();
        rsx! {
            div { class: "backup-list",
                for row in rows { {row} }
            }
        }
    };

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal backups", role: "dialog", aria_modal: "true", aria_label: "{t.backups_restore}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.backups_restore, t.backups_sub)}
                div { class: "modal-body",
                    {error_el}
                    {list_el}
                    div { class: "modal-note",
                        {icon("info", "xs")}
                        span { "{t.backups_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().backups_reload(), "{t.refresh_list}" }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.close}" }
                }
            }
        }
    }
}
