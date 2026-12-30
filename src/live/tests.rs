use super::*;
use markbay_core::model::Browser;

fn cloud_request() -> SyncRequest {
    use markbay_core::model::BookmarkNode;
    let mut desired = merge_live_into_file(None, None, &Default::default());
    for i in 0..134 {
        desired.roots.bookmark_bar.children.push(BookmarkNode::link(
            (i + 10).to_string(),
            markbay_core::ops::new_guid(),
            format!("Link {i}"),
            format!("https://example.test/{i}"),
        ));
    }
    SyncRequest {
        account_id: "chrome:fixture".into(),
        browser: Browser::Chrome,
        edit_seq: 1,
        scope: BookmarkScope::Account,
        requires_live: true,
        bookmarks_path: "fixture/AccountBookmarks".into(),
        baseline_sha256: None,
        base_file: None,
        desired: Arc::new(desired),
        backup_policy: BackupPolicy::Always,
    }
}

#[test]
fn browser_readback_must_match_the_requested_tree_in_the_target_scope() {
    let req = cloud_request();
    let roots = markbay_core::live_bridge::file_to_live_roots(&req.desired);
    let mut scopes = ScopeSnapshots {
        account: Some(Default::default()),
        local: Some(roots.clone()),
    };
    assert!(verify_bridge_readback(&req, &scopes).is_err());
    scopes.account = Some(roots);
    let result = verify_bridge_readback(&req, &scopes).unwrap();
    assert_eq!(result.file.link_count(), 134);
    scopes.account.as_mut().unwrap()[0].swap(1, 2);
    assert!(verify_bridge_readback(&req, &scopes).is_err());
}

#[test]
fn successful_ack_supersedes_only_earlier_snapshots_for_its_profile() {
    let mut events = BridgeEvents::default();
    events.pending.insert(("a".into(), 1), None);
    events.pending.insert(("a".into(), 2), None);
    let changed = |id: &str| BridgeEvent::RemoteTreeChanged {
        account_id: id.into(),
        scopes: ScopeSnapshots::default(),
    };
    record_event(&mut events, changed("a"));
    record_event(&mut events, changed("b"));
    record_event(
        &mut events,
        BridgeEvent::TreeApplied {
            account_id: "a".into(),
            revision: 1,
            result: Ok(ScopeSnapshots::default()),
        },
    );
    assert!(!events.remote_updates.contains_key("a"));
    assert!(events.remote_updates.contains_key("b"));
    record_event(&mut events, changed("a"));
    record_event(
        &mut events,
        BridgeEvent::TreeApplied {
            account_id: "a".into(),
            revision: 2,
            result: Err("failed".into()),
        },
    );
    assert!(events.remote_updates.contains_key("a"));
}

#[test]
fn regression_account_write_requires_account_readback() {
    let req = cloud_request();
    let scopes = ScopeSnapshots {
        account: None,
        local: Some(markbay_core::live_bridge::file_to_live_roots(&req.desired)),
    };
    assert!(verify_bridge_readback(&req, &scopes).is_err());
}

#[test]
fn expired_ack_cannot_discard_a_newer_remote_update() {
    let mut events = BridgeEvents::default();
    events
        .remote_updates
        .insert("a".into(), ScopeSnapshots::default());
    events.pending.insert(("a".into(), 2), None);
    record_event(
        &mut events,
        BridgeEvent::TreeApplied {
            account_id: "a".into(),
            revision: 1,
            result: Ok(ScopeSnapshots::default()),
        },
    );
    assert!(events.remote_updates.contains_key("a"));
    assert_eq!(events.pending.len(), 1);
    assert!(events.pending[&("a".into(), 2)].is_none());
}
