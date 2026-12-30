#![allow(
    clippy::allow_attributes,
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Unit tests assert fixture invariants by panicking or unwrapping; these allowances are scoped to this test module only."
)]

use super::*;
use markbay_core::live_bridge::{BookmarkScope, LiveNode, ScopeSnapshots};
use markbay_core::model::BookmarkRoots;
use serde_json::Map;

fn node(
    id: &str,
    name: &str,
    kind: &str,
    url: Option<&str>,
    children: Vec<BookmarkNode>,
) -> BookmarkNode {
    let guid = format!(
        "00000000-0000-4000-8000-{:012}",
        id.parse::<u64>().unwrap_or(0)
    );
    let mut n = if kind == "folder" {
        BookmarkNode::folder(id, guid, name, children)
    } else {
        BookmarkNode::link(id, guid, name, url.unwrap_or(""))
    };
    n.date_added = Some("13417920000000000".to_string());
    n
}

fn sample_file() -> BookmarksFile {
    let bar = node(
        "1",
        "收藏夹栏",
        "folder",
        None,
        vec![
            node(
                "2",
                "Rust",
                "folder",
                None,
                vec![
                    node(
                        "3",
                        "Rust 官网",
                        "url",
                        Some("https://www.rust-lang.org/"),
                        vec![],
                    ),
                    node(
                        "4",
                        "Rust 官网",
                        "url",
                        Some("https://www.rust-lang.org/#top"),
                        vec![],
                    ),
                ],
            ),
            node("5", "空文件夹", "folder", None, vec![]),
            node(
                "6",
                "MDN",
                "url",
                Some("https://developer.mozilla.org/"),
                vec![],
            ),
        ],
    );
    let other = node(
        "7",
        "其他收藏夹",
        "folder",
        None,
        vec![node(
            "8",
            "Rust 官网",
            "url",
            Some("https://www.rust-lang.org/"),
            vec![],
        )],
    );
    let synced = node("9", "移动设备书签", "folder", None, vec![]);
    BookmarksFile {
        version: 1,
        roots: BookmarkRoots {
            bookmark_bar: bar,
            other,
            synced,
            extra: Map::new(),
        },
        checksum: String::new(),
        checksum_sha256: None,
        sync_metadata: None,
        extra: Map::new(),
    }
}

fn loaded_accounts() -> Vec<AccountState> {
    let mk = |id: &str, browser: Browser, name: &str, file: BookmarksFile| {
        let info = AccountInfo {
            id: id.to_string(),
            browser,
            profile_dir: PathBuf::from("C:/fixture").join(id),
            profile_name: name.to_string(),
            email: Some(format!("{id}@example.test")),
            account_name: Some(name.to_string()),
            bookmarks_path: PathBuf::from("C:/fixture").join(id).join("Bookmarks"),
            has_bookmarks: true,
            signed_in: true,
            last_active: 0.0,
            avatar: None,
            browser_sync: false,
            account_bookmarks: false,
            sync_enabled: false,
        };
        AccountState::new(LoadedAccount {
            info,
            file: Some(file.into()),
            error: None,
            baseline_sha256: Some(format!("baseline-{id}")),
            read_only: false,
        })
    };
    vec![
        mk("chrome:Default", Browser::Chrome, "工作", sample_file()),
        mk("chrome:Profile 1", Browser::Chrome, "个人", sample_file()),
        mk("edge:Default", Browser::Edge, "工作", sample_file()),
    ]
}

fn state_with_accounts() -> AppState {
    let accounts = loaded_accounts();
    let live_connected: HashSet<String> = accounts.iter().map(|a| a.id().to_string()).collect();
    AppState {
        loading: false,
        accounts,
        current: "chrome:Default".to_string(),
        rail_filter: Some(Browser::Chrome),
        tab_memory: HashMap::new(),
        hide_empty_accounts: false,
        theme: Theme::Light,
        density: Density::Comfortable,
        lang: Lang::Zh,
        search: String::new(),
        selection: HashSet::new(),
        focus: None,
        last_click: None,
        renaming: None,
        modal: None,
        menu: None,
        drag: None,
        data_dir: PathBuf::from("C:/fixture/data"),
        live_connected,
        bridge_outdated: HashSet::new(),
        live_error: None,
        bridge_probes: HashMap::new(),
        active_setup_account: None,
        pending_sync: Vec::new(),
        sync_tick: 0,
        hints_epoch: 1,
        warnings: Vec::new(),
        access_denied: Vec::new(),
        warnings_dismissed: false,
        history: Vec::new(),
        future: Vec::new(),
        toast: None,
        toast_expires: None,
        toast_seq: 0,
        backups: Vec::new(),
        backups_error: None,
        search_focused: false,
        fx_tick: 0,
        fx_js: String::new(),
    }
}

#[test]
fn index_and_view_models_are_account_scoped() {
    let state = state_with_accounts();
    let (index, all) = state.current_visible().unwrap();
    assert_eq!(all.kind, ListKind::All);
    assert_eq!(all.rows.len(), 4);
    let rust = index.rows.iter().find(|r| r.id == "2").unwrap();
    assert_eq!(rust.folder_path_text(), "收藏夹栏 / Rust");
    let folder_view = ListModel::build(
        state.current_account().unwrap().staged.as_deref().unwrap(),
        &index,
        &View::Folder("2".into()),
        "",
    );
    assert_eq!(folder_view.rows.len(), 2);
    let dups = ListModel::build(
        state.current_account().unwrap().staged.as_deref().unwrap(),
        &index,
        &View::Duplicates,
        "",
    );
    assert_eq!(dups.groups.len(), 1);
    assert_eq!(dups.groups[0].rows.len(), 3);
    let empty = ListModel::build(
        state.current_account().unwrap().staged.as_deref().unwrap(),
        &index,
        &View::Empty,
        "",
    );
    assert_eq!(empty.rows.len(), 1);
    let search = ListModel::build(
        state.current_account().unwrap().staged.as_deref().unwrap(),
        &index,
        &View::All,
        "rust",
    );
    assert_eq!(search.kind, ListKind::Search);
    assert_eq!(search.rows.len(), 3);
    let hit_ids: Vec<&str> = search.rows.iter().map(|r| r.id.as_str()).collect();
    assert!(hit_ids
        .iter()
        .all(|id| ["2", "3", "4", "5", "6", "8"].contains(id)));
}

#[test]
fn edits_immediately_queue_live_sync_and_keep_views() {
    let mut state = state_with_accounts();
    state.navigate_folder("2");
    state.start_rename("4");
    state.set_rename_value("Rust 主页".into());
    state.commit_rename();
    assert_eq!(state.accounts[0].edit_seq, 1);
    assert!(state.is_syncing());
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].account_id, "chrome:Default");
    assert_eq!(queued[0].edit_seq, 1);

    state.switch_account("edge:Default");
    assert_eq!(state.current_account().unwrap().view, View::All);
    state.switch_account("chrome:Default");
    assert_eq!(
        state.current_account().unwrap().view,
        View::Folder("2".into())
    );
    let name = state
        .current_account()
        .unwrap()
        .staged
        .as_deref()
        .and_then(|f| ops::find_node(f, "4"))
        .map(|n| n.name.clone());
    assert_eq!(name.as_deref(), Some("Rust 主页"));
}

#[test]
fn edits_work_without_extension_connected() {
    let mut state = state_with_accounts();
    state.live_connected.clear();
    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.accounts[0].edit_seq, 1);
    assert_eq!(state.accounts[0].link_count(), 3);
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].account_id, "chrome:Default");
}

#[test]
fn finish_live_sync_commits_or_rolls_back_and_ignores_stale_results() {
    let mut state = state_with_accounts();
    state.selection.insert("6".to_string());
    state.delete_selected();
    let req1 = state.take_pending_sync().pop().unwrap();
    assert_eq!(req1.edit_seq, 1);

    // A second edit waits for req1 without losing the optimistic changes.
    state.start_rename("2");
    state.set_rename_value("Rust Lang".into());
    state.commit_rename();
    assert!(state.take_pending_sync().is_empty());

    state.finish_live_sync(
        "chrome:Default",
        req1.edit_seq,
        Ok(((*req1.desired).clone(), None)),
    );
    assert!(state.is_syncing());
    let req2 = state.take_pending_sync().pop().unwrap();
    assert_eq!(req2.edit_seq, 2);
    state.finish_live_sync("chrome:Default", req1.edit_seq, Ok((sample_file(), None)));
    assert_eq!(state.accounts[0].link_count(), 3);

    // If the latest sync fails, staged rolls back to the last browser-confirmed tree.
    state.finish_live_sync(
        "chrome:Default",
        req2.edit_seq,
        Err("disconnected".to_string()),
    );
    assert!(!state.is_syncing());
    assert_eq!(state.accounts[0].link_count(), 3);
    assert_eq!(state.accounts[0].staged, state.accounts[0].loaded.file);
}

#[test]
fn refused_write_cancels_dependent_edits_only_for_that_profile() {
    let mut state = state_with_accounts();
    state.selection.insert("6".into());
    state.delete_selected();
    let first = state.take_pending_sync().pop().unwrap();
    state.queue_live_sync(0, BackupPolicy::Always);
    state.queue_live_sync(1, BackupPolicy::Throttled);
    state.finish_live_sync(&first.account_id, first.edit_seq, Err("conflict".into()));
    assert_eq!(state.accounts[0].link_count(), 4);
    assert!(!state.account_syncing(&first.account_id));
    let ready = state.take_pending_sync();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].account_id, "chrome:Profile 1");
}

#[test]
fn queued_edits_keep_the_newest_tree_and_the_last_verified_baseline() {
    let mut state = state_with_accounts();
    state.selection.insert("6".into());
    state.delete_selected();
    let first = state.take_pending_sync().pop().unwrap();
    state.queue_live_sync(0, BackupPolicy::Always);
    state.start_rename("2");
    state.set_rename_value("Rust Lang".into());
    state.commit_rename();
    state.queue_live_sync(1, BackupPolicy::Throttled);
    let independent = state.take_pending_sync();
    assert_eq!(independent.len(), 1);
    assert_eq!(independent[0].account_id, "chrome:Profile 1");
    let tick = state.sync_tick;
    let mut verified = (*first.desired).clone();
    verified.sync_metadata = Some("updated".into());
    state.finish_live_sync(
        &first.account_id,
        first.edit_seq,
        Ok((verified.clone(), Some("new hash".into()))),
    );
    assert_ne!(state.sync_tick, tick);
    let next = state.take_pending_sync().pop().unwrap();
    assert_eq!(next.edit_seq, 3);
    assert_eq!(next.backup_policy, BackupPolicy::Always);
    assert_eq!(next.baseline_sha256.as_deref(), Some("new hash"));
    assert_eq!(next.base_file.as_deref(), Some(&verified));
    assert_eq!(next.desired.sync_metadata, verified.sync_metadata);
    assert_eq!(
        ops::find_node(&next.desired, "2").unwrap().name,
        "Rust Lang"
    );
    state.finish_live_sync(&next.account_id, next.edit_seq, Err("failed".into()));
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&verified));
}

#[test]
fn remote_snapshot_updates_idle_account_and_skips_syncing_account() {
    let mut state = state_with_accounts();
    let scopes = ScopeSnapshots {
        account: None,
        local: Some([
            vec![LiveNode {
                id: Some("99".to_string()),
                title: "Remote Link".to_string(),
                url: Some("https://remote.example/".to_string()),
                date_added: None,
                date_group_modified: None,
                children: None,
            }],
            vec![],
            vec![],
        ]),
    };

    // While syncing, remote snapshots are skipped so they don't fight local edits.
    state.queue_live_sync(0, BackupPolicy::Throttled);
    state.apply_remote_snapshot("chrome:Default", &scopes);
    assert_eq!(state.accounts[0].link_count(), 4);
    let req = state.take_pending_sync().pop().unwrap();
    state.apply_remote_snapshot("chrome:Default", &scopes);
    assert_eq!(state.accounts[0].link_count(), 4);

    // Once idle, remote browser edits appear immediately in MarkBay.
    state.finish_live_sync(&req.account_id, req.edit_seq, Ok((sample_file(), None)));
    state.apply_remote_snapshot("chrome:Default", &scopes);
    assert_eq!(state.accounts[0].link_count(), 1);
    assert_eq!(
        state.accounts[0]
            .staged
            .as_deref()
            .unwrap()
            .roots
            .bookmark_bar
            .children[0]
            .name,
        "Remote Link"
    );
}

#[test]
fn copy_always_replaces_targets_and_is_one_undo_step() {
    let mut state = state_with_accounts();
    state.accounts[1]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .synced
        .children
        .push(node("10", "old", "folder", None, vec![]));
    state.selection.insert("2".to_string());
    state.open_copy_dialog();
    state.copy_check_all(true);
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.confirm_action();
    assert!(state.modal.is_none());
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 2);
    assert_eq!(queued[0].account_id, "chrome:Profile 1");
    assert_eq!(queued[1].account_id, "edge:Default");
    acknowledge(&mut state, queued);
    for account in &state.accounts[1..] {
        assert!(ops::semantic_equal(
            account.staged.as_deref().unwrap(),
            &sample_file()
        ));
    }

    state.accounts[2].sync_problem = Some("paused".into());
    state.undo();
    assert!(state.pending_sync.is_empty());
    assert_eq!(state.accounts[1].link_count(), 4);
    assert!(state.future.is_empty());
    state.accounts[2].sync_problem = None;
    state.undo();
    let undo_queued = state.take_pending_sync();
    assert_eq!(undo_queued.len(), 2);
    acknowledge(&mut state, undo_queued);
    assert_eq!(state.accounts[1].link_count(), 3);
    state.redo();
    let redo_queued = state.take_pending_sync();
    assert_eq!(redo_queued.len(), 2);
    assert_eq!(state.accounts[1].link_count(), 4);
}

fn acknowledge(state: &mut AppState, requests: Vec<SyncRequest>) {
    for req in requests {
        state.finish_live_sync(
            &req.account_id,
            req.edit_seq,
            Ok((Arc::unwrap_or_clone(req.desired), None)),
        );
    }
}

#[test]
fn delete_move_and_undo_restore_trees() {
    let mut state = state_with_accounts();
    state.selection.insert("6".to_string());
    state.delete_selected();
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    acknowledge(&mut state, queued);
    assert_eq!(
        state
            .current_account()
            .unwrap()
            .staged
            .as_deref()
            .unwrap()
            .link_count(),
        3
    );
    state.undo();
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    acknowledge(&mut state, queued);
    assert_eq!(
        state
            .current_account()
            .unwrap()
            .staged
            .as_deref()
            .unwrap()
            .link_count(),
        4
    );
    state.selection.insert("3".to_string());
    state.selection.insert("4".to_string());
    assert!(state.perform_move(&["3".to_string(), "4".to_string()], "5"));
    let file = state.current_account().unwrap().staged.as_deref().unwrap();
    let empty_folder = ops::find_folder(file, "5").unwrap();
    assert_eq!(empty_folder.children.len(), 2);
    assert_eq!(state.take_pending_sync().len(), 1);
    state.undo();
    let file = state.current_account().unwrap().staged.as_deref().unwrap();
    assert!(ops::find_folder(file, "5").unwrap().children.is_empty());
}

#[test]
fn reorder_and_nudge_update_folder_order_and_undo() {
    let mut state = state_with_accounts();
    state.navigate_folder("1");
    assert!(state.perform_reorder(&["6".to_string()], "2", false));
    let ids: Vec<String> = state
        .visible_rows()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec!["6", "2", "5"]);
    assert!(state.nudge_focused(1));
    let ids: Vec<String> = state
        .visible_rows()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec!["2", "6", "5"]);
    state.undo();
    state.undo();
    let ids: Vec<String> = state
        .visible_rows()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec!["2", "5", "6"]);
}

#[test]
fn smart_duplicate_select_and_highlight_work() {
    let mut state = state_with_accounts();
    state.navigate_smart(View::Duplicates);
    state.select_duplicate_extras();
    assert_eq!(state.selection.len(), 2);
    assert!(!state.selection.contains("3"));
    assert!(state.selection.contains("4"));
    assert!(state.selection.contains("8"));

    let segs = highlight_segments("Rust 官方文档", "rust 文档");
    assert_eq!(
        segs,
        vec![
            ("Rust".to_string(), true),
            (" 官方".to_string(), false),
            ("文档".to_string(), true),
        ]
    );

    assert_eq!(site_badge("https://github.com/rust-lang/rust").label, "GH");
    assert_eq!(site_badge("https://css-tricks.com/snippets").label, "CS");
    assert_eq!(
        site_badge("https://developer.mozilla.org/zh-CN/").label,
        "MD"
    );
}

#[test]
fn cloud_copy_waits_for_the_selected_profile_and_rechecks_at_confirmation() {
    let mut state = state_with_accounts();
    let id = "chrome:Profile 1";
    state.accounts[1].loaded.info.account_bookmarks = true;
    state.accounts[1]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.live_connected.remove(id);
    state.open_copy_dialog();
    state.copy_toggle_target(id);
    state.copy_set_filter("Edge".into());
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Copy(_))));
    assert!(!state.is_syncing());

    state.live_connected.insert(id.into());
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.live_connected.remove(id);
    state.confirm_action();
    assert!(matches!(state.modal, Some(Modal::Copy(_))));
    assert_eq!(state.accounts[1].link_count(), 3);
    assert!(state.history.is_empty());
    assert!(!state.is_syncing());

    state.live_connected.insert(id.into());
    state.confirm_copy();
    state.confirm_action();
    let request = state.take_pending_sync().pop().unwrap();
    assert!(request.requires_live);
    assert_eq!(request.scope, BookmarkScope::Account);
    assert_eq!(request.desired.link_count(), 4);
}

#[test]
fn cloud_sync_modal_opens_from_the_menu_state_and_closes() {
    let mut state = state_with_accounts();
    state.accounts[0].loaded.info.sync_enabled = true;
    state.open_sync_modal();
    assert!(matches!(state.modal, Some(Modal::Sync)));
    assert!(state.menu.is_none());
    state.close_modal();
    assert!(state.modal.is_none());
}

#[test]
fn full_replacement_reviews_all_targets_and_immediately_syncs_with_backup() {
    let mut state = state_with_accounts();
    state.accounts[1]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .synced
        .children
        .push(node("10", "old", "folder", None, vec![]));
    let previous = [
        state.accounts[1].staged.clone(),
        state.accounts[2].staged.clone(),
    ];
    state.selection.insert("6".into());
    state.search = "MDN".into();
    state.open_copy_dialog();
    state.copy_check_all(true);
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    let views = state.copy_views(dialog);
    assert_eq!((views[0].removed, views[0].added), (5, 6));
    assert_eq!((views[1].removed, views[1].added), (7, 6));
    state.copy_set_filter("Chrome".into());
    state.confirm_copy();
    let Some(Modal::Confirm(review)) = &state.modal else {
        panic!()
    };
    assert!(review.body.contains("Edge"));
    assert!(review.body.contains("Chrome · 个人"));
    assert!(state.pending_sync.is_empty());
    state.confirm_action();
    assert!(state.modal.is_none());
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 2);
    assert!(queued
        .iter()
        .all(|r| r.backup_policy == BackupPolicy::Always));
    for account in &state.accounts[1..] {
        assert!(ops::semantic_equal(
            account.staged.as_deref().unwrap(),
            &sample_file()
        ));
    }
    state.undo();
    for (target, old) in state.accounts[1..].iter().zip(previous) {
        assert_eq!(target.staged, old);
    }
}

#[test]
fn empty_edge_source_warns_before_clearing_and_skips_read_only_accounts() {
    let mut state = state_with_accounts();
    state.switch_account("edge:Default");
    state.accounts[1].loaded.read_only = true;
    for root in state.accounts[2].draft_mut().unwrap().roots.in_order_mut() {
        root.children.clear();
    }
    for cancel in [true, false] {
        state.open_copy_dialog();
        state.copy_check_all(true);
        let Some(Modal::Copy(dialog)) = &state.modal else {
            panic!()
        };
        assert_eq!(dialog.targets.len(), 1);
        state.confirm_copy();
        let Some(Modal::Confirm(review)) = &state.modal else {
            panic!()
        };
        assert!(review
            .body
            .contains(crate::i18n::tr(state.lang).copy_empty_warning));
        if cancel {
            state.close_modal();
            assert!(state.pending_sync.is_empty());
        } else {
            state.confirm_action();
        }
    }
    assert_eq!(state.accounts[0].staged.as_deref().unwrap().node_count(), 3);
    assert_eq!(state.accounts[1].staged.as_deref(), Some(&sample_file()));
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].account_id, "chrome:Default");
    state.undo();
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&sample_file()));
}

#[test]
fn chrome_to_edge_shortcut_only_replaces_checked_edge_profiles() {
    let mut state = state_with_accounts();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.open_cross_browser_copy();
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    assert_eq!(dialog.browser_filter, Some(Browser::Edge));
    assert_eq!(dialog.target_count(None), 2);
    assert_eq!(dialog.target_count(Some(Browser::Edge)), 1);
    assert!(dialog.targets.iter().all(|target| !target.checked));
    state.copy_check_all(true);
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.confirm_action();
    assert!(state.modal.is_none());
    assert!(ops::semantic_equal(
        state.accounts[2].staged.as_deref().unwrap(),
        &sample_file()
    ));
    let queued = state.take_pending_sync();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].account_id, "edge:Default");
}

fn reviewing_backup() -> (AppState, BackupInfo) {
    let mut state = state_with_accounts();
    let backup = BackupInfo {
        id: "selected".into(),
        source_path: state.accounts[0].loaded.info.bookmarks_path.clone(),
        backup_path: "selected/Bookmarks".into(),
        manifest_path: "selected/manifest.json".into(),
        created_at: "2026-01-02T03:04:05Z".into(),
        byte_len: 100,
    };
    state.backups.push(backup.clone());
    state.review_backup(&backup.id);
    (state, backup)
}

#[test]
fn restore_requires_fresh_confirmation_after_remote_change() {
    let (mut state, _) = reviewing_backup();
    state.apply_remote_snapshot("chrome:Default", &with_extra_link(&sample_file()));
    state.confirm_action();
    let Some(Modal::Backups(dialog)) = state.modal else {
        panic!("expected backup list")
    };
    assert!(dialog.error.unwrap().contains("书签已变化"));
    assert!(state.pending_sync.is_empty());
    assert_eq!(state.accounts[0].link_count(), 5);
}

#[test]
fn restore_review_pins_the_selected_backup_and_cancel_leaves_bookmarks_alone() {
    let (mut state, backup) = reviewing_backup();
    state.backups.clear();
    let Some(Modal::Confirm(review)) = &state.modal else {
        panic!("restore must require confirmation");
    };
    assert!(review.body.contains(&state.accounts[0].label()));
    assert!(review.body.contains(&backup.created_at));
    assert!(
        matches!(&review.action, ConfirmAction::RestoreBackup {backup: selected, ..} if **selected == backup)
    );
    state.close_modal();
    assert!(!state.is_syncing());
    assert!(state.history.is_empty());
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&sample_file()));
}

#[test]
fn from_snapshot_ignores_problematic_accounts() {
    let mut accounts = loaded_accounts();
    let healthy = accounts.remove(0).loaded;
    let mut missing_file = accounts.remove(0).loaded;
    missing_file.file = None;
    missing_file.read_only = true;
    let mut broken = accounts.remove(0).loaded;
    broken.error = Some("corrupt bookmarks".to_string());
    broken.read_only = true;

    let snapshot = WorkspaceSnapshot {
        accounts: vec![missing_file, broken, healthy],
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: Vec::new(),
    };
    let state = AppState::from_snapshot(snapshot);
    assert_eq!(state.accounts.len(), 1);
    assert_eq!(state.accounts[0].id(), "chrome:Default");
    assert_eq!(state.current, "chrome:Default");
}

fn with_extra_link(file: &BookmarksFile) -> ScopeSnapshots {
    let mut remote = file.clone();
    remote.roots.other.children.push(node(
        "99",
        "Remote link",
        "url",
        Some("https://extra.example/"),
        vec![],
    ));
    ScopeSnapshots {
        account: None,
        local: Some(markbay_core::live_bridge::file_to_live_roots(&remote)),
    }
}

#[test]
fn regression_undo_preserves_external_addition() {
    let mut state = state_with_accounts();
    state.delete_ids(&["6".into()]);
    let req = state.take_pending_sync();
    acknowledge(&mut state, req);
    let remote = with_extra_link(state.accounts[0].staged.as_ref().unwrap());
    state.apply_remote_snapshot("chrome:Default", &remote);
    assert!(ops::find_node(state.accounts[0].staged.as_ref().unwrap(), "99").is_some());
    state.undo();
    assert!(
        state
            .take_pending_sync()
            .iter()
            .all(|req| ops::find_node(&req.desired, "99").is_some()),
        "Undo queued deletion of browser link 99"
    );
}

#[test]
fn regression_undo_after_rollback() {
    let mut state = state_with_accounts();
    state.delete_ids(&["6".into()]);
    let req = state.take_pending_sync().pop().unwrap();
    state.delete_ids(&["3".into()]);
    state.finish_live_sync(&req.account_id, req.edit_seq, Err("save rejected".into()));
    assert_eq!(state.accounts[0].link_count(), 4);
    state.undo();
    assert_eq!(
        state.accounts[0].link_count(),
        4,
        "undo re-applied rejected delete"
    );
}

#[test]
fn regression_copy_only_to_reviewed_targets() {
    let mut state = state_with_accounts();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.open_copy_dialog();
    state.copy_check_all(true);
    state.confirm_copy();
    let Some(Modal::Confirm(review)) = &state.modal else {
        panic!()
    };
    assert!(review.body.contains("edge:Default@example.test"));
    assert!(!review.body.contains("chrome:Profile 1@example.test"));
    // The initially identical target changes while confirmation is open.
    let remote = with_extra_link(&sample_file());
    state.apply_remote_snapshot("chrome:Profile 1", &remote);
    assert_eq!(state.accounts[1].link_count(), 5);
    state.confirm_action();
    let targets: Vec<_> = state
        .take_pending_sync()
        .into_iter()
        .map(|r| r.account_id)
        .collect();
    assert!(
        !targets.contains(&"chrome:Profile 1".to_string()),
        "unreviewed overwrite: {targets:?}"
    );
}

#[test]
fn regression_new_folder_can_be_renamed_after_ack() {
    let mut state = state_with_accounts();
    state.create_new_folder_in("1");
    let req = state.take_pending_sync().pop().unwrap();
    // The browser may assign a different ID when it creates the folder.
    let mut readback = (*req.desired).clone();
    readback.roots.bookmark_bar.children.last_mut().unwrap().id = "42".into();
    state.finish_live_sync(&req.account_id, req.edit_seq, Ok((readback, None)));
    state.set_rename_value("New name".into());
    state.commit_rename();
    assert_eq!(
        ops::find_node(state.accounts[0].staged.as_ref().unwrap(), "42")
            .unwrap()
            .name,
        "New name"
    );
}

#[test]
fn rescan_preserves_live_ack_until_browser_flushes() {
    let mut state = state_with_accounts();
    let snapshot = WorkspaceSnapshot {
        accounts: state.accounts.iter().map(|a| a.loaded.clone()).collect(),
        running: Default::default(),
        data_dir: "C:/fixture/data".into(),
        warnings: Vec::new(),
        access_denied: Vec::new(),
    };
    state.delete_ids(&["6".into()]);
    let requests = state.take_pending_sync();
    acknowledge(&mut state, requests);
    state.reload_snapshot(snapshot);
    assert_eq!(state.accounts[0].link_count(), 3);
    assert!(ops::find_node(state.accounts[0].loaded.file.as_ref().unwrap(), "6").is_none());
}

#[test]
fn invalid_snapshot_blocks_only_affected_account_until_valid_readback() {
    let mut state = state_with_accounts();
    let mut invalid = with_extra_link(&sample_file());
    invalid.local.as_mut().unwrap()[1].last_mut().unwrap().url = Some("bad".into());
    state.apply_remote_snapshot("chrome:Default", &invalid);
    assert!(!state.accounts[0].editable());
    assert!(state.accounts[1].editable());
    state.delete_ids(&["6".into()]);
    assert!(state.take_pending_sync().is_empty());
    state.apply_remote_snapshot("chrome:Default", &with_extra_link(&sample_file()));
    assert!(state.accounts[0].editable());
    assert_eq!(state.accounts[0].link_count(), 5);
}

#[test]
fn reviewed_target_change_requires_a_new_confirmation() {
    let mut state = state_with_accounts();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.open_copy_dialog();
    state.copy_check_all(true);
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.apply_remote_snapshot("edge:Default", &with_extra_link(&sample_file()));
    state.confirm_action();
    assert!(!state.is_syncing());
    assert_eq!(state.accounts[2].link_count(), 5);
}

#[test]
fn history_invalidation_keeps_other_batch_members() {
    let mut state = state_with_accounts();
    for account in &mut state.accounts[1..] {
        account.draft_mut().unwrap().roots.other.children.clear();
    }
    state.open_copy_dialog();
    state.copy_check_all(true);
    state.confirm_copy();
    state.confirm_action();
    let requests = state.take_pending_sync();
    acknowledge(&mut state, requests);
    state.apply_remote_snapshot("edge:Default", &with_extra_link(&sample_file()));
    state.undo();
    let undo = state.take_pending_sync();
    assert_eq!(undo.len(), 1);
    assert_eq!(undo[0].account_id, "chrome:Profile 1");
    assert_eq!(state.accounts[2].link_count(), 5);
}

#[test]
fn missing_drop_target_leaves_folder_unchanged() {
    let mut state = state_with_accounts();
    state.navigate_folder("1");
    assert!(!state.perform_reorder(&["2".into()], "missing", false));
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&sample_file()));
    assert!(state.history.is_empty());
    assert!(state.pending_sync.is_empty());
}

#[test]
fn remote_change_cancels_stale_inline_rename() {
    let mut state = state_with_accounts();
    state.selection.insert("6".into());
    state.start_rename("6");
    state.set_rename_value("stale".into());
    state.apply_remote_snapshot("chrome:Default", &with_extra_link(&sample_file()));
    state.commit_rename();
    assert!(state.pending_sync.is_empty());
    assert!(state.selection.is_empty());
}

#[test]
fn paused_target_blocks_the_entire_reviewed_replacement() {
    let mut state = state_with_accounts();
    for account in &mut state.accounts[1..] {
        account.draft_mut().unwrap().roots.other.children.clear();
    }
    state.open_copy_dialog();
    state.copy_check_all(true);
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.accounts[2].sync_problem = Some("paused".into());
    state.confirm_action();
    assert!(state.history.is_empty());
    assert!(!state.is_syncing());
    assert_eq!(state.accounts[1].link_count(), 3);
    assert_eq!(state.accounts[2].link_count(), 3);
}

#[test]
fn bridge_setup_helpers_classify_installed_offline_and_next_targets() {
    use markbay_core::bridge_setup::{ProfileBridgeProbe, ProfileExtensionState};

    let mut state = state_with_accounts();
    state.live_connected.clear();
    state.accounts[0].loaded.info.sync_enabled = true;
    state.accounts[1].loaded.info.sync_enabled = true;
    state.accounts[2].loaded.info.sync_enabled = true;

    state.bridge_probes.insert(
        "chrome:Default".into(),
        ProfileBridgeProbe {
            extension: ProfileExtensionState::Installed,
            developer_mode: true,
        },
    );
    state.bridge_probes.insert(
        "chrome:Profile 1".into(),
        ProfileBridgeProbe {
            extension: ProfileExtensionState::NotInstalled,
            developer_mode: false,
        },
    );
    state.bridge_probes.insert(
        "edge:Default".into(),
        ProfileBridgeProbe {
            extension: ProfileExtensionState::Disabled,
            developer_mode: true,
        },
    );

    let installed = state.installed_offline_accounts();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].id(), "chrome:Default");

    // Outdated extensions need an explicit reload, not a wake-profile toast.
    state.bridge_outdated.insert("chrome:Default".into());
    assert!(state.installed_offline_accounts().is_empty());
    state.bridge_outdated.clear();

    let next = state.next_setup_account("chrome:Default").unwrap();
    assert_eq!(next.id(), "chrome:Profile 1");
    let next_after = state.next_setup_account("chrome:Profile 1").unwrap();
    assert_eq!(next_after.id(), "edge:Default");

    // Failed live sync on an offline cloud account attaches a one-click setup action to the toast.
    state.delete_ids(&["6".into()]);
    let req = state.take_pending_sync().pop().unwrap();
    state.finish_live_sync(&req.account_id, req.edit_seq, Err("offline".into()));
    assert_eq!(
        state.toast.as_ref().and_then(|t| t.action.as_ref()),
        Some(&ToastAction::SetupAccount("chrome:Default".into()))
    );
}

#[test]
fn selection_copy_and_drag_to_account_merge_safely_with_undo() {
    let mut state = state_with_accounts();
    // Give target account a unique existing bookmark that must be preserved.
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .bookmark_bar
        .children
        .clear();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .bookmark_bar
        .children
        .push(node(
            "77",
            "Edge Only",
            "url",
            Some("https://edge-only.example/"),
            vec![],
        ));
    let before_links = state.accounts[2].link_count();

    // Drag bookmark "3" ("Rust Docs") from chrome:Default directly onto edge:Default.
    state.begin_drag("3");
    assert!(state.drag_over_account("edge:Default"));
    assert!(state.drop_on_account("edge:Default"));
    assert_eq!(state.accounts[2].link_count(), before_links + 1);
    assert!(ops::find_node(state.accounts[2].staged.as_ref().unwrap(), "77").is_some());

    // Dropping the same bookmark again skips duplicate URL cleanly.
    state.begin_drag("3");
    assert!(!state.drop_on_account("edge:Default"));
    assert_eq!(state.accounts[2].link_count(), before_links + 1);

    // Undo restores edge:Default cleanly.
    state.undo();
    assert_eq!(state.accounts[2].link_count(), before_links);

    // Context-aware selection copy defaults to Merge mode without destructive confirm modal.
    state.selection.insert("3".into());
    state.open_copy_selected();
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!("expected Copy modal")
    };
    assert_eq!(dialog.scope, CopyScope::Selection);
    assert_eq!(dialog.mode, CopyMode::Merge);
    state.copy_toggle_target("edge:Default");
    state.confirm_copy();
    assert!(state.modal.is_none());
    assert_eq!(state.accounts[2].link_count(), before_links + 1);
}

#[test]
fn one_click_cleanup_and_edit_bookmark_folder_move_work_and_undo() {
    let mut state = state_with_accounts();
    // Duplicate cleanup keeps 1st copy and removes extras (3 Rust copies -> 1, plus MDN = 2).
    state.navigate_smart(View::Duplicates);
    state.cleanup_duplicate_extras();
    assert_eq!(state.accounts[0].link_count(), 2);
    state.undo();
    assert_eq!(state.accounts[0].link_count(), 4);

    // Empty folder cleanup removes the empty folder ("5") in 1 click.
    state.navigate_smart(View::Empty);
    state.cleanup_empty_folders();
    assert!(ops::find_node(state.accounts[0].staged.as_ref().unwrap(), "5").is_none());
    state.undo();
    assert!(ops::find_node(state.accounts[0].staged.as_ref().unwrap(), "5").is_some());

    // Edit bookmark can change title, URL, and folder in one atomic step.
    state.open_edit_bookmark("3");
    if let Some(Modal::EditBookmark(dialog)) = state.modal.as_mut() {
        dialog.title = "Rust Book".into();
        dialog.url = "https://doc.rust-lang.org/book/".into();
        dialog.folder_id = "7".into();
    }
    state.submit_edit_bookmark();
    let file = state.accounts[0].staged.as_ref().unwrap();
    let moved = file
        .roots
        .other
        .children
        .iter()
        .find(|n| n.id == "3")
        .expect("bookmark moved into Other bookmarks");
    assert_eq!(moved.name, "Rust Book");
    assert_eq!(
        moved.url.as_deref(),
        Some("https://doc.rust-lang.org/book/")
    );
}

#[test]
fn async_startup_load_and_access_recovery_preserve_preferences() {
    let mut state = AppState::initial_loading();
    assert!(state.loading);
    assert!(state.accounts.is_empty());
    assert_eq!(state.hints_epoch, 0);

    state.set_theme(Theme::Dark);
    state.set_density(Density::Compact);
    state.set_lang_silent(Lang::En);

    // First scan hits OS permission denial on Chrome & Edge.
    state.apply_loaded_snapshot(WorkspaceSnapshot {
        accounts: Vec::new(),
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: vec![Browser::Chrome, Browser::Edge],
    });
    assert!(!state.loading);
    assert_eq!(state.access_denied, vec![Browser::Chrome, Browser::Edge]);
    assert_eq!(state.theme, Theme::Dark);
    assert_eq!(state.density, Density::Compact);
    assert_eq!(state.lang, Lang::En);
    assert_eq!(state.hints_epoch, 1);
    assert!(state.toast.is_none());

    // Once permission is granted, background poll delivers loaded accounts.
    let loaded = loaded_accounts()
        .into_iter()
        .map(|account| account.loaded)
        .collect();
    state.apply_loaded_snapshot(WorkspaceSnapshot {
        accounts: loaded,
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: Vec::new(),
    });
    assert!(!state.loading);
    assert!(state.access_denied.is_empty());
    assert_eq!(state.accounts.len(), 3);
    assert_eq!(state.theme, Theme::Dark);
    assert_eq!(state.density, Density::Compact);
    assert_eq!(state.lang, Lang::En);
    assert_eq!(state.hints_epoch, 2);
    assert!(state
        .toast
        .as_ref()
        .is_some_and(|toast| toast.kind == ToastKind::Success));
}

#[test]
fn access_recovery_keeps_ui_state_until_permissions_change() {
    let mut state = AppState::initial_loading();
    state.set_theme(Theme::Dark);
    let denied = || WorkspaceSnapshot {
        accounts: Vec::new(),
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: vec![Browser::Chrome, Browser::Edge],
    };
    state.apply_loaded_snapshot(denied());

    let chrome_loaded: Vec<_> = loaded_accounts()
        .into_iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .map(|a| a.loaded)
        .collect();
    let partial = || WorkspaceSnapshot {
        accounts: chrome_loaded.clone(),
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: vec![Browser::Edge],
    };
    assert!(state.should_apply_access_recovery(&partial()));
    state.apply_loaded_snapshot(partial());
    assert_eq!(state.accounts.len(), 2);
    assert_eq!(state.access_denied, vec![Browser::Edge]);

    state.search = "rust".into();
    state.selection.insert("3".into());
    state.current = "chrome:Profile 1".into();
    state.rail_filter = Some(Browser::Chrome);
    state
        .tab_memory
        .insert(Browser::Chrome, "chrome:Profile 1".into());
    state.open_sync_modal();
    state.active_setup_account = Some("chrome:Profile 1".into());
    state.history.push(HistEntry {
        snapshots: Vec::new(),
    });
    state.future.push(HistEntry {
        snapshots: Vec::new(),
    });

    // Repeated scans while Edge is still denied must not touch UI state.
    assert!(!state.should_apply_access_recovery(&partial()));

    let all_loaded: Vec<_> = loaded_accounts().into_iter().map(|a| a.loaded).collect();
    let granted = WorkspaceSnapshot {
        accounts: all_loaded,
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: Vec::new(),
    };
    assert!(state.should_apply_access_recovery(&granted));
    state.apply_loaded_snapshot(granted);
    assert_eq!(state.accounts.len(), 3);
    assert_eq!(state.theme, Theme::Dark);
    assert_eq!(state.search, "rust");
    assert_eq!(state.current, "chrome:Profile 1");
    assert_eq!(state.rail_filter, Some(Browser::Chrome));
    assert!(state.selection.contains("3"));
    assert!(matches!(state.modal, Some(Modal::Sync)));
    assert_eq!(
        state.active_setup_account.as_deref(),
        Some("chrome:Profile 1")
    );
    assert_eq!(state.history.len(), 1);
    assert_eq!(state.future.len(), 1);
    assert_eq!(
        state.tab_memory.get(&Browser::Chrome).map(String::as_str),
        Some("chrome:Profile 1")
    );
}

#[test]
fn access_recovery_preserves_pending_live_sync_and_staged_tree() {
    let mut state = AppState::initial_loading();
    state.apply_loaded_snapshot(WorkspaceSnapshot {
        accounts: Vec::new(),
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: vec![Browser::Chrome, Browser::Edge],
    });
    let chrome_loaded: Vec<_> = loaded_accounts()
        .into_iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .map(|a| a.loaded)
        .collect();
    state.apply_loaded_snapshot(WorkspaceSnapshot {
        accounts: chrome_loaded,
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: vec![Browser::Edge],
    });

    state.accounts[0].loaded.info.sync_enabled = true;
    state.live_connected.insert("chrome:Default".into());
    state.selection.insert("6".into());
    state.delete_selected();
    assert_eq!(state.pending_sync.len(), 1);
    assert!(ops::find_node(state.accounts[0].staged.as_deref().unwrap(), "6").is_none());

    let granted = WorkspaceSnapshot {
        accounts: loaded_accounts().into_iter().map(|a| a.loaded).collect(),
        running: markbay_core::guard::BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        warnings: Vec::new(),
        access_denied: Vec::new(),
    };
    state.apply_loaded_snapshot(granted);

    assert_eq!(state.accounts.len(), 3);
    assert_eq!(state.pending_sync.len(), 1);
    assert_eq!(state.pending_sync[0].account_id, "chrome:Default");
    assert!(ops::find_node(state.accounts[0].staged.as_deref().unwrap(), "6").is_none());
}
