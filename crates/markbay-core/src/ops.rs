//! Tree / URL / copy / rebase helpers shared by the service and the desktop UI.
//!
//! No filesystem or process access happens here. Aside from
//! `now_chromium_micros` (system clock) and `new_guid` (UUID v4 RNG), helpers
//! are pure; mutating helpers operate on an in-memory `BookmarksFile` clone,
//! and persisting it is the service's job.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use url::Url;

use crate::model::{BookmarkNode, BookmarksFile, NodeKind};

/// Microseconds between 1601-01-01 and 1970-01-01 (Chromium timestamps use the
/// Windows epoch, microseconds).
const WINDOWS_EPOCH_OFFSET_MICROS: u128 = 11_644_473_600_000_000;

/// Current time as Chromium's `date_added` string (microseconds since Windows
/// epoch, decimal string).
pub fn now_chromium_micros() -> String {
    let since_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    (since_unix.saturating_add(WINDOWS_EPOCH_OFFSET_MICROS)).to_string()
}

/// New RFC 4122 v4 GUID in lowercase string form.
pub fn new_guid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Conservative canonical URL key for duplicate detection / copy skipping:
/// lowercase scheme+host, default port removed, fragment removed, empty path as
/// `/`; query preserved. Invalid URLs fall back to trimmed input.
pub fn canonical_url(raw: &str) -> String {
    let trimmed = raw.trim();
    match Url::parse(trimmed) {
        Ok(mut u) => {
            u.set_fragment(None);
            u.to_string()
        }
        Err(_) => trimmed.to_string(),
    }
}

/// Normalize a user-entered bookmark URL. Scheme may be omitted (https:// is
/// added); only http/https URLs are accepted.
pub fn normalize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let u = Url::parse(&candidate).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    u.host_str()?;
    Some(u.to_string())
}

/// Host name without a leading `www.` (used for subtitle display / avatars).
pub fn host_of(raw: &str) -> String {
    Url::parse(raw)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|s| s.trim_start_matches("www.").to_string())
        })
        .unwrap_or_default()
}

/// Short human-readable URL (host + path + query) without scheme/www.
pub fn pretty_url(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("").trim_start_matches("www.");
            let path = if u.path() == "/" { "" } else { u.path() };
            let query = u.query().map(|q| format!("?{q}")).unwrap_or_default();
            format!("{host}{path}{query}")
        }
        Err(_) => raw.to_string(),
    }
}

/// Visit every node in Chromium checksum pre-order (roots in fixed order).
pub fn walk_nodes<'a>(file: &'a BookmarksFile, mut f: impl FnMut(&'a BookmarkNode)) {
    fn rec<'a>(node: &'a BookmarkNode, f: &mut impl FnMut(&'a BookmarkNode)) {
        f(node);
        for child in &node.children {
            rec(child, f);
        }
    }
    for root in file.roots_in_order() {
        rec(root, &mut f);
    }
}

/// Highest numeric node id in the file (0 if none are numeric).
pub fn max_node_id(file: &BookmarksFile) -> u64 {
    let mut max = 0u64;
    walk_nodes(file, |node| {
        if let Ok(n) = node.id.parse::<u64>() {
            max = max.max(n);
        }
    });
    max
}

pub fn find_node<'a>(file: &'a BookmarksFile, id: &str) -> Option<&'a BookmarkNode> {
    fn rec<'a>(node: &'a BookmarkNode, id: &str) -> Option<&'a BookmarkNode> {
        if node.id == id {
            return Some(node);
        }
        for child in &node.children {
            if let Some(found) = rec(child, id) {
                return Some(found);
            }
        }
        None
    }
    file.roots_in_order()
        .into_iter()
        .find_map(|root| rec(root, id))
}

pub fn find_node_mut<'a>(file: &'a mut BookmarksFile, id: &str) -> Option<&'a mut BookmarkNode> {
    fn rec<'a>(node: &'a mut BookmarkNode, id: &str) -> Option<&'a mut BookmarkNode> {
        if node.id == id {
            return Some(node);
        }
        for child in &mut node.children {
            if let Some(found) = rec(child, id) {
                return Some(found);
            }
        }
        None
    }
    for root in file.roots.in_order_mut() {
        if let Some(found) = rec(root, id) {
            return Some(found);
        }
    }
    None
}

pub fn find_folder<'a>(file: &'a BookmarksFile, id: &str) -> Option<&'a BookmarkNode> {
    find_node(file, id).filter(|n| n.kind == NodeKind::Folder)
}

pub fn find_folder_mut<'a>(file: &'a mut BookmarksFile, id: &str) -> Option<&'a mut BookmarkNode> {
    find_node_mut(file, id).filter(|n| n.kind == NodeKind::Folder)
}

/// True when `id` is one of the three permanent root folders.
pub fn is_root_id(file: &BookmarksFile, id: &str) -> bool {
    file.roots_in_order().iter().any(|r| r.id == id)
}

/// A duplicate-URL group. `node_ids` are in pre-order; links are matched by
/// conservative `canonical_url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub key: String,
    pub node_ids: Vec<String>,
}

/// Groups of 2+ links sharing a canonical URL. Sorted by group size desc, then
/// key asc. Only links in this file (i.e. current account) are considered.
pub fn duplicate_groups(file: &BookmarksFile) -> Vec<DuplicateGroup> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    walk_nodes(file, |node| {
        if let (NodeKind::Url, Some(url)) = (node.kind, node.url.as_deref()) {
            map.entry(canonical_url(url))
                .or_default()
                .push(node.id.clone());
        }
    });
    let mut groups: Vec<DuplicateGroup> = map
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(key, node_ids)| DuplicateGroup { key, node_ids })
        .collect();
    groups.sort_by(|a, b| {
        b.node_ids
            .len()
            .cmp(&a.node_ids.len())
            .then_with(|| a.key.cmp(&b.key))
    });
    groups
}

/// Ids of non-root folders with no children.
pub fn empty_folder_ids(file: &BookmarksFile) -> Vec<String> {
    let root_ids: HashSet<&str> = file
        .roots_in_order()
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    let mut out = Vec::new();
    walk_nodes(file, |node| {
        if node.kind == NodeKind::Folder
            && node.children.is_empty()
            && !root_ids.contains(node.id.as_str())
        {
            out.push(node.id.clone());
        }
    });
    out
}

fn collect_subtree_urls(node: &BookmarkNode, set: &mut HashSet<String>) {
    if let (NodeKind::Url, Some(url)) = (node.kind, node.url.as_deref()) {
        set.insert(canonical_url(url));
    }
    for child in &node.children {
        collect_subtree_urls(child, set);
    }
}

/// Statistics for a 1→N copy preview. `added` counts folders + links that would
/// be created; `skipped` counts source links skipped because an identical
/// canonical URL exists in the destination subtree or earlier in the batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CopyStats {
    pub added: usize,
    pub skipped: usize,
    pub folders: usize,
    pub links: usize,
}

/// Preview and execution traverse the same nodes. Only execution allocates identities.
struct CopyBatch {
    seen: Option<HashSet<String>>,
    stats: CopyStats,
    next_id: Option<u64>,
}

impl CopyBatch {
    fn new(folder: &BookmarkNode, next_id: Option<u64>) -> Self {
        let mut seen = HashSet::new();
        collect_subtree_urls(folder, &mut seen);
        Self {
            seen: Some(seen),
            stats: CopyStats::default(),
            next_id,
        }
    }

    fn visit(&mut self, source: &BookmarkNode) -> Option<BookmarkNode> {
        if source.is_link() {
            let url = source.url.as_deref().unwrap_or_default();
            if self
                .seen
                .as_mut()
                .is_some_and(|seen| !seen.insert(canonical_url(url)))
            {
                self.stats.skipped += 1;
                return None;
            }
            self.stats.links += 1;
        } else {
            self.stats.folders += 1;
        }
        self.stats.added += 1;
        let mut copy = self.next_id.as_mut().map(|next| {
            let id = next.to_string();
            *next += 1;
            let now = now_chromium_micros();
            let mut node = if source.is_link() {
                BookmarkNode::link(
                    id,
                    new_guid(),
                    source.name.clone(),
                    source.url.clone().unwrap_or_default(),
                )
            } else {
                let mut folder =
                    BookmarkNode::folder(id, new_guid(), source.name.clone(), Vec::new());
                folder.date_modified = Some(now.clone());
                folder
            };
            node.date_added = Some(now);
            node
        });
        for child in &source.children {
            if let (Some(parent), Some(node)) = (&mut copy, self.visit(child)) {
                parent.children.push(node);
            }
        }
        copy
    }
}

pub fn copy_preview(
    target: &BookmarksFile,
    target_folder_id: &str,
    sources: &[BookmarkNode],
) -> CopyStats {
    let Some(folder) = find_folder(target, target_folder_id) else {
        return CopyStats::default();
    };
    let mut batch = CopyBatch::new(folder, None);
    for source in sources {
        batch.visit(source);
    }
    batch.stats
}

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("目标文件夹不存在：{0}")]
    MissingFolder(String),
    #[error("目标账号没有足够的可用书签 ID。")]
    IdExhausted,
}

/// Append new nodes in source order. The first occurrence of each URL wins.
pub fn copy_nodes_to_folder(
    target: &mut BookmarksFile,
    target_folder_id: &str,
    sources: &[BookmarkNode],
) -> Result<CopyStats, CopyError> {
    let max = max_node_id(target);
    if copy_preview(target, target_folder_id, sources).added as u64
        > crate::codec::MAX_NODE_ID.saturating_sub(max)
    {
        return Err(CopyError::IdExhausted);
    }
    let next_id = max.saturating_add(1).max(1);
    let folder = find_folder_mut(target, target_folder_id)
        .ok_or_else(|| CopyError::MissingFolder(target_folder_id.to_owned()))?;
    let mut batch = CopyBatch::new(folder, Some(next_id));
    folder
        .children
        .extend(sources.iter().filter_map(|source| batch.visit(source)));
    Ok(batch.stats)
}

/// Keep selected subtrees and the paths leading to them, in source order.
/// Each ancestor appears once, even when multiple siblings are selected.
pub fn retain_selection(file: &mut BookmarksFile, ids: &[String]) {
    fn keep(node: &mut BookmarkNode, ids: &HashSet<&str>) -> bool {
        if ids.contains(node.id.as_str()) {
            return true;
        }
        node.children.retain_mut(|child| keep(child, ids));
        !node.children.is_empty()
    }
    let selected = ids.iter().map(String::as_str).collect();
    for root in file.roots.in_order_mut() {
        keep(root, &selected);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeCopy {
    Append,
    Replace,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeChanges {
    pub added: usize,
    pub removed: usize,
}

impl TreeCopy {
    pub fn preview(self, target: &BookmarksFile, source: &BookmarksFile) -> TreeChanges {
        if self == Self::Replace && semantic_equal(target, source) {
            return TreeChanges::default();
        }
        TreeChanges {
            added: source.node_count() - source.roots_in_order().len(),
            removed: if self == Self::Replace {
                target.node_count() - target.roots_in_order().len()
            } else {
                0
            },
        }
    }

    /// Pair permanent roots by role, never by localized name or profile-specific ID.
    /// Keep the destination file, root identities and sync metadata. Allocate fresh
    /// identities across all three roots without canonicalizing or dropping URLs.
    pub fn apply(
        self,
        target: &mut BookmarksFile,
        source: &BookmarksFile,
    ) -> Result<TreeChanges, CopyError> {
        let changes = self.preview(target, source);
        if changes == TreeChanges::default() {
            return Ok(changes);
        }
        let max = max_node_id(target);
        if changes.added as u64 > crate::codec::MAX_NODE_ID.saturating_sub(max) {
            return Err(CopyError::IdExhausted);
        }
        let mut batch = CopyBatch {
            seen: None,
            stats: CopyStats::default(),
            next_id: Some(max.saturating_add(1)),
        };
        for (dest, src) in target
            .roots
            .in_order_mut()
            .into_iter()
            .zip(source.roots_in_order())
        {
            if self == Self::Replace {
                dest.children.clear();
            }
            dest.children
                .extend(src.children.iter().filter_map(|node| batch.visit(node)));
        }
        Ok(changes)
    }
}

/// Semantic bookmark tree used for comparisons and metadata-only rebasing.
/// Root names (which Chromium localizes), IDs/GUIDs, dates and all extra fields
/// are deliberately excluded. Names, URLs, hierarchy and sibling order are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticNode {
    Folder {
        name: String,
        children: Vec<SemanticNode>,
    },
    Url {
        name: String,
        url: String,
    },
}

fn semantic_node(node: &BookmarkNode) -> SemanticNode {
    match node.kind {
        NodeKind::Url => SemanticNode::Url {
            name: node.name.clone(),
            url: node.url.clone().unwrap_or_default(),
        },
        NodeKind::Folder => SemanticNode::Folder {
            name: node.name.clone(),
            children: node.children.iter().map(semantic_node).collect(),
        },
    }
}

/// Semantic children of [bookmark_bar, other, synced] in that fixed order.
pub fn semantic_roots(file: &BookmarksFile) -> [Vec<SemanticNode>; 3] {
    [
        file.roots
            .bookmark_bar
            .children
            .iter()
            .map(semantic_node)
            .collect(),
        file.roots
            .other
            .children
            .iter()
            .map(semantic_node)
            .collect(),
        file.roots
            .synced
            .children
            .iter()
            .map(semantic_node)
            .collect(),
    ]
}

/// True when two files have the same bookmark names/URLs/hierarchy/order.
pub fn semantic_equal(a: &BookmarksFile, b: &BookmarksFile) -> bool {
    fn same_children(a: &BookmarkNode, b: &BookmarkNode) -> bool {
        a.children.len() == b.children.len()
            && a.children.iter().zip(&b.children).all(|(left, right)| {
                left.kind == right.kind
                    && left.name == right.name
                    && left.url == right.url
                    && same_children(left, right)
            })
    }
    a.roots_in_order()
        .into_iter()
        .zip(b.roots_in_order())
        .all(|(left, right)| same_children(left, right))
}

/// Re-apply MarkBay's semantic edits on top of browser-normalized metadata.
///
/// Precondition: the caller has established that `semantic_equal(baseline,
/// current)` is true (the browser only rewrote metadata/formatting while the
/// app was open). `staged` carries MarkBay's edited semantic tree derived
/// from `baseline`. Because `baseline` and `current` are semantically
/// identical, their non-root nodes are paired in lockstep and indexed by
/// `baseline` GUID (case-insensitive). Matching `staged` nodes by baseline GUID
/// prevents newly created nodes that reuse a deleted node's ID from inheriting
/// the deleted node's GUID, dates, or `extra` fields.
///
/// Root fields (`id`, `guid`, `name`, dates, `extra`), `roots.extra`,
/// `sync_metadata`, `checksum_sha256` presence, and top-level `extra` are
/// adopted from `current`. New user-created nodes keep their staged fields.
/// `encode_pretty` recomputes checksums.
///
/// The result must be encoded + verified by the caller before writing.
pub fn rebase_metadata(
    baseline: &BookmarksFile,
    staged: &BookmarksFile,
    current: &BookmarksFile,
) -> BookmarksFile {
    fn collect_pairs<'a>(
        base_node: &'a BookmarkNode,
        cur_node: &'a BookmarkNode,
        map: &mut HashMap<String, &'a BookmarkNode>,
    ) {
        if base_node.kind == cur_node.kind {
            map.insert(base_node.guid.to_ascii_lowercase(), cur_node);
        }
        for (bc, cc) in base_node.children.iter().zip(cur_node.children.iter()) {
            collect_pairs(bc, cc, map);
        }
    }

    fn merge_node(node: &mut BookmarkNode, map: &HashMap<String, &BookmarkNode>) {
        if let Some(cur) = map.get(&node.guid.to_ascii_lowercase()) {
            if cur.kind == node.kind {
                // Preserve browser-owned identity + metadata; keep MarkBay's
                // semantic fields (name/url/children/order) from `node`.
                node.guid = cur.guid.clone();
                node.date_added = cur.date_added.clone();
                node.date_modified = cur.date_modified.clone();
                node.date_last_used = cur.date_last_used.clone();
                node.extra = cur.extra.clone();
            }
        }
        for child in &mut node.children {
            merge_node(child, map);
        }
    }

    fn apply_root(
        staged_root: &mut BookmarkNode,
        current_root: &BookmarkNode,
        map: &HashMap<String, &BookmarkNode>,
    ) {
        staged_root.id = current_root.id.clone();
        staged_root.guid = current_root.guid.clone();
        staged_root.name = current_root.name.clone();
        staged_root.date_added = current_root.date_added.clone();
        staged_root.date_modified = current_root.date_modified.clone();
        staged_root.date_last_used = current_root.date_last_used.clone();
        staged_root.extra = current_root.extra.clone();
        for child in &mut staged_root.children {
            merge_node(child, map);
        }
    }

    let mut map = HashMap::new();
    for (base_root, cur_root) in baseline
        .roots
        .in_order()
        .into_iter()
        .zip(current.roots.in_order())
    {
        for (bc, cc) in base_root.children.iter().zip(cur_root.children.iter()) {
            collect_pairs(bc, cc, &mut map);
        }
    }
    let mut out = staged.clone();
    apply_root(
        &mut out.roots.bookmark_bar,
        &current.roots.bookmark_bar,
        &map,
    );
    apply_root(&mut out.roots.other, &current.roots.other, &map);
    apply_root(&mut out.roots.synced, &current.roots.synced, &map);
    out.roots.extra = current.roots.extra.clone();
    out.version = current.version;
    out.sync_metadata = current.sync_metadata.clone();
    out.checksum_sha256 = current.checksum_sha256.clone();
    out.extra = current.extra.clone();
    out.checksum = current.checksum.clone();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_url_is_conservative() {
        assert_eq!(
            canonical_url("HTTPS://Example.COM:443/a?b=1#frag"),
            "https://example.com/a?b=1"
        );
        assert_eq!(canonical_url("https://example.com"), "https://example.com/");
        assert_ne!(
            canonical_url("https://example.com/a?x=1"),
            canonical_url("https://example.com/a?x=2")
        );
    }

    #[test]
    fn normalize_urls() {
        assert_eq!(
            normalize_http_url("example.com/docs").as_deref(),
            Some("https://example.com/docs")
        );
        assert!(normalize_http_url("javascript:alert(1)").is_none());
        assert!(normalize_http_url("  ").is_none());
    }

    #[test]
    fn semantic_tree_ignores_metadata_but_not_order() {
        let a_node = BookmarkNode::link(
            "4",
            "00000000-0000-4000-a000-000000000004",
            "A",
            "https://example.com/a",
        );
        let b_node = BookmarkNode::folder("5", "00000000-0000-4000-a000-000000000005", "B", vec![]);
        let bar = BookmarkNode::folder(
            "1",
            "00000000-0000-4000-a000-000000000001",
            "Bookmarks bar",
            vec![a_node, b_node],
        );
        let other =
            BookmarkNode::folder("2", "00000000-0000-4000-a000-000000000002", "Other", vec![]);
        let synced = BookmarkNode::folder(
            "3",
            "00000000-0000-4000-a000-000000000003",
            "Mobile",
            vec![],
        );
        let mut a = BookmarksFile {
            version: 1,
            roots: crate::model::BookmarkRoots {
                bookmark_bar: bar,
                other,
                synced,
                extra: Default::default(),
            },
            checksum: String::new(),
            checksum_sha256: None,
            sync_metadata: None,
            extra: Default::default(),
        };
        let before = semantic_roots(&a);
        a.roots.bookmark_bar.name = "书签栏".to_string();
        a.roots.bookmark_bar.children[0]
            .extra
            .insert("meta_info".into(), serde_json::json!({"x": 1}));
        assert!(semantic_equal(&a, &a));
        assert_eq!(before, semantic_roots(&a));
        let mut b = a.clone();
        b.roots.bookmark_bar.children.swap(0, 1);
        assert_ne!(before, semantic_roots(&b));
        b.roots.bookmark_bar.children.swap(0, 1);
        b.roots.bookmark_bar.children[0].name = "A2".to_string();
        assert_ne!(before, semantic_roots(&b));
    }

    #[test]
    fn rebase_metadata_skips_reused_id_and_preserves_roots_extra() {
        let make_file = |child: BookmarkNode| BookmarksFile {
            version: 1,
            roots: crate::model::BookmarkRoots {
                bookmark_bar: BookmarkNode::folder(
                    "1",
                    "00000000-0000-4000-a000-000000000001",
                    "Bookmarks bar",
                    vec![child],
                ),
                other: BookmarkNode::folder(
                    "2",
                    "00000000-0000-4000-a000-000000000002",
                    "Other",
                    vec![],
                ),
                synced: BookmarkNode::folder(
                    "3",
                    "00000000-0000-4000-a000-000000000003",
                    "Mobile",
                    vec![],
                ),
                extra: Default::default(),
            },
            checksum: String::new(),
            checksum_sha256: None,
            sync_metadata: None,
            extra: Default::default(),
        };

        let mut old_link = BookmarkNode::link(
            "4",
            "00000000-0000-4000-a000-000000000004",
            "Old",
            "https://old.example/",
        );
        old_link.date_added = Some("100".to_string());
        old_link
            .extra
            .insert("meta_info".into(), serde_json::json!({"old": true}));
        let baseline = make_file(old_link);

        let mut current = baseline.clone();
        current.roots.bookmark_bar.name = "书签栏".to_string();
        current
            .roots
            .extra
            .insert("edge_root_meta".into(), serde_json::json!("v1"));
        current.roots.bookmark_bar.children[0].date_last_used = Some("200".to_string());

        // User deleted id=4 (old GUID) and added a brand-new link reusing id=4.
        let mut new_link = BookmarkNode::link(
            "4",
            "00000000-0000-4000-a000-000000000099",
            "New",
            "https://new.example/",
        );
        new_link.date_added = Some("300".to_string());
        let staged = make_file(new_link);

        let rebased = rebase_metadata(&baseline, &staged, &current);
        assert_eq!(rebased.roots.bookmark_bar.name, "书签栏");
        assert_eq!(
            rebased.roots.extra.get("edge_root_meta"),
            Some(&serde_json::json!("v1"))
        );
        let child = &rebased.roots.bookmark_bar.children[0];
        assert_eq!(child.guid, "00000000-0000-4000-a000-000000000099");
        assert_eq!(child.date_added.as_deref(), Some("300"));
        assert_eq!(child.date_last_used, None);
        assert!(child.extra.is_empty());
    }
}
