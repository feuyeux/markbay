//! Save local profiles only while the owning browser is already closed.

use super::*;
use markbay_core::service::SaveTarget;

pub(super) fn apply_disk_batch(reqs: Vec<SyncRequest>, data_dir: &Path) -> Vec<BatchApplyOutcome> {
    let (keys, targets): (Vec<_>, Vec<_>) = reqs
        .into_iter()
        .map(|req| {
            (
                (req.account_id.clone(), req.edit_seq),
                SaveTarget {
                    account_id: req.account_id,
                    browser: req.browser,
                    bookmarks_path: req.bookmarks_path,
                    baseline_sha256: req.baseline_sha256,
                    base_file: req.base_file,
                    file: req.desired,
                },
            )
        })
        .unzip();
    let saves = service::save_targets(&targets, guard::browser_running(), data_dir);
    finish_disk_batch(keys, saves)
}

fn finish_disk_batch(
    keys: Vec<(String, u64)>,
    saves: Vec<service::SaveOutcome>,
) -> Vec<BatchApplyOutcome> {
    let mut saves = saves.into_iter();
    keys.into_iter()
        .map(|(account_id, edit_seq)| {
            let result = saves
                .next()
                .filter(|s| s.account_id == account_id)
                .ok_or_else(|| "缺少对应账号的保存结果。".to_owned())
                .and_then(|save| {
                    save.saved_file
                        .filter(|_| save.ok)
                        .map(|file| LiveApplyResult {
                            file,
                            baseline_sha256: save.new_baseline_sha256,
                            backed_up: true,
                        })
                        .ok_or_else(|| save.error.unwrap_or_else(|| "书签保存未确认。".into()))
                });
            BatchApplyOutcome {
                account_id,
                edit_seq,
                result,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use markbay_core::model::Browser;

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
    fn disk_batch_preserves_failures_and_verified_metadata() {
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
        let outcomes = finish_disk_batch(
            vec![(blocked.account_id, 3), (saved.account_id, 3)],
            vec![refused, success],
        );
        assert_eq!(outcomes.len(), 2);
        assert_eq!(outcomes[0].account_id, "conflict");
        assert_eq!(
            outcomes[0].result.as_ref().err().map(String::as_str),
            Some("external change")
        );
        let applied = outcomes[1].result.as_ref().unwrap();
        assert_eq!(applied.file, verified);
        assert_eq!(applied.baseline_sha256.as_deref(), Some("new"));
        assert!(applied.backed_up);
    }
}
