//! Guarded disk saves and replay after a browser restart.

use super::*;
use markbay_core::guard::BrowserRunning;
use markbay_core::service::SaveTarget;

pub(super) fn apply_disk_browser_batch(
    browser: Browser,
    mut reqs: Vec<SyncRequest>,
    data_dir: &Path,
) -> Vec<BatchApplyOutcome> {
    let was_running = guard::browser_running().is_running(browser);
    let exe_hint = if was_running {
        let hint = guard::capture_browser_exe(browser);
        if let Err(err) = guard::quit_browser(browser) {
            return reqs
                .into_iter()
                .map(|req| BatchApplyOutcome {
                    account_id: req.account_id,
                    edit_seq: req.edit_seq,
                    result: Err(err.clone()),
                })
                .collect();
        }
        hint
    } else {
        None
    };

    let targets: Vec<SaveTarget> = reqs
        .iter_mut()
        .map(|req| SaveTarget {
            account_id: req.account_id.clone(),
            browser: req.browser,
            bookmarks_path: req.bookmarks_path.clone(),
            baseline_sha256: req.baseline_sha256.take(),
            base_file: req.base_file.take(),
            file: Arc::clone(&req.desired),
        })
        .collect();
    let save_outcomes = service::save_targets(&targets, BrowserRunning::default(), data_dir);

    let profile_targets = profile_dirs_for(browser);
    if !profile_targets.is_empty() {
        let donors = donor_dirs_preferring(browser);
        let _ =
            markbay_core::live_bridge::propagate_extension_to_profiles(&donors, &profile_targets);
    }

    let relaunched = was_running
        && match guard::launch_browser(browser, exe_hint.as_deref()) {
            Ok(()) => true,
            Err(err) => {
                eprintln!("MarkBay: {err}");
                false
            }
        };
    finish_disk_batch(reqs, save_outcomes, |verified| {
        if relaunched {
            replay_newly_connected_profiles(verified)
        } else {
            HashMap::new()
        }
    })
}

/// A reconnect must never bypass a refused disk write. Replay only verified
/// trees, including any metadata the browser rewrote while quitting.
fn finish_disk_batch(
    reqs: Vec<SyncRequest>,
    saves: Vec<service::SaveOutcome>,
    replay: impl FnOnce(&[SyncRequest]) -> HashMap<String, LiveApplyResult>,
) -> Vec<BatchApplyOutcome> {
    let mut outcomes = Vec::with_capacity(reqs.len());
    let mut verified = Vec::new();
    for (mut req, save) in reqs.into_iter().zip(saves) {
        let Some(file) = save.saved_file.filter(|_| save.ok) else {
            outcomes.push(BatchApplyOutcome {
                account_id: req.account_id,
                edit_seq: req.edit_seq,
                result: Err(save
                    .error
                    .unwrap_or_else(|| "写入浏览器书签失败，请重试。".to_string())),
            });
            continue;
        };
        req.desired = Arc::new(file);
        req.base_file = Some(Arc::clone(&req.desired));
        req.baseline_sha256 = save.new_baseline_sha256;
        verified.push(req);
    }
    let mut replayed = replay(&verified);
    for req in verified {
        let file = match replayed.remove(&req.account_id) {
            Some(applied) => applied.file,
            None => {
                drop(req.base_file);
                Arc::unwrap_or_clone(req.desired)
            }
        };
        outcomes.push(BatchApplyOutcome {
            account_id: req.account_id,
            edit_seq: req.edit_seq,
            result: Ok(LiveApplyResult {
                file,
                baseline_sha256: req.baseline_sha256,
                // save_targets requires a successful backup before replacing a file.
                backed_up: true,
            }),
        });
    }
    outcomes
}

/// Wait briefly after browser relaunch for any open target profiles to connect
/// over `MarkBay-Bridge` and replay the desired tree via `chrome.bookmarks` so
/// Cloud Sync records deletions permanently. Exits early once connections settle
/// instead of always blocking for the full timeout on closed profiles.
fn replay_newly_connected_profiles(reqs: &[SyncRequest]) -> HashMap<String, LiveApplyResult> {
    let mut replayed: HashMap<String, LiveApplyResult> = HashMap::new();
    let hard_deadline = Instant::now() + Duration::from_secs(5);
    let mut settle_deadline = hard_deadline;
    let mut pending: Vec<_> = reqs.iter().collect();

    while !pending.is_empty() {
        let now = Instant::now();
        if now >= hard_deadline || now >= settle_deadline {
            break;
        }
        poll_idle();
        let ready: Vec<_> = pending
            .extract_if(.., |req| is_connected(&req.account_id))
            .collect();
        if !ready.is_empty() {
            // The disk save already backed up the original, before replacement.
            for outcome in apply_bridge_batch(ready.into_iter(), |_| Ok(true)) {
                if let Ok(applied) = outcome.result {
                    replayed.insert(outcome.account_id, applied);
                }
            }
            settle_deadline = (Instant::now() + Duration::from_millis(1500)).min(hard_deadline);
        } else {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    replayed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> SyncRequest {
        SyncRequest {
            account_id: id.into(),
            browser: Browser::Chrome,
            edit_seq: 3,
            scope: BookmarkScope::Local,
            requires_live: false,
            bookmarks_path: Path::new(id).join("Bookmarks"),
            baseline_sha256: Some("old".into()),
            base_file: None,
            desired: Arc::new(merge_live_into_file(None, None, &Default::default())),
            backup_policy: BackupPolicy::Always,
        }
    }

    #[test]
    fn relaunch_only_replays_verified_saves_and_preserves_disk_metadata() {
        let blocked = request("conflict");
        let saved = request("saved");
        let mut verified = (*saved.desired).clone();
        verified.sync_metadata = Some("normalized".into());
        let refused = service::SaveOutcome {
            account_id: blocked.account_id.clone(),
            label: String::new(),
            ok: false,
            backup_path: None,
            new_baseline_sha256: None,
            rebased: false,
            saved_file: None,
            via_bridge: false,
            error: Some("external change".into()),
        };
        let success = service::SaveOutcome {
            account_id: saved.account_id.clone(),
            ok: true,
            backup_path: Some("backup".into()),
            new_baseline_sha256: Some("new".into()),
            rebased: true,
            saved_file: Some(verified.clone()),
            error: None,
            ..refused.clone()
        };
        let outcomes = finish_disk_batch(vec![blocked, saved], vec![refused, success], |ready| {
            assert_eq!(ready.len(), 1);
            assert_eq!(ready[0].account_id, "saved");
            assert_eq!(ready[0].base_file.as_deref(), Some(&verified));
            assert_eq!(*ready[0].desired, verified);
            assert_eq!(ready[0].baseline_sha256.as_deref(), Some("new"));
            let mut readback = verified;
            readback.roots.other.name = "browser readback".into();
            HashMap::from([(
                "saved".into(),
                LiveApplyResult {
                    file: readback,
                    baseline_sha256: None,
                    backed_up: false,
                },
            )])
        });
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0].account_id, "conflict");
        assert_eq!(
            outcomes[0].result.as_ref().err().map(String::as_str),
            Some("external change")
        );
        let applied = outcomes[1].result.as_ref().unwrap();
        assert_eq!(applied.file.roots.other.name, "browser readback");
        assert_eq!(applied.baseline_sha256.as_deref(), Some("new"));
        assert!(applied.backed_up);
    }
}
