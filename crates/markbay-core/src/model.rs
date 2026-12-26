//! Shared domain model for MarkBay.
//!
//! `BookmarkNode` / `BookmarksFile` are the **lossless in-memory form** of Chromium's
//! `Bookmarks` JSON. Fields that Chromium does not define (Edge's `source`,
//! `show_icon`, `visit_count`, `meta_info`, future fields) are preserved in
//! `extra` maps. The codec is the only place that maps this model to/from
//! Chromium JSON and computes checksums.

use serde_json::{Map, Value};

/// The two Chromium browsers MarkBay manages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Browser {
    Chrome,
    Edge,
}

impl Browser {
    pub const ALL: [Browser; 2] = [Browser::Chrome, Browser::Edge];

    pub fn as_str(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome",
            Browser::Edge => "edge",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Browser::Chrome => "Chrome",
            Browser::Edge => "Edge",
        }
    }
}

/// Chromium bookmark node type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Folder,
    Url,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Folder => "folder",
            NodeKind::Url => "url",
        }
    }
}

/// One bookmark or folder. Unknown persisted fields live in `extra` and are
/// written back verbatim (they are not part of Chromium's checksum).
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkNode {
    pub id: String,
    pub guid: String,
    pub name: String,
    pub kind: NodeKind,
    pub url: Option<String>,
    pub children: Vec<BookmarkNode>,
    pub date_added: Option<String>,
    pub date_modified: Option<String>,
    pub date_last_used: Option<String>,
    pub extra: Map<String, Value>,
}

impl BookmarkNode {
    pub fn folder(
        id: impl Into<String>,
        guid: impl Into<String>,
        name: impl Into<String>,
        children: Vec<BookmarkNode>,
    ) -> Self {
        Self {
            id: id.into(),
            guid: guid.into(),
            name: name.into(),
            kind: NodeKind::Folder,
            url: None,
            children,
            date_added: None,
            date_modified: None,
            date_last_used: None,
            extra: Map::new(),
        }
    }

    pub fn link(
        id: impl Into<String>,
        guid: impl Into<String>,
        name: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            guid: guid.into(),
            name: name.into(),
            kind: NodeKind::Url,
            url: Some(url.into()),
            children: Vec::new(),
            date_added: None,
            date_modified: None,
            date_last_used: None,
            extra: Map::new(),
        }
    }

    pub fn is_folder(&self) -> bool {
        self.kind == NodeKind::Folder
    }

    pub fn is_link(&self) -> bool {
        self.kind == NodeKind::Url
    }

    /// Number of link descendants in this subtree (this node included when it
    /// is a link).
    pub fn link_count(&self) -> usize {
        match self.kind {
            NodeKind::Url => 1,
            NodeKind::Folder => self.children.iter().map(BookmarkNode::link_count).sum(),
        }
    }
}

/// The three permanent roots. Chromium also has a per-root extra field map in
/// case a new root-level field appears; it is preserved.
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarkRoots {
    pub bookmark_bar: BookmarkNode,
    pub other: BookmarkNode,
    pub synced: BookmarkNode,
    pub extra: Map<String, Value>,
}

impl BookmarkRoots {
    /// Roots in Chromium's checksum order.
    pub fn in_order(&self) -> [&BookmarkNode; 3] {
        [&self.bookmark_bar, &self.other, &self.synced]
    }

    /// Roots in Chromium's checksum order, mutably.
    pub fn in_order_mut(&mut self) -> [&mut BookmarkNode; 3] {
        [&mut self.bookmark_bar, &mut self.other, &mut self.synced]
    }

    pub fn get(&self, key: &str) -> Option<&BookmarkNode> {
        match key {
            "bookmark_bar" => Some(&self.bookmark_bar),
            "other" => Some(&self.other),
            "synced" => Some(&self.synced),
            _ => None,
        }
    }
}

/// In-memory form of one Chromium `Bookmarks` file.
///
/// The file's *stored* checksums are kept for diagnostics, but `encode` always
/// recomputes them from the current tree.
#[derive(Debug, Clone, PartialEq)]
pub struct BookmarksFile {
    pub version: i64,
    pub roots: BookmarkRoots,
    pub checksum: String,
    pub checksum_sha256: Option<String>,
    pub sync_metadata: Option<String>,
    pub extra: Map<String, Value>,
}

impl BookmarksFile {
    /// Iterate all roots in Chromium checksum order.
    pub fn roots_in_order(&self) -> [&BookmarkNode; 3] {
        self.roots.in_order()
    }

    /// Count all bookmark nodes (folders + links) across the three roots.
    pub fn node_count(&self) -> usize {
        fn count(node: &BookmarkNode) -> usize {
            1 + node.children.iter().map(count).sum::<usize>()
        }
        self.roots_in_order().iter().map(|n| count(n)).sum()
    }

    /// Count all link nodes across the three roots.
    pub fn link_count(&self) -> usize {
        self.roots_in_order().iter().map(|n| n.link_count()).sum()
    }
}
