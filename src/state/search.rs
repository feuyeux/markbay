use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowInfo {
    pub id: String,
    pub name: String,
    pub is_folder: bool,
    pub is_root: bool,
    pub url: Option<String>,
    pub date_added: Option<String>,
    pub child_count: usize,
    pub link_count: usize,
    pub parent_id: Option<String>,
    /// Root -> node, inclusive.
    pub path_ids: Vec<String>,
    /// Root -> node, inclusive.
    pub path_names: Vec<String>,
}

impl RowInfo {
    pub fn folder_path_names(&self) -> &[String] {
        if self.is_folder {
            &self.path_names
        } else {
            let end = self.path_names.len().saturating_sub(1);
            &self.path_names[..end]
        }
    }

    pub fn folder_path_text(&self) -> String {
        self.folder_path_names().join(" / ")
    }

    /// Root -> parent, excluding the node itself (for any kind).
    pub fn ancestor_ids(&self) -> &[String] {
        let end = self.path_ids.len().saturating_sub(1);
        &self.path_ids[..end]
    }
}

pub struct TreeIndex {
    pub rows: Vec<RowInfo>,
    pub by_id: HashMap<String, usize>,
    pub folder_children: HashMap<String, Vec<usize>>,
    pub root_folder_indices: Vec<usize>,
}

fn walk_row(
    node: &BookmarkNode,
    parent_id: Option<&str>,
    parent_path_ids: &[String],
    parent_path_names: &[String],
    out: &mut Vec<RowInfo>,
) {
    let mut path_ids = parent_path_ids.to_vec();
    path_ids.push(node.id.clone());
    let mut path_names = parent_path_names.to_vec();
    path_names.push(node.name.clone());
    out.push(RowInfo {
        id: node.id.clone(),
        name: node.name.clone(),
        is_folder: node.is_folder(),
        is_root: parent_id.is_none(),
        url: node.url.clone(),
        date_added: node.date_added.clone(),
        child_count: node.children.len(),
        link_count: node.link_count(),
        parent_id: parent_id.map(str::to_string),
        path_ids: path_ids.clone(),
        path_names: path_names.clone(),
    });
    for child in &node.children {
        walk_row(child, Some(&node.id), &path_ids, &path_names, out);
    }
}

impl TreeIndex {
    pub fn build(file: &BookmarksFile) -> Self {
        let mut rows = Vec::new();
        let roots = [
            &file.roots.bookmark_bar,
            &file.roots.other,
            &file.roots.synced,
        ];
        for root in roots {
            walk_row(root, None, &[], &[], &mut rows);
        }
        let mut by_id = HashMap::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            by_id.insert(row.id.clone(), i);
        }
        let mut folder_children: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            if row.is_folder {
                if let Some(parent) = &row.parent_id {
                    folder_children.entry(parent.clone()).or_default().push(i);
                }
            }
        }
        let root_folder_indices = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_root && r.is_folder)
            .map(|(i, _)| i)
            .collect();
        Self {
            rows,
            by_id,
            folder_children,
            root_folder_indices,
        }
    }

    pub fn row(&self, id: &str) -> Option<&RowInfo> {
        self.by_id.get(id).map(|&i| &self.rows[i])
    }
}

pub fn search_rows(index: &TreeIndex, query: &str) -> Vec<RowInfo> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(i32, RowInfo)> = Vec::new();
    for row in index.rows.iter().filter(|r| !r.is_folder) {
        let name = row.name.to_lowercase();
        let url = row.url.as_deref().unwrap_or("").to_lowercase();
        let path = row.folder_path_names().join(" / ").to_lowercase();
        if !tokens
            .iter()
            .all(|t| name.contains(t) || url.contains(t) || path.contains(t))
        {
            continue;
        }
        let mut score = 0i32;
        for token in &tokens {
            if name.starts_with(token) {
                score += 8;
            } else if name.contains(token) {
                score += 5;
            }
            if url.contains(token) {
                score += 2;
            }
            if path.contains(token) {
                score += 1;
            }
        }
        scored.push((score, row.clone()));
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    scored.into_iter().map(|(_, row)| row).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListKind {
    All,
    Duplicates,
    Empty,
    Folder,
    Search,
}

#[derive(Clone)]
pub struct DupGroupView {
    pub url: String,
    pub rows: Vec<RowInfo>,
}

#[derive(Clone)]
pub struct ListModel {
    pub kind: ListKind,
    /// Entries in display order (duplicate groups flattened).
    pub rows: Vec<RowInfo>,
    pub groups: Vec<DupGroupView>,
    pub query: String,
    pub folder_path_ids: Vec<String>,
    pub folder_path_names: Vec<String>,
}

impl ListModel {
    pub fn build(file: &BookmarksFile, index: &TreeIndex, view: &View, search: &str) -> Self {
        let query = search.trim().to_string();
        if !query.is_empty() {
            let rows = search_rows(index, &query);
            return Self {
                kind: ListKind::Search,
                rows,
                groups: Vec::new(),
                query,
                folder_path_ids: Vec::new(),
                folder_path_names: Vec::new(),
            };
        }
        match view {
            View::Folder(folder_id) => {
                let rows: Vec<RowInfo> = index
                    .rows
                    .iter()
                    .filter(|r| r.parent_id.as_deref() == Some(folder_id.as_str()))
                    .cloned()
                    .collect();
                let (pids, pnames) = index
                    .row(folder_id)
                    .map(|r| (r.path_ids.clone(), r.path_names.clone()))
                    .unwrap_or_default();
                Self {
                    kind: ListKind::Folder,
                    rows,
                    groups: Vec::new(),
                    query,
                    folder_path_ids: pids,
                    folder_path_names: pnames,
                }
            }
            View::Duplicates => {
                let groups: Vec<DupGroupView> = ops::duplicate_groups(file)
                    .into_iter()
                    .filter_map(|group| {
                        let rows: Vec<RowInfo> = group
                            .node_ids
                            .iter()
                            .filter_map(|id| index.row(id).cloned())
                            .collect();
                        if rows.is_empty() {
                            None
                        } else {
                            Some(DupGroupView {
                                url: group.key,
                                rows,
                            })
                        }
                    })
                    .collect();
                let rows = groups.iter().flat_map(|g| g.rows.iter().cloned()).collect();
                Self {
                    kind: ListKind::Duplicates,
                    rows,
                    groups,
                    query,
                    folder_path_ids: Vec::new(),
                    folder_path_names: Vec::new(),
                }
            }
            View::Empty => {
                let rows = ops::empty_folder_ids(file)
                    .iter()
                    .filter_map(|id| index.row(id).cloned())
                    .collect();
                Self {
                    kind: ListKind::Empty,
                    rows,
                    groups: Vec::new(),
                    query,
                    folder_path_ids: Vec::new(),
                    folder_path_names: Vec::new(),
                }
            }
            View::All => {
                let rows = index
                    .rows
                    .iter()
                    .filter(|r| !r.is_folder)
                    .cloned()
                    .collect();
                Self {
                    kind: ListKind::All,
                    rows,
                    groups: Vec::new(),
                    query,
                    folder_path_ids: Vec::new(),
                    folder_path_names: Vec::new(),
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct FolderOption {
    pub id: String,
    pub label: String,
    pub path_ids: Vec<String>,
}

pub fn folder_options(index: &TreeIndex) -> Vec<FolderOption> {
    index
        .rows
        .iter()
        .filter(|r| r.is_folder)
        .map(|r| FolderOption {
            id: r.id.clone(),
            label: r.path_names.join(" / "),
            path_ids: r.path_ids.clone(),
        })
        .collect()
}

#[derive(Clone)]
pub struct SideRow {
    pub row: RowInfo,
    pub depth: usize,
    pub has_subfolders: bool,
    pub expanded: bool,
}

fn push_side(
    index: &TreeIndex,
    row_idx: usize,
    depth: usize,
    expanded: &HashSet<String>,
    out: &mut Vec<SideRow>,
) {
    let row = &index.rows[row_idx];
    let children = index.folder_children.get(&row.id);
    let has_subfolders = children.map(|c| !c.is_empty()).unwrap_or(false);
    let is_open = expanded.contains(&row.id);
    out.push(SideRow {
        row: row.clone(),
        depth,
        has_subfolders,
        expanded: is_open,
    });
    if is_open {
        if let Some(children) = children {
            for &child_idx in children {
                push_side(index, child_idx, depth + 1, expanded, out);
            }
        }
    }
}

pub fn side_rows(index: &TreeIndex, expanded: &HashSet<String>) -> Vec<SideRow> {
    let mut out = Vec::new();
    for &root_idx in &index.root_folder_indices {
        push_side(index, root_idx, 0, expanded, &mut out);
    }
    out
}
