//! A local, explicitly invoked WebExtension for profiles that reconcile with
//! server state on startup. Never export browser IDs, GUIDs or sync metadata.
use std::path::{Path, PathBuf};

use crate::fsutil::{atomic_write, sha256_hex};
use crate::{BookmarkNode, BookmarksFile, Browser};
use serde_json::{json, Value};

const ASSETS: &[(&str, &[u8])] = &[
    (
        "manifest.json",
        include_bytes!("../browser-transfer/manifest.json"),
    ),
    ("open.js", include_bytes!("../browser-transfer/open.js")),
    (
        "review.html",
        include_bytes!("../browser-transfer/review.html"),
    ),
    (
        "review.css",
        include_bytes!("../browser-transfer/review.css"),
    ),
    (
        "bookmarks.js",
        include_bytes!("../browser-transfer/bookmarks.js"),
    ),
    ("review.js", include_bytes!("../browser-transfer/review.js")),
];

#[derive(Debug)]
pub struct Target<'a> {
    pub browser: Browser,
    pub label: String,
    pub baseline: &'a BookmarksFile,
}

/// Arrays give JS and Rust the same canonical serialization, independent of
/// object key order or localized permanent root names.
fn children(folder: &BookmarkNode) -> Value {
    Value::Array(
        folder
            .children
            .iter()
            .map(|node| match &node.url {
                Some(url) => json!([node.name, url]),
                None => json!([node.name, children(node)]),
            })
            .collect(),
    )
}

fn tree(file: &BookmarksFile) -> Value {
    Value::Array(file.roots_in_order().into_iter().map(children).collect())
}

pub fn prepare(
    data_dir: &Path,
    source_label: &str,
    source: &BookmarksFile,
    targets: &[Target<'_>],
) -> Result<PathBuf, String> {
    if targets.is_empty() {
        return Err("请先选择目标账号。".into());
    }
    let destinations: Vec<_> = targets
        .iter()
        .map(|target| {
            let baseline = tree(target.baseline).to_string();
            json!({
                "browser": target.browser.label(),
                "label": target.label,
                "digest": sha256_hex(baseline.as_bytes()),
            })
        })
        .collect();
    let task = json!({
        "source": source_label,
        "roots": tree(source),
        "targets": destinations,
    });
    let dir = data_dir.join("MarkBay-Transfer");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| err.to_string())?;
    }
    for (name, contents) in ASSETS {
        atomic_write(&dir.join(name), contents).map_err(|err| err.to_string())?;
    }
    atomic_write(&dir.join("task.json"), task.to_string().as_bytes())
        .map_err(|err| err.to_string())?;
    Ok(dir)
}
