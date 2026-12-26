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
    let mut rebased_file = state.accounts[0].staged.as_deref().unwrap().clone();
    rebased_file.sync_metadata = Some("synced-v2".to_string());
    rebased_file.roots.bookmark_bar.name = "书签栏".to_string();
    rebased_file
        .roots
        .extra
        .insert("root_flag".to_string(), serde_json::json!(true));
    state.accounts[0].dirty = 2;

    let outcome = service::SaveOutcome {
        account_id: target_id.clone(),
        label: state.accounts[0].label(),
        ok: true,
        backup_path: None,
        new_baseline_sha256: Some("new-hash".to_string()),
        rebased: true,
        saved_file: Some(rebased_file.clone()),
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
