#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "This executable is the test harness for the Playwright live-bridge end-to-end script."
)]

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use markbay_core::live_bridge::{
    file_semantic_digest, live_roots_semantic_digest, merge_live_into_file, AccountHint,
    BookmarkScope, BridgeEvent, LiveBridge,
};
use markbay_core::model::{BookmarkNode, Browser};
use markbay_core::ops::{new_guid, semantic_equal};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_dir = PathBuf::from(args.get(1).expect("data dir argument"));
    let profile_dir = PathBuf::from(args.get(2).expect("profile dir argument"));
    std::fs::create_dir_all(&profile_dir).expect("create profile dir");

    let hints = vec![AccountHint {
        account_id: "chrome:Test".to_string(),
        browser: Browser::Chrome,
        profile_dir,
        preferred_scope: BookmarkScope::Local,
    }];
    let (bridge, rx) = LiveBridge::start(&data_dir, hints).expect("start live bridge");
    println!("READY {}", bridge.port());
    std::io::stdout().flush().expect("flush ready line");

    let timeout = Duration::from_secs(45);
    let mut phase = 0u8;
    let mut desired_after = None;
    let mut concurrent = None;
    loop {
        let event = rx.recv_timeout(timeout).expect("bridge event timeout");
        match (phase, event) {
            (0, BridgeEvent::Connected { .. }) => {
                println!("CONNECTED");
                std::io::stdout().flush().expect("flush connected line");
                phase = 1;
            }
            (1, BridgeEvent::RemoteTreeChanged { scopes, .. }) => {
                let roots = scopes
                    .select(BookmarkScope::Local)
                    .expect("local scope after seed");
                let base = merge_live_into_file(None, None, roots);
                if !base
                    .roots
                    .bookmark_bar
                    .children
                    .iter()
                    .any(|n| n.name == "Old link")
                {
                    continue;
                }
                let mut desired = base.clone();
                desired.roots.bookmark_bar.children = vec![BookmarkNode::folder(
                    "9001",
                    new_guid(),
                    "MarkBay Live",
                    vec![BookmarkNode::link(
                        "9002",
                        new_guid(),
                        "Live link",
                        "https://live.example/",
                    )],
                )];
                // Exercise a multi-folder transfer large enough to span many
                // asynchronous browser API calls, then verify the entire tree.
                for folder in 0..7 {
                    let links = (0..19)
                        .map(|index| {
                            let id = folder * 19 + index;
                            BookmarkNode::link(
                                (10000 + id).to_string(),
                                new_guid(),
                                format!("Test link {id}"),
                                format!("https://example.test/{id}"),
                            )
                        })
                        .collect();
                    desired
                        .roots
                        .bookmark_bar
                        .children
                        .push(BookmarkNode::folder(
                            (9100 + folder).to_string(),
                            new_guid(),
                            format!("Test folder {folder}"),
                            links,
                        ));
                }
                desired.roots.other.children.clear();
                desired.roots.synced.children.clear();
                desired.refresh_checksums();
                bridge
                    .push_checked_tree(
                        "chrome:Test",
                        BookmarkScope::Local,
                        1,
                        &desired,
                        Some(&base),
                    )
                    .expect("send first live apply");
                phase = 2;
                desired_after = Some(desired);
            }
            (2, BridgeEvent::TreeApplied { result, .. }) => {
                let desired = desired_after.as_ref().expect("desired tree");

                // Only a successful first application reaches this check.
                let roots = result.expect("first apply should succeed");
                let live = roots
                    .select(BookmarkScope::Local)
                    .expect("local scope after apply");
                let merged = merge_live_into_file(None, Some(desired), live);
                assert!(
                    semantic_equal(&merged, desired),
                    "live readback must match the requested tree"
                );
                println!("APPLIED");
                std::io::stdout().flush().expect("flush applied line");
                phase = 3;
            }
            (3, BridgeEvent::RemoteTreeChanged { scopes, .. }) => {
                let Some(roots) = scopes.select(BookmarkScope::Local) else {
                    continue;
                };
                if let Some(desired) = desired_after.as_ref() {
                    if live_roots_semantic_digest(roots) == file_semantic_digest(desired) {
                        continue;
                    }
                }
                // A stale desktop baseline must never erase the new browser link.
                let desired = desired_after.as_ref().expect("desired tree");
                let actual = merge_live_into_file(None, None, roots);
                assert!(actual
                    .roots
                    .bookmark_bar
                    .children
                    .iter()
                    .any(|n| n.name == "Concurrent edit"));
                bridge
                    .push_checked_tree(
                        "chrome:Test",
                        BookmarkScope::Local,
                        2,
                        desired,
                        Some(desired),
                    )
                    .expect("send stale request");
                concurrent = Some(actual);
                phase = 4;
            }
            (
                4,
                BridgeEvent::TreeApplied {
                    result,
                    revision: 2,
                    ..
                },
            ) => {
                assert!(result.is_err(), "stale request must be rejected");
                let base = concurrent.as_ref().expect("browser edit");
                let mut update = base.clone();
                update.roots.bookmark_bar.children[0].name = "MarkBay verified".into();
                bridge
                    .push_checked_tree("chrome:Test", BookmarkScope::Local, 3, &update, Some(base))
                    .expect("send rebased request");
                desired_after = Some(update);
                phase = 5;
            }
            (
                5,
                BridgeEvent::TreeApplied {
                    result,
                    revision: 3,
                    ..
                },
            ) => {
                let roots = result.expect("rebased apply should succeed");
                let desired = desired_after.as_ref().expect("desired tree");
                let live = roots.select(BookmarkScope::Local).expect("local scope");
                let merged = merge_live_into_file(None, Some(desired), live);
                assert!(semantic_equal(&merged, desired));
                println!("VERIFIED");
                std::io::stdout().flush().expect("flush verified line");
                break;
            }
            (1..=5, BridgeEvent::Disconnected { .. }) => {
                panic!("browser disconnected during live-sync test");
            }
            (_, _) => {}
        }
    }

    // Keep the helper alive until the driver has read the final line, then the
    // abrupt process exit closes the loopback listener cleanly.
    std::thread::sleep(Duration::from_millis(150));
}
