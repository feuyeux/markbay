use super::*;
use markbay_core::service;

// -- Save Modal (with inline Quit Browser!) ----------------------------------

fn start_save(mut state: Signal<AppState>) {
    let Some(targets) = state.write().begin_save() else {
        return;
    };
    let (data_dir, live_ids, scopes) = {
        let st = state.read();
        let scopes = st
            .accounts
            .iter()
            .map(|account| (account.id().to_string(), crate::live::scope_for(account)))
            .collect::<std::collections::HashMap<_, _>>();
        (st.data_dir.clone(), st.live_connected.clone(), scopes)
    };
    spawn(async move {
        let result = spawn_blocking(move || {
            let (live_targets, disk_targets): (Vec<_>, Vec<_>) =
                targets.into_iter().partition(|target| {
                    live_ids.contains(&target.account_id) && scopes.contains_key(&target.account_id)
                });
            let mut outcomes = Vec::new();
            for target in live_targets {
                if let Some(scope) = scopes.get(&target.account_id).copied() {
                    outcomes.push(save_live_target(&target, scope, &data_dir));
                }
            }
            outcomes.extend(service::save_targets(
                &disk_targets,
                browser_running(),
                &data_dir,
            ));
            (outcomes, service::list_backups(&data_dir))
        })
        .await;
        let mut st = state.write();
        match result {
            Ok((outcomes, backups)) => {
                st.set_backups(backups);
                st.apply_save_outcomes(outcomes);
            }
            Err(_) => {
                st.modal = Some(Modal::Save(SaveDialog {
                    error: Some("保存任务中断，请检查磁盘文件和备份后再试。".into()),
                }))
            }
        }
    });
}

fn save_live_target(
    target: &service::SaveTarget,
    scope: markbay_core::live_bridge::BookmarkScope,
    data_dir: &std::path::Path,
) -> service::SaveOutcome {
    let backup_path = match markbay_core::fsutil::backup_bookmarks(
        &target.bookmarks_path,
        &data_dir.join("backups"),
    ) {
        Ok(info) => Some(info.backup_path),
        Err(err) => {
            return live_save_failure(
                target,
                format!("创建保存前备份失败，未写入浏览器：{err}"),
                None,
            )
        }
    };
    let Some(expected) = target.base_file.as_deref() else {
        return live_save_failure(
            target,
            "该账号没有可用的读取基线，无法安全实时同步；请重新扫描账号后再试。".to_string(),
            backup_path,
        );
    };
    let revision = crate::live::next_revision();
    if let Err(err) =
        crate::live::push_tree(&target.account_id, scope, revision, target.file.as_ref())
    {
        return live_save_failure(target, err, backup_path);
    }
    let applied = crate::live::wait_applied(&target.account_id, revision, Duration::from_secs(60));
    let snapshots = match applied {
        Ok(snapshots) => snapshots,
        Err(err) => return live_save_failure(target, err, backup_path),
    };
    let Some(live_roots) = snapshots.select(scope).cloned() else {
        return live_save_failure(
            target,
            "浏览器已返回同步结果，但没有对应的书签目录；请重新扫描账号。".to_string(),
            backup_path,
        );
    };
    let merged = markbay_core::live_bridge::merge_live_into_file(
        Some(expected),
        Some(&target.file),
        &live_roots,
    );
    if let Err(err) = merged.validate() {
        return live_save_failure(
            target,
            format!("浏览器已应用更改，但本地状态校验失败，请重新扫描账号：{err}"),
            backup_path,
        );
    }
    let (saved_file, new_baseline_sha256) = match markbay_core::live_bridge::wait_for_matching_file(
        &target.bookmarks_path,
        &target.file,
        Duration::from_secs(8),
    ) {
        Some((disk_file, baseline)) => (disk_file, Some(baseline)),
        None => (merged, None),
    };
    service::SaveOutcome {
        account_id: target.account_id.clone(),
        label: target.account_id.clone(),
        ok: true,
        backup_path,
        new_baseline_sha256,
        rebased: false,
        saved_file: Some(saved_file),
        via_bridge: true,
        error: None,
    }
}

fn live_save_failure(
    target: &service::SaveTarget,
    error: String,
    backup_path: Option<std::path::PathBuf>,
) -> service::SaveOutcome {
    service::SaveOutcome {
        account_id: target.account_id.clone(),
        label: target.account_id.clone(),
        ok: false,
        backup_path,
        new_baseline_sha256: None,
        rebased: false,
        saved_file: None,
        via_bridge: true,
        error: Some(error),
    }
}

pub(super) fn modal_save(
    st: &AppState,
    mut state: Signal<AppState>,
    dialog: &SaveDialog,
) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let changed = st.changed_accounts();
    let blocked = st.blocked_browsers();
    let blocked_names = blocked
        .iter()
        .map(|b| b.label())
        .collect::<Vec<_>>()
        .join(lang.and_word());
    let has_live = changed
        .iter()
        .any(|(i, _)| st.live_connected.contains(st.accounts[*i].id()));
    let can_save = !changed.is_empty() && (blocked.is_empty() || has_live);

    let row_els: Vec<Element> = changed
        .iter()
        .map(|(i, count)| {
            let account = &st.accounts[*i];
            let browser = account.loaded.info.browser;
            let live = st.live_connected.contains(account.id());
            let running = st.running.is_running(browser) && !live;
            let cls = if live {
                "save-row live"
            } else if running {
                "save-row blocked"
            } else {
                "save-row"
            };
            let name = account.display_name();
            let initial = avatar_initial(&name);
            let color = account_color(account.id());
            let avatar_src = account
                .loaded
                .info
                .avatar
                .as_ref()
                .map(|avatar| avatar.data_url.clone());
            let label = account.label();
            let acct_key = account.id().to_string();
            let email = account_email(&account.loaded.info);
            let state_cls = if running {
                "save-row-state wait"
            } else {
                "save-row-state ok"
            };
            let state_label = if live {
                t.live_saving.to_string()
            } else if running {
                lang.need_quit_browser(browser.label())
            } else {
                t.ready.to_string()
            };
            let state_icon = if live {
                "cloud"
            } else if running {
                "warning"
            } else {
                "check"
            };
            rsx! {
                div { class: "{cls}", key: "{acct_key}",
                    span { class: "save-avatar", style: "background:{color}",
                        {avatar_face(avatar_src, &initial)}
                    }
                    div { class: "save-row-main",
                        div { class: "save-row-name-line",
                            {browser_icon(browser, "xxs")}
                            span { class: "save-row-name", "{label}" }
                        }
                        if !email.is_empty() {
                            span { class: "save-row-email", "{email}" }
                        }
                    }
                    span { class: "save-row-count", "{lang.count_items(*count)}" }
                    span { class: "{state_cls}", {icon(state_icon, "xxs")} "{state_label}" }
                }
            }
        })
        .collect();

    let blocked_btns: Vec<Element> = blocked
        .iter()
        .map(|&browser| {
            let b_label = browser.label();
            let quit_text = lang.quit_browser_btn(b_label);
            rsx! {
                button {
                    class: "btn sm bp-quit-btn",
                    key: "{b_label}",
                    r#type: "button",
                    onclick: move |_| state.write().request_quit_browser(browser, true),
                    {icon("power", "xs")}
                    "{quit_text}"
                }
            }
        })
        .collect();
    let callout: Element = if !blocked.is_empty() {
        let names = blocked_names;
        rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main",
                    div {
                        strong { "{names} · {t.browser_running_hint}" }
                    }
                    div { class: "callout-action",
                        for btn in blocked_btns { {btn} }
                    }
                }
            }
        }
    } else if let Some(err) = dialog.error.as_deref() {
        let err = err.to_string();
        rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main", "{err}" }
            }
        }
    } else if has_live {
        rsx! {
            div { class: "callout ok",
                {icon("cloud", "sm")}
                div { class: "callout-main",
                    strong { "{t.live_sync}" }
                    "{t.live_connected_summary}"
                }
            }
        }
    } else {
        rsx! {
            div { class: "callout ok",
                {icon("shield", "sm")}
                div { class: "callout-main",
                    strong { "{t.save_all_ready}" }
                    "{t.save_all_ready_sub}"
                }
            }
        }
    };

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.save_changes}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.save_changes, t.save_modal_sub)}
                div { class: "modal-body",
                    div { class: "save-targets",
                        for row in row_els { {row} }
                    }
                    {callout}
                    div { class: "sync-line",
                        {icon("info", "xs")}
                        span { "{t.save_sync_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow",
                        div { class: "foot-hint",
                            {icon("backup", "xs")}
                            span { "{t.save_foot_hint}" }
                        }
                    }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button { class: "btn primary", r#type: "button", disabled: !can_save, onclick: move |_| start_save(state),
                        {icon("save", "sm")} "{t.backup_and_save}"
                    }
                }
            }
        }
    }
}

// -- Saved Results Modal -----------------------------------------------------

pub(super) fn modal_saved(
    lang: Lang,
    mut state: Signal<AppState>,
    dialog: &SavedDialog,
) -> Element {
    let t = tr(lang);
    let ok_count = dialog.outcomes.iter().filter(|o| o.ok).count();
    let fail_count = dialog.outcomes.len().saturating_sub(ok_count);
    let all_ok = dialog.all_ok && fail_count == 0 && ok_count > 0;
    let any_failed = fail_count > 0;

    let title = lang.saved_summary_title(ok_count, fail_count, all_ok);
    let sub = lang.saved_summary_sub(dialog.total_items, ok_count, all_ok);
    let icon_name = if all_ok { "check" } else { "warning" };
    let icon_cls = if all_ok {
        "success-icon"
    } else {
        "success-icon failed"
    };

    let rows: Vec<Element> = dialog
        .outcomes
        .iter()
        .map(|o| {
            let cls = if o.ok { "saved-row" } else { "saved-row failed" };
            let state_cls = if o.ok { "save-row-state ok" } else { "save-row-state wait" };
            let state_label = if o.ok { t.save_ok_badge } else { t.save_fail_badge };
            let state_icon = if o.ok { "check" } else { "warning" };
            let account_id = o.account_id.clone();
            let label = o.label.clone();
            let err_el: Element = match &o.error {
                Some(err) => rsx! { div { class: "saved-row-error", "{err}" } },
                None => rsx! {},
            };
            let backup_el: Element = match &o.backup_path {
                Some(p) => rsx! { div { class: "saved-row-backup", {icon("backup", "xxs")} code { "{p}" } } },
                None => rsx! {},
            };
            let rebased_el: Element = if o.ok && o.rebased {
                rsx! {
                    div { class: "saved-row-rebased", "{t.saved_rebased_note}" }
                }
            } else {
                rsx! {}
            };
            let live_el: Element = if o.ok && o.via_bridge {
                rsx! {
                    div { class: "saved-row-rebased",
                        {icon("cloud", "xxs")} " {t.live_saved}"
                    }
                }
            } else {
                rsx! {}
            };
            rsx! {
                div { class: "{cls}", key: "{account_id}",
                    div { class: "saved-row-top",
                        span { class: "save-row-name", "{label}" }
                        span { class: "{state_cls}", {icon(state_icon, "xxs")} "{state_label}" }
                    }
                    {err_el}
                    {rebased_el}
                    {live_el}
                    {backup_el}
                }
            }
        })
        .collect();

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.save_results}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.save_results, "")}
                div { class: "modal-body",
                    div { class: "success-wrap",
                        div { class: "{icon_cls}", {icon(icon_name, "")} }
                        div { class: "success-title", "{title}" }
                        div { class: "success-sub", "{sub}" }
                    }
                    div { class: "saved-results",
                        for row in rows { {row} }
                    }
                    if any_failed {
                        div { class: "callout warn",
                            {icon("warning", "sm")}
                            div { class: "callout-main",
                                strong { "{t.saved_fail_callout_title}" }
                                "{t.saved_fail_callout_body}"
                            }
                        }
                    }
                    if dialog.sync_saved {
                        div { class: "callout warn",
                            {icon("warning", "sm")}
                            div { class: "callout-main", "{t.external_change}" }
                        }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow",
                        div { class: "foot-hint",
                            {icon("shield", "xs")}
                            span { "{t.saved_foot_hint}" }
                        }
                    }
                    if any_failed {
                        button { class: "btn", r#type: "button",
                            onclick: move |_| { state.write().close_modal(); state.write().refresh_clicked(); },
                            "{t.rescan_accounts}"
                        }
                    }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.done}" }
                }
            }
        }
    }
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
            .enumerate()
            .map(|(i, backup)| {
                let matched = st.backup_account_match(backup);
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
                            onclick: move |_| state.write().restore_backup(i),
                            "{t.load_draft}"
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
