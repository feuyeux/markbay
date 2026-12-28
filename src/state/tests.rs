#![allow(
    clippy::allow_attributes,
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Unit tests assert fixture invariants by panicking or unwrapping; these allowances are scoped to this test module only."
)]

use super::*;
use markbay_core::live_bridge::{LiveNode, ScopeSnapshots};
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
        accounts,
        current: "chrome:Default".to_string(),
        rail_filter: Browser::Chrome,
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
        live_error: None,
        pending_sync: Vec::new(),
        sync_tick: 0,
        hints_epoch: 1,
        warnings: Vec::new(),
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
    assert!(state.accounts[0].syncing);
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

    // A second edit supersedes req1; req1's completion must be ignored.
    state.start_rename("2");
    state.set_rename_value("Rust Lang".into());
    state.commit_rename();
    let req2 = state.take_pending_sync().pop().unwrap();
    assert_eq!(req2.edit_seq, 2);

    state.finish_live_sync(
        "chrome:Default",
        req1.edit_seq,
        Err("stale error".to_string()),
    );
    assert!(state.accounts[0].syncing);
    assert_eq!(state.accounts[0].link_count(), 3);

    // If the latest sync fails, staged rolls back to the last browser-confirmed tree.
    state.finish_live_sync(
        "chrome:Default",
        req2.edit_seq,
        Err("disconnected".to_string()),
    );
    assert!(!state.accounts[0].syncing);
    assert_eq!(state.accounts[0].link_count(), 4);
    assert_eq!(state.accounts[0].staged, state.accounts[0].loaded.file);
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
    state.accounts[0].syncing = true;
    state.apply_remote_snapshot("chrome:Default", &scopes);
    assert_eq!(state.accounts[0].link_count(), 4);

    // Once idle, remote browser edits appear immediately in MarkBay.
    state.accounts[0].syncing = false;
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
    for account in &state.accounts[1..] {
        assert!(ops::semantic_equal(
            account.staged.as_deref().unwrap(),
            &sample_file()
        ));
    }

    state.undo();
    let undo_queued = state.take_pending_sync();
    assert_eq!(undo_queued.len(), 2);
    assert_eq!(state.accounts[1].link_count(), 3);
    state.redo();
    let redo_queued = state.take_pending_sync();
    assert_eq!(redo_queued.len(), 2);
    assert_eq!(state.accounts[1].link_count(), 4);
}

#[test]
fn delete_move_and_undo_restore_trees() {
    let mut state = state_with_accounts();
    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.take_pending_sync().len(), 1);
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
    assert_eq!(state.take_pending_sync().len(), 1);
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
    state.open_account_copy();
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
        state.open_account_copy();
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
    };
    let state = AppState::from_snapshot(snapshot);
    assert_eq!(state.accounts.len(), 1);
    assert_eq!(state.accounts[0].id(), "chrome:Default");
    assert_eq!(state.current, "chrome:Default");
}
