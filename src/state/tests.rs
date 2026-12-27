#![allow(
    clippy::allow_attributes,
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Unit tests assert fixture invariants by panicking or unwrapping; these allowances are scoped to this test module only."
)]

use super::*;
use markbay_core::model::BookmarkRoots;
use serde_json::Map;

fn node(
    id: &str,
    name: &str,
    kind: &str,
    url: Option<&str>,
    children: Vec<BookmarkNode>,
) -> BookmarkNode {
    let mut n = if kind == "folder" {
        BookmarkNode::folder(id, format!("guid-{id}"), name, children)
    } else {
        BookmarkNode::link(id, format!("guid-{id}"), name, url.unwrap_or(""))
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
        running: BrowserRunning::default(),
        data_dir: PathBuf::from("C:/fixture/data"),
        live_connected: HashSet::new(),
        live_error: None,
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
fn switching_accounts_keeps_edits_and_views() {
    let mut state = state_with_accounts();
    state.navigate_folder("2");
    state.start_rename("4");
    state.set_rename_value("Rust 主页".into());
    state.commit_rename();
    assert_eq!(state.current_account().unwrap().dirty, 1);
    state.switch_account("edge:Default");
    assert_eq!(state.current_account().unwrap().dirty, 0);
    assert_eq!(state.current_account().unwrap().view, View::All);
    assert_eq!(state.dirty_total(), 1);
    state.switch_account("chrome:Default");
    assert_eq!(
        state.current_account().unwrap().view,
        View::Folder("2".into())
    );
    assert_eq!(state.current_account().unwrap().dirty, 1);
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
fn copy_to_multiple_targets_is_one_undo_step() {
    let mut state = state_with_accounts();
    state.selection.insert("2".to_string());
    state.open_copy_dialog();
    state.copy_set_mode(CopyMode::Folder);
    state.copy_check_all(true);
    let views = match &state.modal {
        Some(Modal::Copy(dialog)) => state.copy_views(dialog),
        _ => panic!("copy dialog should be open"),
    };
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].added, 1);
    assert_eq!(views[0].skipped, 2);
    state.confirm_copy();
    assert!(state.modal.is_none());
    assert_eq!(state.dirty_total(), 2);
    let target_dirty: Vec<usize> = state.accounts.iter().map(|a| a.dirty).collect();
    assert_eq!(target_dirty, vec![0, 1, 1]);
    state.undo();
    assert_eq!(state.dirty_total(), 0);
    state.redo();
    assert_eq!(state.dirty_total(), 2);
    state.undo();
    assert_eq!(state.dirty_total(), 0);
}

#[test]
fn delete_move_and_undo_restore_trees() {
    let mut state = state_with_accounts();
    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.current_account().unwrap().dirty, 1);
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
    assert_eq!(state.current_account().unwrap().dirty, 2);
    state.undo();
    let file = state.current_account().unwrap().staged.as_deref().unwrap();
    assert!(ops::find_folder(file, "5").unwrap().children.is_empty());
}

#[test]
fn reorder_and_nudge_update_folder_order_and_undo() {
    let mut state = state_with_accounts();
    state.navigate_folder("1");
    // Children of bookmark_bar are ["2" (Rust), "5" (空文件夹), "6" (MDN)].
    assert!(state.perform_reorder(&["6".to_string()], "2", false));
    let ids: Vec<String> = state
        .visible_rows()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec!["6", "2", "5"]);
    // Nudge focused ("6" at index 0) down by 1 -> ["2", "6", "5"].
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
    // Group has 3 rows ("3", "4", "8"); keeps 1st ("3"), selects 2 extras ("4", "8").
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
fn account_switcher_and_discard_work() {
    let mut state = state_with_accounts();
    state.open_account_switcher();
    state.switcher_set_query("edge".into());
    state.switcher_confirm();
    assert_eq!(state.current, "edge:Default");

    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.current_account().unwrap().dirty, 1);
    state.discard_account_now("edge:Default");
    assert_eq!(state.current_account().unwrap().dirty, 0);
    assert_eq!(state.current_account().unwrap().link_count(), 4);
    // Discard is itself undoable!
    state.undo();
    assert_eq!(state.current_account().unwrap().dirty, 1);
}

#[test]
fn rebased_save_outcome_updates_loaded_and_staged_file() {
    let mut state = state_with_accounts();
    let target_id = state.accounts[0].id().to_string();
    state.accounts[0].loaded.info.sync_enabled = true;
    let mut rebased_file = state.accounts[0].staged.as_deref().unwrap().clone();
    rebased_file.sync_metadata = Some("synced-v2".to_string());
    rebased_file.roots.bookmark_bar.name = "书签栏".to_string();
    rebased_file
        .roots
        .extra
        .insert("root_flag".to_string(), serde_json::json!(true));
    state.accounts[0].dirty = 2;

    let outcome = service::SaveOutcome {
        account_id: target_id,
        label: state.accounts[0].label(),
        ok: true,
        backup_path: None,
        new_baseline_sha256: Some("new-hash".to_string()),
        rebased: true,
        saved_file: Some(rebased_file.clone()),
        via_bridge: false,
        error: None,
    };
    state.apply_save_outcomes(vec![outcome]);
    assert_eq!(state.accounts[0].dirty, 0);
    assert_eq!(
        state.accounts[0].loaded.baseline_sha256.as_deref(),
        Some("new-hash")
    );
    assert_eq!(
        state.accounts[0].loaded.file.as_deref(),
        Some(&rebased_file)
    );
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&rebased_file));
    let Some(Modal::Saved(dialog)) = &state.modal else {
        panic!("a successful save must open the saved dialog");
    };
    assert!(dialog.sync_saved);
}

#[test]
fn partial_save_preserves_history_for_failed_accounts() {
    let mut state = state_with_accounts();
    let a0 = state.accounts[0].id().to_string();
    let a1 = state.accounts[1].id().to_string();
    // Edit account 0.
    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.accounts[0].dirty, 1);
    // Edit account 1.
    state.switch_account(&a1);
    state.selection.insert("6".to_string());
    state.delete_selected();
    assert_eq!(state.accounts[1].dirty, 1);
    assert_eq!(state.history.len(), 2);

    let saved_a0 = state.accounts[0].staged.as_deref().unwrap().clone();
    state.apply_save_outcomes(vec![
        service::SaveOutcome {
            account_id: a0,
            label: state.accounts[0].label(),
            ok: true,
            backup_path: None,
            new_baseline_sha256: Some("saved-0".to_string()),
            rebased: false,
            saved_file: Some(saved_a0),
            via_bridge: false,
            error: None,
        },
        service::SaveOutcome {
            account_id: a1.clone(),
            label: state.accounts[1].label(),
            ok: false,
            backup_path: None,
            new_baseline_sha256: None,
            rebased: false,
            saved_file: None,
            via_bridge: false,
            error: Some("failed".to_string()),
        },
    ]);
    // Saved account 0 is cleared and removed from history; failed account 1
    // keeps its staged edit and can still undo it.
    assert_eq!(state.accounts[0].dirty, 0);
    assert_eq!(state.accounts[1].dirty, 1);
    assert_eq!(state.history.len(), 1);
    state.undo();
    assert_eq!(state.accounts[0].dirty, 0);
    assert_eq!(state.accounts[1].dirty, 0);
    assert_eq!(state.accounts[1].staged.as_deref().unwrap().link_count(), 4);
    assert_eq!(state.current, a1);
}

#[test]
fn batch_copy_matches_preview_across_folders_and_undo_redo() {
    let mut state = state_with_accounts();
    let id = state.accounts[1].id().to_owned();
    state.open_copy_dialog_for(&["2".into(), "8".into(), "6".into()]);
    state.copy_toggle_target(&id);
    state.copy_set_mode(CopyMode::Folder);
    state.copy_set_folder(&id, "9".into());
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    let view = &state.copy_views(dialog)[0];
    assert_eq!((view.added, view.skipped), (3, 2));
    let original = state.accounts[1].loaded.file.clone().unwrap();
    state.confirm_copy();
    let draft = state.accounts[1].staged.clone().unwrap();
    let children = &draft.roots.synced.children;
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].children.len(), 1);
    assert_eq!(
        children[0].children[0].url.as_deref(),
        Some("https://www.rust-lang.org/")
    );
    assert_eq!(children[1].name, "MDN");
    assert_eq!(state.accounts[1].dirty, view.added);
    state.undo();
    assert!(Arc::ptr_eq(
        &original,
        state.accounts[1].staged.as_ref().unwrap()
    ));
    state.redo();
    assert!(Arc::ptr_eq(
        &draft,
        state.accounts[1].staged.as_ref().unwrap()
    ));
}

#[test]
fn saving_is_exclusive_and_shares_the_draft() {
    let mut state = state_with_accounts();
    state.delete_ids(&["6".into()]);
    state.open_save_dialog();
    state.running.chrome = true;
    assert!(state.begin_save().is_none());
    state.running.chrome = false;
    let targets = state.begin_save().unwrap();
    assert_eq!(targets.len(), 1);
    assert!(Arc::ptr_eq(
        &targets[0].file,
        state.accounts[0].staged.as_ref().unwrap()
    ));
    state.close_modal();
    assert!(matches!(state.modal, Some(Modal::Saving)));
    assert!(state.begin_save().is_none());
}

#[test]
fn cloud_sync_modal_opens_from_the_menu_state_and_closes() {
    let mut state = state_with_accounts();
    state.accounts[0].loaded.info.sync_enabled = true;
    state.open_sync_modal();
    assert!(matches!(state.modal, Some(Modal::Sync)));
    assert!(state.menu.is_none());
    assert_eq!(
        state
            .accounts
            .iter()
            .filter(|account| account.loaded.info.sync_enabled)
            .count(),
        1
    );
    state.close_modal();
    assert!(state.modal.is_none());
}

#[test]
fn selection_keeps_shared_ancestors_order_and_duplicate_urls_across_roots() {
    let mut state = state_with_accounts();
    state.open_copy_dialog_for(&["8".into(), "4".into(), "3".into(), "5".into()]);
    state.copy_set_browser(Some(Browser::Edge));
    state.copy_check_all(true);
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    assert!(dialog.mode == CopyMode::Tree(ops::TreeCopy::Append));
    let views = state.copy_views(dialog);
    assert_eq!(views.len(), 1);
    assert_eq!((views[0].added, views[0].skipped), (5, 0));
    state.confirm_copy();
    let file = state.accounts[2].staged.as_deref().unwrap();
    let bar = &file.roots.bookmark_bar.children;
    assert_eq!(bar.len(), 5);
    assert_eq!(bar[3].name, "Rust");
    assert_eq!(bar[3].children.len(), 2);
    assert_eq!(bar[3].children[0].url, bar[0].children[0].url);
    assert_eq!(bar[3].children[1].url, bar[0].children[1].url);
    assert_eq!(bar[4].name, "空文件夹");
    assert_eq!(file.roots.other.children.len(), 2);
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&sample_file()));
    assert_eq!(state.accounts[1].dirty, 0);
}

#[test]
fn full_replacement_reviews_all_targets_then_undo_restores_existing_drafts() {
    let mut state = state_with_accounts();
    state.accounts[1]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.accounts[1].dirty = 1;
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
    state.copy_set_mode(CopyMode::Tree(ops::TreeCopy::Replace));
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
    assert!(review.body.contains(&state.lang.count_dirty(1)));
    assert_eq!(state.dirty_total(), 1);
    assert!(state.history.is_empty());
    state.confirm_action();
    assert_eq!(state.history.len(), 1);
    assert!(state.modal.is_none());
    assert_eq!(state.accounts[0].dirty, 0);
    for account in &state.accounts[1..] {
        assert!(ops::semantic_equal(
            account.staged.as_deref().unwrap(),
            &sample_file()
        ));
    }
    state.undo();
    assert_eq!(state.dirty_total(), 1);
    for (target, old) in state.accounts[1..].iter().zip(previous) {
        assert_eq!(target.staged, old);
    }
    state.redo();
    state.open_save_dialog();
    let saves = state.begin_save().unwrap();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0].browser, Browser::Chrome);
    assert_eq!(saves[1].browser, Browser::Edge);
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
        state.copy_set_mode(CopyMode::Tree(ops::TreeCopy::Replace));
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
            assert_eq!(state.dirty_total(), 0);
        } else {
            state.confirm_action();
        }
    }
    assert_eq!(state.accounts[0].staged.as_deref().unwrap().node_count(), 3);
    assert_eq!(state.accounts[0].dirty, 6);
    assert_eq!(state.accounts[1].staged.as_deref(), Some(&sample_file()));
    state.undo();
    assert_eq!(state.accounts[0].staged.as_deref(), Some(&sample_file()));
}

#[test]
fn edge_to_chrome_replacement_skips_identical_trees_and_respects_save_guard() {
    let mut state = state_with_accounts();
    state.switch_account("edge:Default");
    state.accounts[0]
        .draft_mut()
        .unwrap()
        .roots
        .bookmark_bar
        .children
        .swap(0, 1);
    state.running.chrome = true;
    state.open_cross_browser_copy();
    state.copy_check_all(true);
    state.confirm_copy();
    state.confirm_action();
    assert!(ops::semantic_equal(
        state.accounts[0].staged.as_deref().unwrap(),
        &sample_file()
    ));
    assert_eq!(state.accounts[1].dirty, 0);
    assert_eq!(state.accounts[2].dirty, 0);
    state.open_save_dialog();
    assert!(state.begin_save().is_none());
    state.running.chrome = false;
    let targets = state.begin_save().unwrap();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].account_id, "chrome:Default");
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
    assert!(dialog.mode == CopyMode::Tree(ops::TreeCopy::Replace));
    assert_eq!(dialog.target_count(None), 2);
    assert_eq!(dialog.target_count(Some(Browser::Edge)), 1);
    assert!(dialog.targets.iter().all(|target| !target.checked));
    state.copy_check_all(true);
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    assert!(dialog
        .targets
        .iter()
        .all(|t| t.checked == (t.browser == Browser::Edge)));
    state.confirm_copy();
    assert!(matches!(state.modal, Some(Modal::Confirm(_))));
    state.confirm_action();
    assert!(ops::semantic_equal(
        state.accounts[2].staged.as_deref().unwrap(),
        &sample_file()
    ));
    assert_eq!(state.changed_accounts(), vec![(2, 11)]);
}

#[test]
fn replacement_from_a_single_selected_link_always_copies_the_full_source() {
    let mut state = state_with_accounts();
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .bookmark_bar
        .children
        .clear();
    state.open_copy_dialog_for(&["6".into()]);
    state.copy_set_browser(Some(Browser::Edge));
    state.copy_check_all(true);
    for (mode, links) in [
        (ops::TreeCopy::Replace, 4),
        (ops::TreeCopy::Append, 1),
        (ops::TreeCopy::Replace, 4),
    ] {
        state.copy_set_mode(CopyMode::Tree(mode));
        let Some(Modal::Copy(dialog)) = &state.modal else {
            panic!()
        };
        assert_eq!(dialog.tree().link_count(), links);
    }
    state.confirm_copy();
    state.confirm_action();
    assert!(ops::semantic_equal(
        state.accounts[2].staged.as_deref().unwrap(),
        &sample_file()
    ));
}

#[test]
fn unavailable_edge_targets_do_not_fall_back_to_chrome() {
    let mut state = state_with_accounts();
    state.accounts[2].loaded.read_only = true;
    state.open_cross_browser_copy();
    state.copy_check_all(true);
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    assert_eq!(dialog.target_count(dialog.browser_filter), 0);
    assert!(state.copy_views(dialog).is_empty());
    state.copy_set_browser(None);
    state.copy_check_all(true);
    state.copy_set_browser(Some(Browser::Edge));
    let Some(Modal::Copy(dialog)) = &state.modal else {
        panic!()
    };
    assert!(dialog.targets.iter().all(|target| !target.checked));
}

#[test]
fn live_connected_replacement_skips_quit_guard_and_opens_save_dialog() {
    let mut state = state_with_accounts();
    state.live_connected.insert("edge:Default".to_string());
    state.accounts[2]
        .draft_mut()
        .unwrap()
        .roots
        .other
        .children
        .clear();
    state.open_cross_browser_copy();
    state.copy_check_all(true);
    state.confirm_copy();
    state.confirm_action();
    assert!(matches!(state.modal, Some(Modal::Save(_))));
    state.running.edge = true;
    assert!(state.blocked_browsers().is_empty());
    assert!(state.begin_save().is_some());
}

#[test]
fn mixed_live_and_local_dirty_accounts_can_begin_save() {
    let mut state = state_with_accounts();
    state.accounts[0].dirty = 1;
    state.accounts[2].dirty = 1;
    state.running.chrome = true;
    state.live_connected.insert("edge:Default".to_string());
    state.modal = Some(Modal::Save(SaveDialog { error: None }));
    let targets = state.begin_save().expect("live target should allow save");
    assert!(targets.iter().any(|t| t.account_id == "edge:Default"));
    assert!(targets.iter().any(|t| t.account_id == "chrome:Default"));
}
