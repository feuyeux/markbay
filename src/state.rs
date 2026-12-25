//! UI state and in-memory staged operations for MarkBay's account-first workbench.
//!
//! The browser `Bookmarks` files are only ever written by
//! `markbay_core::service::save_targets`; everything in this module edits
//! per-account staged clones. Tree traversal / URL / copy helpers live in
//! `markbay_core::ops` so the same rules as the service apply here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use markbay_core::accounts::AccountInfo;
use markbay_core::fsutil::BackupInfo;
use markbay_core::guard::{browser_running, quit_browser, BrowserRunning};
use markbay_core::model::{BookmarkNode, BookmarksFile, Browser};
use markbay_core::ops;
use markbay_core::service::{self, LoadedAccount, WorkspaceSnapshot};

use crate::i18n::Lang;

// ---------------------------------------------------------------------------
// Display & formatting helpers
// ---------------------------------------------------------------------------

const AVATAR_PALETTE: [&str; 10] = [
    "#3563eb", "#0d7d6c", "#b45f1c", "#634cd8", "#1d7a55",
    "#b03d69", "#2a6f97", "#8a5a19", "#475569", "#b5443a",
];

fn hash_seed(seed: &str) -> usize {
    let mut hash: u32 = 2166136261;
    for ch in seed.chars() {
        hash ^= ch as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash as usize
}

pub fn account_color(seed: &str) -> &'static str {
    AVATAR_PALETTE[hash_seed(seed) % AVATAR_PALETTE.len()]
}

pub fn avatar_initial(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_string())
}

/// Display name for an account: browser account name, else the profile name,
/// else "本地账号".
pub fn account_display_name(info: &AccountInfo) -> String {
    if let Some(name) = info.account_name.as_deref() {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let profile = info.profile_name.trim();
    if profile.is_empty() {
        "本地账号".to_string()
    } else {
        profile.to_string()
    }
}

pub fn account_label(info: &AccountInfo) -> String {
    format!("{} · {}", info.browser.label(), account_display_name(info))
}

pub fn account_subtitle(info: &AccountInfo) -> String {
    let browser = info.browser.label();
    if let Some(email) = info.email.as_deref() {
        let trimmed = email.trim();
        if !trimmed.is_empty() {
            return format!("{browser} · {trimmed}");
        }
    }
    if info.signed_in {
        format!("{browser} · 已登录")
    } else {
        format!("{browser} · 本地账号")
    }
}

pub fn account_email(info: &AccountInfo) -> String {
    info.email.clone().unwrap_or_default()
}

fn is_root_in_file(file: &BookmarksFile, id: &str) -> bool {
    let roots = [&file.roots.bookmark_bar, &file.roots.other, &file.roots.synced];
    roots.iter().any(|r| r.id == id)
}

/// Offline domain badge: concise 1-3 character brand monogram + semantic CSS tone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteBadge {
    pub label: String,
    pub tone: &'static str,
}

pub fn site_badge(url: &str) -> SiteBadge {
    let host = ops::host_of(url).to_lowercase();
    if host.is_empty() {
        return SiteBadge { label: "?".to_string(), tone: "tone-slate" };
    }

    // Known domain brand recognition (100% offline).
    let known: Option<(&str, &'static str)> = if host == "github.com" || host.ends_with(".github.io") || host == "gist.github.com" {
        Some(("GH", "tone-slate"))
    } else if host == "developer.mozilla.org" || host == "mdn.dev" {
        Some(("MD", "tone-indigo"))
    } else if host.contains("typescriptlang.org") {
        Some(("TS", "tone-sky"))
    } else if host == "react.dev" || host == "reactjs.org" {
        Some(("Re", "tone-cyan"))
    } else if host.contains("rust-lang.org") || host == "crates.io" || host == "docs.rs" {
        Some(("Rs", "tone-orange"))
    } else if host.contains("dioxuslabs.com") {
        Some(("Dx", "tone-teal"))
    } else if host == "tokio.rs" {
        Some(("Tk", "tone-emerald"))
    } else if host.contains("css-tricks.com") {
        Some(("CS", "tone-amber"))
    } else if host.contains("stackoverflow.com") {
        Some(("SO", "tone-orange"))
    } else if host == "youtube.com" || host == "youtu.be" {
        Some(("YT", "tone-rose"))
    } else if host.contains("bilibili.com") {
        Some(("B", "tone-sky"))
    } else if host.contains("zhihu.com") {
        Some(("知", "tone-sky"))
    } else if host.contains("figma.com") {
        Some(("Fg", "tone-violet"))
    } else if host.contains("notion.so") || host.contains("notion.site") {
        Some(("No", "tone-slate"))
    } else if host.contains("linear.app") {
        Some(("Ln", "tone-indigo"))
    } else if host == "x.com" || host == "twitter.com" {
        Some(("X", "tone-slate"))
    } else if host.contains("reddit.com") {
        Some(("Rd", "tone-orange"))
    } else if host.contains("wikipedia.org") {
        Some(("Wi", "tone-slate"))
    } else if host.contains("dribbble.com") {
        Some(("Dr", "tone-rose"))
    } else if host.contains("awwwards.com") {
        Some(("Aw", "tone-violet"))
    } else if host.contains("mobbin.com") {
        Some(("Mb", "tone-indigo"))
    } else if host.contains("sspai.com") {
        Some(("派", "tone-rose"))
    } else if host.contains("feishu.cn") || host.contains("larksuite.com") {
        Some(("飞", "tone-sky"))
    } else if host.contains("openai.com") || host.contains("chatgpt.com") {
        Some(("AI", "tone-emerald"))
    } else if host.contains("anthropic.com") || host.contains("claude.ai") {
        Some(("Cl", "tone-amber"))
    } else if host.contains("npmjs.com") {
        Some(("np", "tone-rose"))
    } else if host.contains("vercel.com") {
        Some(("Vc", "tone-slate"))
    } else if host.contains("cloudflare.com") {
        Some(("CF", "tone-orange"))
    } else if host.contains("google.com") || host.contains("google.dev") {
        Some(("Go", "tone-indigo"))
    } else if host.contains("microsoft.com") || host.contains("learn.microsoft.com") {
        Some(("MS", "tone-sky"))
    } else if host.contains("apple.com") {
        Some(("Ap", "tone-slate"))
    } else if host.contains("juejin.cn") {
        Some(("掘", "tone-sky"))
    } else if host.contains("v2ex.com") {
        Some(("V2", "tone-slate"))
    } else if host.contains("hackernews") || host == "news.ycombinator.com" {
        Some(("HN", "tone-orange"))
    } else {
        None
    };

    if let Some((label, tone)) = known {
        return SiteBadge { label: label.to_string(), tone };
    }

    // Fallback: derive crisp 2-character domain monogram from primary label.
    let parts: Vec<&str> = host.split('.').filter(|s| !s.is_empty()).collect();
    let skip_prefix = ["www", "m", "docs", "doc", "blog", "app", "dev", "en", "zh", "cn", "api", "portal"];
    let core = if parts.len() >= 2 && skip_prefix.contains(&parts[0]) {
        parts[1]
    } else {
        parts.first().copied().unwrap_or(host.as_str())
    };

    let hyphen_parts: Vec<&str> = core.split(['-', '_']).filter(|s| !s.is_empty()).collect();
    let label = if hyphen_parts.len() >= 2 {
        let a = hyphen_parts[0].chars().find(|c| c.is_alphanumeric());
        let b = hyphen_parts[1].chars().find(|c| c.is_alphanumeric());
        match (a, b) {
            (Some(c1), Some(c2)) => format!("{}{}", c1.to_uppercase(), c2.to_uppercase()),
            (Some(c1), None) => c1.to_uppercase().collect(),
            _ => "?".to_string(),
        }
    } else {
        let mut chars = core.chars().filter(|c| c.is_alphanumeric());
        match (chars.next(), chars.next()) {
            (Some(c1), Some(c2)) => format!("{}{}", c1.to_uppercase(), c2.to_lowercase()),
            (Some(c1), None) => c1.to_uppercase().collect(),
            _ => "?".to_string(),
        }
    };

    const TONES: [&str; 8] = [
        "tone-indigo",
        "tone-teal",
        "tone-amber",
        "tone-violet",
        "tone-emerald",
        "tone-rose",
        "tone-sky",
        "tone-orange",
    ];
    SiteBadge { label, tone: TONES[hash_seed(&host) % TONES.len()] }
}

/// Split `text` into `(segment, is_highlighted)` pairs for case-insensitive
/// multi-token search highlighting (Unicode-safe).
pub fn highlight_segments(text: &str, query: &str) -> Vec<(String, bool)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() || text.is_empty() {
        return vec![(text.to_string(), false)];
    }

    let chars: Vec<char> = text.chars().collect();
    let lower_chars: Vec<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    // Only highlight via direct char index when lowercase preserves length (true
    // for all ASCII & CJK and almost all Unicode; safe fallback otherwise).
    if lower_chars.len() != chars.len() {
        return vec![(text.to_string(), false)];
    }

    let mut marks = vec![false; chars.len()];
    for token in &tokens {
        let needle: Vec<char> = token.chars().collect();
        if needle.is_empty() || needle.len() > lower_chars.len() {
            continue;
        }
        for i in 0..=(lower_chars.len() - needle.len()) {
            if lower_chars[i..i + needle.len()] == needle[..] {
                for m in &mut marks[i..i + needle.len()] {
                    *m = true;
                }
            }
        }
    }

    let mut out: Vec<(String, bool)> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let cur = marks[start];
        let mut end = start + 1;
        while end < chars.len() && marks[end] == cur {
            end += 1;
        }
        let seg: String = chars[start..end].iter().collect();
        out.push((seg, cur));
        start = end;
    }
    out
}

/// Convert Chromium's microseconds-since-1601-01-01 timestamp into `YYYY-MM-DD`.
pub fn format_chromium_date(raw: Option<&str>) -> Option<String> {
    let micros: i64 = raw?.trim().parse().ok()?;
    if micros <= 0 {
        return None;
    }
    const WINDOWS_TO_UNIX_SECS: i64 = 11_644_473_600;
    let unix_secs = (micros / 1_000_000) - WINDOWS_TO_UNIX_SECS;
    if !(946_684_800..=4_102_444_800).contains(&unix_secs) {
        // Outside 2000-01-01 .. 2100-01-01: omit synthetic/invalid dates.
        return None;
    }
    // Howard Hinnant's civil_from_days algorithm (UTC).
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    Some(format!("{year:04}-{m:02}-{d:02}"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn js_focus_root() -> String {
    "setTimeout(() => document.getElementById('app-root')?.focus({preventScroll:true}), 35);".to_string()
}

fn js_focus_search() -> String {
    "setTimeout(() => { const el = document.getElementById('search-input'); if (el) { el.focus(); el.select(); } }, 25);".to_string()
}

fn js_focus_rename() -> String {
    "(function(){ let n=0; const t=setInterval(() => { const el=document.querySelector('.rename-input'); if (el) { el.focus(); el.select(); el.scrollIntoView({block:'nearest'}); clearInterval(t); } if (++n > 40) clearInterval(t); }, 30); })();".to_string()
}

fn js_focus_modal() -> String {
    "(function(){ let n=0; const t=setInterval(() => { const el=document.querySelector('.modal [autofocus]'); if (el) { el.focus(); try { if (el.select) el.select(); } catch (_) {} clearInterval(t); } if (++n > 40) clearInterval(t); }, 30); })();".to_string()
}

fn js_scroll_top() -> String {
    "setTimeout(() => { const el = document.getElementById('list-scroll'); if (el) el.scrollTop = 0; }, 25);".to_string()
}

fn js_scroll_bottom() -> String {
    "setTimeout(() => { const el = document.getElementById('list-scroll'); if (el) el.scrollTop = el.scrollHeight; }, 55);".to_string()
}

fn js_scroll_focus() -> String {
    "setTimeout(() => { const el = document.querySelector('.row.focused'); if (el) el.scrollIntoView({block:'nearest'}); }, 35);".to_string()
}

fn js_copy_clipboard(text: &str) -> String {
    let json = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "(function(){{ const t={json}; if(navigator.clipboard&&navigator.clipboard.writeText){{ navigator.clipboard.writeText(t).catch(()=>{{}}); }} else {{ const a=document.createElement('textarea'); a.value=t; a.style.position='fixed'; a.style.opacity='0'; document.body.appendChild(a); a.select(); try{{document.execCommand('copy');}}catch(_){{}} a.remove(); }} }})();"
    )
}

// ---------------------------------------------------------------------------
// Tree index / row info / list models
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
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
        let roots = [&file.roots.bookmark_bar, &file.roots.other, &file.roots.synced];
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
        Self { rows, by_id, folder_children, root_folder_indices }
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
                            Some(DupGroupView { url: group.key, rows })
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
                let rows = index.rows.iter().filter(|r| !r.is_folder).cloned().collect();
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

fn push_side(index: &TreeIndex, row_idx: usize, depth: usize, expanded: &HashSet<String>, out: &mut Vec<SideRow>) {
    let row = &index.rows[row_idx];
    let children = index.folder_children.get(&row.id);
    let has_subfolders = children.map(|c| !c.is_empty()).unwrap_or(false);
    let is_open = expanded.contains(&row.id);
    out.push(SideRow { row: row.clone(), depth, has_subfolders, expanded: is_open });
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

// ---------------------------------------------------------------------------
// Preferences, account state, dialogs & drag-drop models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Comfortable,
    Compact,
}

impl Density {
    pub fn as_str(self) -> &'static str {
        match self {
            Density::Comfortable => "comfortable",
            Density::Compact => "compact",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RailFilter {
    All,
    Browser(Browser),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    All,
    Duplicates,
    Empty,
    Folder(String),
}

#[derive(Clone)]
pub struct AccountState {
    pub loaded: LoadedAccount,
    pub staged: Option<BookmarksFile>,
    pub dirty: usize,
    pub view: View,
    pub expanded: HashSet<String>,
}

impl AccountState {
    pub fn new(loaded: LoadedAccount) -> Self {
        let staged = loaded.file.clone();
        let mut expanded = HashSet::new();
        if let Some(file) = &staged {
            expanded.insert(file.roots.bookmark_bar.id.clone());
        }
        Self { loaded, staged, dirty: 0, view: View::All, expanded }
    }

    pub fn id(&self) -> &str {
        &self.loaded.info.id
    }

    pub fn editable(&self) -> bool {
        !self.loaded.read_only && self.staged.is_some()
    }

    pub fn link_count(&self) -> usize {
        self.staged.as_ref().map(|f| f.link_count()).unwrap_or(0)
    }

    pub fn display_name(&self) -> String {
        account_display_name(&self.loaded.info)
    }

    pub fn label(&self) -> String {
        account_label(&self.loaded.info)
    }

    pub fn subtitle(&self) -> String {
        account_subtitle(&self.loaded.info)
    }
}

#[derive(Clone)]
struct AcctSnap {
    file: BookmarksFile,
    dirty: usize,
}

#[derive(Clone)]
pub struct HistEntry {
    before: Vec<(String, AcctSnap)>,
    after: Vec<(String, AcctSnap)>,
}

#[derive(Clone)]
pub struct RenameState {
    pub id: String,
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Error,
    Success,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastAction {
    Undo,
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub kind: ToastKind,
    pub action: Option<ToastAction>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropPosition {
    Before,
    Inside,
    After,
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub ids: Vec<String>,
    pub hover: Option<(String, DropPosition)>,
}

#[derive(Clone)]
pub struct CopyTarget {
    pub account_id: String,
    pub checked: bool,
    pub folder_id: String,
}

#[derive(Clone)]
pub struct CopyDialog {
    pub source_account: String,
    pub source_ids: Vec<String>,
    pub targets: Vec<CopyTarget>,
    pub filter: String,
}

#[derive(Clone)]
pub struct CopyTargetView {
    pub account_id: String,
    pub label: String,
    pub display_name: String,
    pub email: String,
    pub browser: Browser,
    pub avatar_color: &'static str,
    pub avatar_initial: String,
    pub link_count: usize,
    pub checked: bool,
    pub folder_id: String,
    pub running: bool,
    pub added: usize,
    pub skipped: usize,
    pub valid_folder: bool,
    pub options: Vec<FolderOption>,
}

#[derive(Clone)]
pub struct MoveDialog {
    pub account_id: String,
    pub ids: Vec<String>,
    pub target_folder_id: String,
    pub options: Vec<FolderOption>,
}

#[derive(Clone)]
pub struct NewBookmarkDialog {
    pub folder_id: String,
    pub options: Vec<FolderOption>,
    pub title: String,
    pub url: String,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct EditBookmarkDialog {
    pub id: String,
    pub title: String,
    pub url: String,
    pub folder_path: String,
    pub added_date: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct SaveDialog {
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct SavedOutcomeView {
    pub account_id: String,
    pub label: String,
    pub ok: bool,
    pub rebased: bool,
    pub error: Option<String>,
    pub backup_path: Option<String>,
}

#[derive(Clone)]
pub struct SavedDialog {
    pub total_items: usize,
    pub outcomes: Vec<SavedOutcomeView>,
    pub all_ok: bool,
}

#[derive(Clone)]
pub struct BackupsDialog {
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct AccountSwitcherDialog {
    pub query: String,
    pub focused: usize,
    pub browser_filter: Option<Browser>,
}

#[derive(Clone)]
pub struct ConfirmDialog {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
    pub quitting: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum ConfirmAction {
    ReloadWorkspace,
    QuitBrowser { browser: Browser, return_to_save: bool },
    DiscardAccount(String),
}

#[derive(Clone)]
pub enum Modal {
    Copy(CopyDialog),
    Move(MoveDialog),
    NewBookmark(NewBookmarkDialog),
    EditBookmark(EditBookmarkDialog),
    Save(SaveDialog),
    Saved(SavedDialog),
    Backups(BackupsDialog),
    AccountSwitcher(AccountSwitcherDialog),
    Help,
    Confirm(ConfirmDialog),
}

impl Modal {
    pub fn is_save_like(&self) -> bool {
        matches!(self, Modal::Save(_) | Modal::Copy(_) | Modal::Confirm(_))
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MenuKind {
    New,
    Row,
    Folder(String),
    BrowserStatus,
    Language,
    TopMore,
}

#[derive(Clone)]
pub struct MenuState {
    pub kind: MenuKind,
    pub x: f64,
    pub y: f64,
}

/// Everything the desktop workbench needs. One `Signal<AppState>` owns all of
/// it; the UI is a pure function of this state.
pub struct AppState {
    pub accounts: Vec<AccountState>,
    pub current: String,
    /// Rail filter: All (default), Chrome, or Edge.
    pub rail_filter: RailFilter,
    /// Last selected account id per browser, so browser filter switching restores context.
    tab_memory: HashMap<Browser, String>,
    pub hide_empty_accounts: bool,
    pub theme: Theme,
    pub density: Density,
    pub lang: Lang,
    pub search: String,
    pub selection: HashSet<String>,
    pub focus: Option<usize>,
    pub last_click: Option<usize>,
    pub renaming: Option<RenameState>,
    pub modal: Option<Modal>,
    pub menu: Option<MenuState>,
    pub drag: Option<DragState>,
    pub running: BrowserRunning,
    pub data_dir: PathBuf,
    pub warnings: Vec<String>,
    pub warnings_dismissed: bool,
    pub history: Vec<HistEntry>,
    pub future: Vec<HistEntry>,
    pub toast: Option<Toast>,
    pub toast_expires: Option<Instant>,
    pub toast_seq: u64,
    pub backups: Vec<BackupInfo>,
    pub backups_error: Option<String>,
    pub search_focused: bool,
    pub fx_tick: u64,
    pub fx_js: String,
}

impl AppState {
    pub fn load() -> Self {
        let snapshot = service::load_workspace();
        Self::from_snapshot(snapshot)
    }

    pub fn from_snapshot(snapshot: WorkspaceSnapshot) -> Self {
        let accounts: Vec<AccountState> = snapshot
            .accounts
            .into_iter()
            .map(AccountState::new)
            .collect();
        let current = accounts.first().map(|a| a.id().to_string()).unwrap_or_default();
        let mut tab_memory = HashMap::new();
        for account in &accounts {
            tab_memory
                .entry(account.loaded.info.browser)
                .or_insert_with(|| account.id().to_string());
        }
        let (backups, backups_error) = match service::list_backups(&snapshot.data_dir) {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err)),
        };
        let mut state = Self {
            accounts,
            current,
            rail_filter: RailFilter::All,
            tab_memory,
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
            running: snapshot.running,
            data_dir: snapshot.data_dir,
            warnings: snapshot.warnings,
            warnings_dismissed: false,
            history: Vec::new(),
            future: Vec::new(),
            toast: None,
            toast_expires: None,
            toast_seq: 0,
            backups,
            backups_error,
            search_focused: false,
            fx_tick: 0,
            fx_js: String::new(),
        };
        state.ensure_expanded_for_view();
        state
    }

    // -- reactive side effects & preferences -----------------------------------

    pub fn after_render_js(&mut self, js: impl Into<String>) {
        self.fx_tick = self.fx_tick.wrapping_add(1);
        self.fx_js = js.into();
    }

    pub fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        };
        let t = self.theme.as_str();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-theme', '{t}'); }} catch (_) {{}}"
        ));
    }

    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    pub fn toggle_density(&mut self) {
        self.density = match self.density {
            Density::Comfortable => Density::Compact,
            Density::Compact => Density::Comfortable,
        };
        let d = self.density.as_str();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-density', '{d}'); }} catch (_) {{}}"
        ));
    }

    pub fn set_density(&mut self, density: Density) {
        self.density = density;
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        let code = lang.as_str();
        let title = lang.doc_title();
        self.after_render_js(format!(
            "try {{ localStorage.setItem('markbay-lang', '{code}'); }} catch (_) {{}} document.title = '{title}';"
        ));
    }

    pub fn set_lang_silent(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn toggle_hide_empty_accounts(&mut self) {
        self.hide_empty_accounts = !self.hide_empty_accounts;
    }

    // -- account accessors -----------------------------------------------------

    pub fn current_index(&self) -> Option<usize> {
        self.accounts.iter().position(|a| a.id() == self.current)
    }

    pub fn current_account(&self) -> Option<&AccountState> {
        self.current_index().map(|i| &self.accounts[i])
    }

    fn account_idx(&self, id: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.id() == id)
    }

    pub fn dirty_total(&self) -> usize {
        self.accounts.iter().map(|a| a.dirty).sum()
    }

    pub fn changed_accounts(&self) -> Vec<(usize, usize)> {
        self.accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| a.dirty > 0)
            .map(|(i, a)| (i, a.dirty))
            .collect()
    }

    pub fn empty_account_count(&self) -> usize {
        self.accounts
            .iter()
            .filter(|a| a.link_count() == 0 && a.dirty == 0 && a.id() != self.current)
            .count()
    }

    pub fn rail_visible_accounts(&self) -> Vec<&AccountState> {
        self.accounts
            .iter()
            .filter(|a| match self.rail_filter {
                RailFilter::All => true,
                RailFilter::Browser(b) => a.loaded.info.browser == b,
            })
            .filter(|a| {
                !self.hide_empty_accounts
                    || a.link_count() > 0
                    || a.dirty > 0
                    || a.id() == self.current
            })
            .collect()
    }

    pub fn switcher_matches(&self, dialog: &AccountSwitcherDialog) -> Vec<&AccountState> {
        let tokens: Vec<String> = dialog
            .query
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        self.accounts
            .iter()
            .filter(|a| {
                dialog
                    .browser_filter
                    .map(|b| a.loaded.info.browser == b)
                    .unwrap_or(true)
            })
            .filter(|a| {
                if tokens.is_empty() {
                    return true;
                }
                let hay = format!(
                    "{} {} {} {}",
                    a.display_name().to_lowercase(),
                    a.loaded.info.profile_name.to_lowercase(),
                    account_email(&a.loaded.info).to_lowercase(),
                    a.loaded.info.browser.label().to_lowercase(),
                );
                tokens.iter().all(|t| hay.contains(t))
            })
            .collect()
    }

    pub fn backup_account_match(&self, backup: &BackupInfo) -> Option<&AccountState> {
        self.accounts
            .iter()
            .find(|a| same_path(&a.loaded.info.bookmarks_path, &backup.source_path))
    }

    pub fn current_visible(&self) -> Option<(TreeIndex, ListModel)> {
        let account = self.current_account()?;
        let file = account.staged.as_ref()?;
        let index = TreeIndex::build(file);
        let model = ListModel::build(file, &index, &account.view, &self.search);
        Some((index, model))
    }

    pub fn visible_rows(&self) -> Option<Vec<RowInfo>> {
        self.current_visible().map(|(_, model)| model.rows)
    }

    pub fn current_read_only(&self) -> bool {
        self.current_account().map(|a| a.loaded.read_only).unwrap_or(false)
    }

    pub fn current_folder_view(&self) -> Option<String> {
        if !self.search.trim().is_empty() {
            return None;
        }
        let account = self.current_account()?;
        match &account.view {
            View::Folder(id) => Some(id.clone()),
            _ => None,
        }
    }

    fn ensure_editable_current(&mut self) -> bool {
        let Some(account) = self.current_account() else {
            return false;
        };
        if !account.editable() {
            let msg = if account.staged.is_none() {
                "这个账号目前无法编辑，请先重新扫描账号或检查账号状态。"
            } else {
                "当前账号为只读，无法进行此操作。"
            };
            self.show_toast(msg, ToastKind::Error, None);
            return false;
        }
        true
    }

    fn ensure_view_valid(&mut self) {
        let Some(i) = self.current_index() else { return };
        let view = self.accounts[i].view.clone();
        if let View::Folder(folder_id) = view {
            let valid = self.accounts[i]
                .staged
                .as_ref()
                .and_then(|file| ops::find_folder(file, &folder_id))
                .is_some();
            if !valid {
                self.accounts[i].view = View::All;
            }
        }
    }

    fn ensure_expanded_for_view(&mut self) {
        let Some(i) = self.current_index() else { return };
        let folder_id = match &self.accounts[i].view {
            View::Folder(id) => Some(id.clone()),
            _ => None,
        };
        if let Some(folder_id) = folder_id {
            self.expand_folder(&folder_id);
        }
    }

    fn expand_folder(&mut self, folder_id: &str) {
        let Some(i) = self.current_index() else { return };
        let path_ids: Vec<String> = self.accounts[i]
            .staged
            .as_ref()
            .map(TreeIndex::build)
            .and_then(|idx| idx.row(folder_id).map(|r| r.path_ids.clone()))
            .unwrap_or_default();
        let account = &mut self.accounts[i];
        for id in path_ids {
            account.expanded.insert(id);
        }
    }

    pub fn toggle_expanded(&mut self, folder_id: &str) {
        let Some(i) = self.current_index() else { return };
        let account = &mut self.accounts[i];
        if !account.expanded.remove(folder_id) {
            account.expanded.insert(folder_id.to_string());
        }
    }

    // -- toast / menu / modal helpers -----------------------------------------

    pub fn show_toast(&mut self, text: impl Into<String>, kind: ToastKind, action: Option<ToastAction>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let ms = if action.is_some() { 5200 } else { 3200 };
        self.toast = Some(Toast { id: self.toast_seq, text: text.into(), kind, action });
        self.toast_expires = Some(Instant::now() + Duration::from_millis(ms));
    }

    pub fn expire_toast_if_needed(&mut self) {
        if let Some(expires) = self.toast_expires {
            if Instant::now() >= expires {
                self.toast = None;
                self.toast_expires = None;
            }
        }
    }

    pub fn close_toast(&mut self) {
        self.toast = None;
        self.toast_expires = None;
    }

    pub fn toast_action(&mut self) {
        let action = self.toast.as_ref().and_then(|t| t.action);
        self.close_toast();
        match action {
            Some(ToastAction::Undo) => self.undo(),
            None => {}
        }
    }

    pub fn close_modal(&mut self) {
        if matches!(&self.modal, Some(Modal::Confirm(d)) if d.quitting) {
            return;
        }
        self.modal = None;
        self.after_render_js(js_focus_root());
    }

    pub fn set_confirm_quitting(&mut self, quitting: bool) {
        if let Some(Modal::Confirm(dialog)) = self.modal.as_mut() {
            dialog.quitting = quitting;
        }
    }

    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    pub fn open_help(&mut self) {
        self.modal = Some(Modal::Help);
        self.menu = None;
        self.after_render_js(js_focus_modal());
    }

    pub fn open_account_switcher(&mut self) {
        self.menu = None;
        self.renaming = None;
        let current_pos = self.current_index().unwrap_or(0);
        self.modal = Some(Modal::AccountSwitcher(AccountSwitcherDialog {
            query: String::new(),
            focused: current_pos,
            browser_filter: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn switcher_set_query(&mut self, query: String) {
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.query = query;
            d.focused = 0;
        }
    }

    pub fn switcher_set_browser(&mut self, browser: Option<Browser>) {
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.browser_filter = browser;
            d.focused = 0;
        }
    }

    pub fn switcher_move(&mut self, delta: i32) {
        let Some(Modal::AccountSwitcher(dialog)) = self.modal.clone() else { return };
        let count = self.switcher_matches(&dialog).len();
        if count == 0 {
            return;
        }
        let next = (dialog.focused as i32 + delta).rem_euclid(count as i32) as usize;
        if let Some(Modal::AccountSwitcher(d)) = self.modal.as_mut() {
            d.focused = next;
        }
    }

    pub fn switcher_confirm(&mut self) {
        let Some(Modal::AccountSwitcher(dialog)) = self.modal.clone() else { return };
        let matches = self.switcher_matches(&dialog);
        let chosen = matches
            .get(dialog.focused)
            .or_else(|| matches.first())
            .map(|a| a.id().to_string());
        if let Some(id) = chosen {
            self.modal = None;
            self.switch_account(&id);
            self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_root()));
        }
    }

    /// Re-run the real process guard right now and tell the user what it saw.
    pub fn recheck_running(&mut self) {
        let running = browser_running();
        self.running = running;
        let msg = format!(
            "Chrome {} · Edge {}",
            if running.chrome { "运行中" } else { "已退出，可保存" },
            if running.edge { "运行中" } else { "已退出，可保存" }
        );
        self.show_toast(msg, ToastKind::Info, None);
    }

    /// Quit browser via confirmation dialog (real process exit, not just hiding).
    pub fn request_quit_browser(&mut self, browser: Browser, return_to_save: bool) {
        let name = browser.label();
        self.menu = None;
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: format!("退出 {name}？"),
            body: format!(
                "会先向 {name} 窗口发送正常关闭请求（等同于点击窗口右上角 ×），让浏览器自行保存并退出；若 4 秒后仍有后台驻留进程未退出，将清理残留后台进程，确保收藏夹文件不再被覆盖。网页中未提交的表单内容可能会丢失。"
            ),
            confirm_label: format!("确认退出 {name}"),
            action: ConfirmAction::QuitBrowser { browser, return_to_save },
            quitting: false,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn finish_quit_browser(
        &mut self,
        browser: Browser,
        return_to_save: bool,
        result: Result<String, String>,
        running: BrowserRunning,
    ) {
        self.modal = None;
        self.running = running;
        match result {
            Ok(msg) if !self.running.is_running(browser) => {
                self.show_toast(msg, ToastKind::Success, None);
            }
            Ok(msg) | Err(msg) => self.show_toast(msg, ToastKind::Error, None),
        }
        if return_to_save && self.dirty_total() > 0 {
            self.modal = Some(Modal::Save(SaveDialog { error: None }));
            self.after_render_js(js_focus_modal());
        } else {
            self.after_render_js(js_focus_root());
        }
    }

    pub fn quit_browser_now(&mut self, browser: Browser, return_to_save: bool) {
        let result = quit_browser(browser);
        let running = browser_running();
        self.finish_quit_browser(browser, return_to_save, result, running);
    }

    pub fn request_discard_account(&mut self, account_id: &str) {
        let Some(i) = self.account_idx(account_id) else { return };
        let dirty = self.accounts[i].dirty;
        if dirty == 0 {
            return;
        }
        let label = self.accounts[i].label();
        self.menu = None;
        self.modal = Some(Modal::Confirm(ConfirmDialog {
            title: format!("放弃 {label} 的未保存更改？"),
            body: format!("将把该账号的 {dirty} 项未保存更改还原为上次读取/保存时的状态。此操作仍可用 Ctrl+Z 撤销。"),
            confirm_label: "放弃更改".to_string(),
            action: ConfirmAction::DiscardAccount(account_id.to_string()),
            quitting: false,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn discard_account_now(&mut self, account_id: &str) {
        let Some(i) = self.account_idx(account_id) else {
            self.modal = None;
            return;
        };
        let Some(orig) = self.accounts[i].loaded.file.clone() else {
            self.modal = None;
            return;
        };
        let Some(before) = self.snap_at(i) else {
            self.modal = None;
            return;
        };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(orig);
        self.accounts[i].dirty = 0;
        let Some(after) = self.snap_at(i) else { return };
        self.push_history(vec![(account_id.to_string(), before)], vec![(account_id.to_string(), after)]);
        self.modal = None;
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.ensure_view_valid();
        self.after_render_js(js_focus_root());
        self.show_toast(
            format!("已还原 {label} 的未保存更改。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }

    // -- navigation ------------------------------------------------------------

    fn sync_tab_to_current(&mut self) {
        if let Some(browser) = self
            .accounts
            .iter()
            .find(|a| a.id() == self.current)
            .map(|a| a.loaded.info.browser)
        {
            self.tab_memory.insert(browser, self.current.clone());
            if let RailFilter::Browser(b) = self.rail_filter {
                if b != browser {
                    self.rail_filter = RailFilter::Browser(browser);
                }
            }
        }
    }

    pub fn set_rail_filter(&mut self, filter: RailFilter) {
        if self.rail_filter == filter {
            return;
        }
        self.rail_filter = filter;
        if let RailFilter::Browser(browser) = filter {
            let cur_matches = self
                .current_account()
                .map(|a| a.loaded.info.browser == browser)
                .unwrap_or(false);
            if !cur_matches {
                let remembered = self
                    .tab_memory
                    .get(&browser)
                    .cloned()
                    .filter(|id| {
                        self.accounts
                            .iter()
                            .any(|a| a.id() == id && a.loaded.info.browser == browser)
                    });
                let target = remembered.or_else(|| {
                    self.accounts
                        .iter()
                        .find(|a| a.loaded.info.browser == browser)
                        .map(|a| a.id().to_string())
                });
                if let Some(id) = target {
                    self.switch_account(&id);
                }
            }
        }
    }

    pub fn switch_account(&mut self, id: &str) {
        let Some(browser) = self
            .accounts
            .iter()
            .find(|a| a.id() == id)
            .map(|a| a.loaded.info.browser)
        else {
            return;
        };
        self.tab_memory.insert(browser, id.to_string());
        if let RailFilter::Browser(b) = self.rail_filter {
            if b != browser {
                self.rail_filter = RailFilter::All;
            }
        }
        if id == self.current {
            return;
        }
        self.current = id.to_string();
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.close_toast();
        self.ensure_view_valid();
        self.ensure_expanded_for_view();
        self.after_render_js(js_scroll_top());
    }

    fn reset_for_view_change(&mut self) {
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.close_toast();
    }

    pub fn navigate_smart(&mut self, view: View) {
        let Some(i) = self.current_index() else { return };
        self.reset_for_view_change();
        self.accounts[i].view = view;
        self.after_render_js(js_scroll_top());
    }

    pub fn navigate_folder(&mut self, id: &str) {
        let Some(i) = self.current_index() else { return };
        let valid = self.accounts[i]
            .staged
            .as_ref()
            .and_then(|file| ops::find_folder(file, id))
            .is_some();
        if !valid {
            return;
        }
        self.reset_for_view_change();
        self.accounts[i].view = View::Folder(id.to_string());
        self.expand_folder(id);
        self.after_render_js(js_scroll_top());
    }

    /// Jump to the parent folder of `node_id` and highlight/focus that node.
    pub fn reveal_in_folder(&mut self, node_id: &str) {
        let Some(i) = self.current_index() else { return };
        let target_folder = self.accounts[i]
            .staged
            .as_ref()
            .map(TreeIndex::build)
            .and_then(|idx| idx.row(node_id).and_then(|r| r.parent_id.clone()));
        let Some(folder_id) = target_folder else { return };
        self.reset_for_view_change();
        self.accounts[i].view = View::Folder(folder_id.clone());
        self.expand_folder(&folder_id);
        if let Some(rows) = self.visible_rows() {
            if let Some(pos) = rows.iter().position(|r| r.id == node_id) {
                self.selection.insert(node_id.to_string());
                self.focus = Some(pos);
                self.last_click = Some(pos);
            }
        }
        self.after_render_js(js_scroll_focus());
    }

    pub fn set_search(&mut self, query: String) {
        if self.search == query {
            return;
        }
        self.search = query;
        self.selection.clear();
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.close_toast();
        let has_hits = !self.search.trim().is_empty()
            && self.visible_rows().map(|r| !r.is_empty()).unwrap_or(false);
        self.focus = if has_hits { Some(0) } else { None };
        self.after_render_js(js_scroll_top());
    }

    pub fn clear_search(&mut self) {
        self.search.clear();
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_search()));
    }

    pub fn focus_search(&mut self) {
        self.menu = None;
        self.after_render_js(js_focus_search());
    }

    // -- selection / focus / clipboard ----------------------------------------

    pub fn top_selected(&self) -> Vec<RowInfo> {
        let Some((index, _)) = self.current_visible() else {
            return Vec::new();
        };
        let selected: HashSet<&str> = self.selection.iter().map(String::as_str).collect();
        index
            .rows
            .iter()
            .filter(|row| {
                if !selected.contains(row.id.as_str()) || row.is_root || row.parent_id.is_none() {
                    return false;
                }
                row.ancestor_ids()
                    .iter()
                    .all(|ancestor| !selected.contains(ancestor.as_str()))
            })
            .cloned()
            .collect()
    }

    pub fn row_click(&mut self, id: &str, ctrl: bool, shift: bool) {
        let Some(rows) = self.visible_rows() else { return };
        let Some(pos) = rows.iter().position(|r| r.id == id) else { return };
        if shift {
            if let Some(last) = self.last_click {
                if last < rows.len() {
                    let (start, end) = if last <= pos { (last, pos) } else { (pos, last) };
                    if !ctrl {
                        self.selection.clear();
                    }
                    for row in &rows[start..=end] {
                        self.selection.insert(row.id.clone());
                    }
                }
            } else {
                self.selection.clear();
                self.selection.insert(id.to_string());
            }
        } else if ctrl {
            if !self.selection.remove(id) {
                self.selection.insert(id.to_string());
            }
        } else {
            self.selection.clear();
            self.selection.insert(id.to_string());
        }
        self.focus = Some(pos);
        self.last_click = Some(pos);
        self.renaming = None;
        self.menu = None;
    }

    pub fn toggle_check(&mut self, id: &str, idx: usize) {
        if !self.selection.remove(id) {
            self.selection.insert(id.to_string());
        }
        self.focus = Some(idx);
        self.last_click = Some(idx);
        self.menu = None;
    }

    pub fn select_all(&mut self) {
        let Some(rows) = self.visible_rows() else { return };
        self.selection = rows.iter().map(|r| r.id.clone()).collect();
        if !rows.is_empty() {
            self.focus = Some(rows.len() - 1);
            self.last_click = Some(rows.len() - 1);
        }
    }

    pub fn toggle_select_all(&mut self) {
        let Some(rows) = self.visible_rows() else { return };
        if rows.is_empty() {
            return;
        }
        let all_selected = rows.iter().all(|r| self.selection.contains(&r.id));
        if all_selected {
            self.clear_selection();
        } else {
            self.select_all();
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        if self.toast.as_ref().map(|t| t.action.is_none()).unwrap_or(false) {
            self.close_toast();
        }
    }

    /// In Duplicates view: toggle selection of all extra copies (keeping the 1st
    /// copy in every group) for user review. Never auto-deletes.
    pub fn select_duplicate_extras(&mut self) {
        let Some((_, model)) = self.current_visible() else { return };
        if model.kind != ListKind::Duplicates || model.groups.is_empty() {
            return;
        }
        let extra_ids: Vec<String> = model
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().skip(1).map(|r| r.id.clone()))
            .collect();
        if extra_ids.is_empty() {
            return;
        }
        let all_already = extra_ids.iter().all(|id| self.selection.contains(id));
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        if all_already {
            self.close_toast();
            return;
        }
        let count = extra_ids.len();
        for id in extra_ids {
            self.selection.insert(id);
        }
        self.show_toast(
            format!("已勾选 {count} 条多余重复书签（每组保留第 1 条），核对后可点击删除。"),
            ToastKind::Info,
            None,
        );
    }

    /// Select all extra copies (keeping the first) inside one duplicate group.
    pub fn select_group_extras(&mut self, canonical_url: &str) {
        let Some((_, model)) = self.current_visible() else { return };
        if model.kind != ListKind::Duplicates {
            return;
        }
        let Some(group) = model.groups.iter().find(|g| g.url == canonical_url) else { return };
        let extras: Vec<&str> = group.rows.iter().skip(1).map(|r| r.id.as_str()).collect();
        let all_checked = !extras.is_empty() && extras.iter().all(|id| self.selection.contains(*id));
        if all_checked {
            for id in extras {
                self.selection.remove(id);
            }
        } else {
            for id in extras {
                self.selection.insert(id.to_string());
            }
        }
    }

    pub fn toggle_focus_selection(&mut self) {
        let Some(rows) = self.visible_rows() else { return };
        let Some(idx) = self.focus else { return };
        let Some(row) = rows.get(idx) else { return };
        if !self.selection.remove(&row.id) {
            self.selection.insert(row.id.clone());
        }
        self.last_click = Some(idx);
    }

    pub fn move_focus(&mut self, delta: i32) {
        let Some(rows) = self.visible_rows() else { return };
        if rows.is_empty() {
            return;
        }
        let last = rows.len() as i32 - 1;
        let next = match self.focus {
            None => {
                if delta >= 0 { 0 } else { last }
            }
            Some(cur) => (cur as i32 + delta).clamp(0, last),
        } as usize;
        self.focus = Some(next);
        self.after_render_js(js_scroll_focus());
    }

    /// `Shift+ArrowUp` / `Shift+ArrowDown` range selection extension.
    pub fn move_focus_extend(&mut self, delta: i32) {
        let Some(rows) = self.visible_rows() else { return };
        if rows.is_empty() {
            return;
        }
        let last = rows.len() as i32 - 1;
        let cur = self.focus.unwrap_or(0);
        let anchor = self.last_click.unwrap_or(cur).min(rows.len() - 1);
        let next = (cur as i32 + delta).clamp(0, last) as usize;
        let (start, end) = if anchor <= next { (anchor, next) } else { (next, anchor) };
        self.selection.clear();
        for row in &rows[start..=end] {
            self.selection.insert(row.id.clone());
        }
        self.focus = Some(next);
        self.last_click = Some(anchor);
        self.after_render_js(js_scroll_focus());
    }

    pub fn copy_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        self.after_render_js(js_copy_clipboard(trimmed));
        self.show_toast("已复制网址到剪贴板。", ToastKind::Success, None);
    }

    pub fn copy_selected_urls(&mut self) {
        let urls: Vec<String> = self
            .top_selected()
            .into_iter()
            .filter_map(|r| r.url)
            .filter(|u| !u.trim().is_empty())
            .collect();
        if urls.is_empty() {
            return;
        }
        let joined = urls.join("\n");
        let n = urls.len();
        self.after_render_js(js_copy_clipboard(&joined));
        let msg = if n == 1 {
            "已复制网址到剪贴板。".to_string()
        } else {
            format!("已复制 {n} 条网址到剪贴板。")
        };
        self.show_toast(msg, ToastKind::Success, None);
    }

    pub fn open_entry(&mut self, id: &str) {
        let Some(i) = self.current_index() else { return };
        let Some(file) = self.accounts[i].staged.as_ref() else { return };
        let Some(node) = ops::find_node(file, id) else { return };
        if node.is_folder() {
            let folder_id = node.id.clone();
            self.navigate_folder(&folder_id);
            return;
        }
        let url = node.url.clone().unwrap_or_default();
        if url.starts_with("http://") || url.starts_with("https://") {
            if let Err(err) = open::that(&url) {
                self.show_toast(format!("无法打开链接：{err}"), ToastKind::Error, None);
            }
        } else {
            self.show_toast(
                "该链接不是 http/https 协议，仅保留展示，不会在浏览器中打开。",
                ToastKind::Info,
                None,
            );
        }
    }

    pub fn open_focused(&mut self) {
        let Some(rows) = self.visible_rows() else { return };
        let Some(idx) = self.focus else { return };
        let Some(row) = rows.get(idx) else { return };
        let id = row.id.clone();
        self.open_entry(&id);
    }

    // -- history ---------------------------------------------------------------

    fn snap_at(&self, i: usize) -> Option<AcctSnap> {
        let account = self.accounts.get(i)?;
        account.staged.as_ref().map(|file| AcctSnap { file: file.clone(), dirty: account.dirty })
    }

    fn push_history(&mut self, before: Vec<(String, AcctSnap)>, after: Vec<(String, AcctSnap)>) {
        if before.is_empty() {
            return;
        }
        self.history.push(HistEntry { before, after });
        if self.history.len() > 40 {
            self.history.remove(0);
        }
        self.future.clear();
    }

    fn apply_snaps(&mut self, snaps: &[(String, AcctSnap)]) {
        for (account_id, snap) in snaps {
            if let Some(i) = self.account_idx(account_id) {
                self.accounts[i].staged = Some(snap.file.clone());
                self.accounts[i].dirty = snap.dirty;
            }
        }
    }

    fn after_time_travel(&mut self) {
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        let existing: HashSet<String> = self
            .current_account()
            .and_then(|a| a.staged.as_ref())
            .map(|file| {
                let mut ids = HashSet::new();
                ops::walk_nodes(file, |node| {
                    ids.insert(node.id.clone());
                });
                ids
            })
            .unwrap_or_default();
        self.selection.retain(|id| existing.contains(id));
        self.focus = None;
        self.last_click = None;
        self.ensure_view_valid();
        self.after_render_js(js_scroll_top());
    }

    pub fn undo(&mut self) {
        let Some(entry) = self.history.pop() else { return };
        self.apply_snaps(&entry.before);
        self.future.push(entry);
        self.after_time_travel();
    }

    pub fn redo(&mut self) {
        let Some(entry) = self.future.pop() else { return };
        self.apply_snaps(&entry.after);
        self.history.push(entry);
        self.after_time_travel();
    }

    fn remove_node_from_file(file: &mut BookmarksFile, id: &str) -> Option<BookmarkNode> {
        fn remove_from(node: &mut BookmarkNode, id: &str) -> Option<BookmarkNode> {
            if let Some(pos) = node.children.iter().position(|c| c.id == id) {
                return Some(node.children.remove(pos));
            }
            for child in &mut node.children {
                if let Some(found) = remove_from(child, id) {
                    return Some(found);
                }
            }
            None
        }
        for root in file.roots.in_order_mut() {
            if let Some(found) = remove_from(root, id) {
                return Some(found);
            }
        }
        None
    }

    // -- rename ----------------------------------------------------------------

    pub fn start_rename(&mut self, id: &str) {
        let Some(i) = self.current_index() else { return };
        if !self.accounts[i].editable() {
            self.ensure_editable_current();
            return;
        }
        let Some(file) = self.accounts[i].staged.as_ref() else { return };
        let Some(node) = ops::find_node(file, id) else { return };
        if is_root_in_file(file, &node.id) {
            self.show_toast("浏览器根文件夹不能重命名。", ToastKind::Info, None);
            return;
        }
        let value = node.name.clone();
        self.renaming = Some(RenameState { id: id.to_string(), value });
        self.menu = None;
        self.drag = None;
        self.after_render_js(js_focus_rename());
    }

    pub fn set_rename_value(&mut self, value: String) {
        if let Some(ren) = self.renaming.as_mut() {
            ren.value = value;
        }
    }

    pub fn cancel_rename(&mut self) {
        if self.renaming.take().is_some() {
            self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(ren) = self.renaming.take() else { return };
        let new_name = ren.value.trim().to_string();
        if new_name.is_empty() {
            self.show_toast("名称不能为空，已保留原名称。", ToastKind::Error, None);
            self.after_render_js(js_focus_root());
            return;
        }
        let Some(i) = self.current_index() else {
            self.after_render_js(js_focus_root());
            return;
        };
        if !self.accounts[i].editable() {
            self.after_render_js(js_focus_root());
            return;
        }
        let current_name = self.accounts[i]
            .staged
            .as_ref()
            .and_then(|f| ops::find_node(f, &ren.id))
            .map(|n| n.name.clone());
        let Some(current_name) = current_name else {
            self.after_render_js(js_focus_root());
            return;
        };
        if current_name == new_name {
            self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
            return;
        }
        let Some(before) = self.snap_at(i) else { return };
        let now = ops::now_chromium_micros();
        let mut changed = false;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(node) = ops::find_node_mut(file, &ren.id) {
                node.name = new_name;
                if node.is_folder() {
                    node.date_modified = Some(now);
                }
                changed = true;
            }
        }
        if !changed {
            return;
        }
        self.accounts[i].dirty += 1;
        let Some(after) = self.snap_at(i) else { return };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
    }

    // -- delete ----------------------------------------------------------------

    pub fn delete_ids(&mut self, raw_ids: &[String]) {
        if raw_ids.is_empty() {
            return;
        }
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else { return };
        let ids: Vec<String> = {
            let Some(file) = self.accounts[i].staged.as_ref() else { return };
            raw_ids
                .iter()
                .filter(|id| !is_root_in_file(file, id))
                .cloned()
                .collect()
        };
        if ids.is_empty() {
            self.show_toast("浏览器根文件夹不能删除。", ToastKind::Info, None);
            return;
        }
        let Some(before) = self.snap_at(i) else { return };
        let mut removed = 0usize;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            for id in &ids {
                if Self::remove_node_from_file(file, id).is_some() {
                    removed += 1;
                }
            }
        }
        if removed == 0 {
            return;
        }
        self.accounts[i].dirty += removed;
        let Some(after) = self.snap_at(i) else { return };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_scroll_top(), js_scroll_focus()));
        self.show_toast(
            format!("已从草稿移除 {removed} 项。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }

    pub fn delete_selected(&mut self) {
        let ids: Vec<String> = self
            .top_selected()
            .into_iter()
            .filter(|r| !r.is_root && r.parent_id.is_some())
            .map(|r| r.id)
            .collect();
        self.delete_ids(&ids);
    }

    // -- create / edit ---------------------------------------------------------

    fn default_target_folder_id(&self) -> Option<String> {
        if let Some(fid) = self.current_folder_view() {
            return Some(fid);
        }
        self.current_account()
            .and_then(|a| a.staged.as_ref())
            .map(|f| f.roots.bookmark_bar.id.clone())
    }

    pub fn create_new_folder(&mut self) {
        let Some(folder_id) = self.default_target_folder_id() else { return };
        self.create_new_folder_in(&folder_id);
    }

    pub fn create_new_folder_in(&mut self, folder_id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else { return };
        let exists = self.accounts[i]
            .staged
            .as_ref()
            .and_then(|f| ops::find_folder(f, folder_id))
            .is_some();
        if !exists {
            return;
        }
        let Some(before) = self.snap_at(i) else { return };
        let new_id = self.accounts[i]
            .staged
            .as_ref()
            .map(|f| ops::max_node_id(f).saturating_add(1).max(1).to_string())
            .unwrap_or_else(|| "1".to_string());
        let now = ops::now_chromium_micros();
        let mut node = BookmarkNode::folder(new_id.clone(), ops::new_guid(), "新建文件夹", Vec::new());
        node.date_added = Some(now.clone());
        node.date_modified = Some(now);
        let mut inserted = false;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(folder) = ops::find_folder_mut(file, folder_id) {
                folder.children.push(node);
                inserted = true;
            }
        }
        if !inserted {
            return;
        }
        self.accounts[i].dirty += 1;
        let Some(after) = self.snap_at(i) else { return };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.search.clear();
        self.accounts[i].view = View::Folder(folder_id.to_string());
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.menu = None;
        self.expand_folder(folder_id);
        self.renaming = Some(RenameState { id: new_id, value: "新建文件夹".to_string() });
        self.after_render_js(format!("{} {}", js_scroll_bottom(), js_focus_rename()));
    }

    pub fn open_new_bookmark(&mut self) {
        let Some(folder_id) = self.default_target_folder_id() else { return };
        self.open_new_bookmark_in(&folder_id);
    }

    pub fn open_new_bookmark_in(&mut self, folder_id: &str) {
        if !self.ensure_editable_current() {
            return;
        }
        let options = self
            .current_account()
            .and_then(|a| a.staged.as_ref())
            .map(TreeIndex::build)
            .map(|idx| folder_options(&idx))
            .unwrap_or_default();
        if options.is_empty() {
            return;
        }
        let target = if options.iter().any(|o| o.id == folder_id) {
            folder_id.to_string()
        } else {
            options[0].id.clone()
        };
        self.menu = None;
        self.modal = Some(Modal::NewBookmark(NewBookmarkDialog {
            folder_id: target,
            options,
            title: String::new(),
            url: String::new(),
            error: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn submit_new_bookmark(&mut self) {
        let Some(Modal::NewBookmark(dialog)) = self.modal.clone() else { return };
        let url = match ops::normalize_http_url(&dialog.url) {
            Some(url) => url,
            None => {
                if let Some(Modal::NewBookmark(d)) = self.modal.as_mut() {
                    d.error = Some("请输入有效的 http / https 网址，例如 https://example.com。".to_string());
                }
                self.after_render_js(js_focus_modal());
                return;
            }
        };
        let Some(i) = self.current_index() else { return };
        if !self.accounts[i].editable() {
            self.modal = None;
            self.ensure_editable_current();
            return;
        }
        let folder_ok = self.accounts[i]
            .staged
            .as_ref()
            .and_then(|f| ops::find_folder(f, &dialog.folder_id))
            .is_some();
        if !folder_ok {
            self.modal = None;
            return;
        }
        let title = {
            let t = dialog.title.trim();
            if t.is_empty() {
                let host = ops::host_of(&url);
                if host.is_empty() { "未命名书签".to_string() } else { host }
            } else {
                t.to_string()
            }
        };
        let Some(before) = self.snap_at(i) else { return };
        let new_id = self.accounts[i]
            .staged
            .as_ref()
            .map(|f| ops::max_node_id(f).saturating_add(1).max(1).to_string())
            .unwrap_or_else(|| "1".to_string());
        let mut node = BookmarkNode::link(new_id, ops::new_guid(), title.clone(), url);
        node.date_added = Some(ops::now_chromium_micros());
        let mut inserted = false;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(folder) = ops::find_folder_mut(file, &dialog.folder_id) {
                folder.children.push(node);
                inserted = true;
            }
        }
        if !inserted {
            return;
        }
        self.accounts[i].dirty += 1;
        let Some(after) = self.snap_at(i) else { return };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.modal = None;
        self.after_render_js(format!("{} {}", js_scroll_bottom(), js_focus_root()));
        self.show_toast(
            format!("已添加“{title}”到未保存更改。"),
            ToastKind::Success,
            Some(ToastAction::Undo),
        );
    }

    pub fn open_edit_bookmark(&mut self, id: &str) {
        let Some(i) = self.current_index() else { return };
        if !self.accounts[i].editable() {
            self.ensure_editable_current();
            return;
        }
        let Some(file) = self.accounts[i].staged.as_ref() else { return };
        let index = TreeIndex::build(file);
        let Some(row) = index.row(id) else { return };
        if row.is_folder {
            self.start_rename(id);
            return;
        }
        let title = row.name.clone();
        let url = row.url.clone().unwrap_or_default();
        let folder_path = row.folder_path_text();
        let added_date = format_chromium_date(row.date_added.as_deref());
        self.menu = None;
        self.modal = Some(Modal::EditBookmark(EditBookmarkDialog {
            id: id.to_string(),
            title,
            url,
            folder_path,
            added_date,
            error: None,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn submit_edit_bookmark(&mut self) {
        let Some(Modal::EditBookmark(dialog)) = self.modal.clone() else { return };
        let new_title = dialog.title.trim().to_string();
        if new_title.is_empty() {
            if let Some(Modal::EditBookmark(d)) = self.modal.as_mut() {
                d.error = Some("标题不能为空。".to_string());
            }
            return;
        }
        let new_url = match ops::normalize_http_url(&dialog.url) {
            Some(url) => url,
            None => {
                if let Some(Modal::EditBookmark(d)) = self.modal.as_mut() {
                    d.error = Some("请输入有效的 http / https 网址。".to_string());
                }
                return;
            }
        };
        let Some(i) = self.current_index() else { return };
        if !self.accounts[i].editable() {
            self.modal = None;
            self.ensure_editable_current();
            return;
        }
        let previous = self.accounts[i]
            .staged
            .as_ref()
            .and_then(|f| ops::find_node(f, &dialog.id))
            .map(|n| (n.name.clone(), n.url.clone().unwrap_or_default()));
        let Some((prev_title, prev_url)) = previous else {
            self.modal = None;
            return;
        };
        if prev_title == new_title && prev_url == new_url {
            self.modal = None;
            self.after_render_js(js_focus_root());
            return;
        }
        let Some(before) = self.snap_at(i) else { return };
        let mut changed = false;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(node) = ops::find_node_mut(file, &dialog.id) {
                node.name = new_title;
                node.url = Some(new_url);
                changed = true;
            }
        }
        if !changed {
            self.modal = None;
            return;
        }
        self.accounts[i].dirty += 1;
        let Some(after) = self.snap_at(i) else { return };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.modal = None;
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_focus()));
        self.show_toast("书签已更新到未保存更改。", ToastKind::Success, Some(ToastAction::Undo));
    }

    // -- move & reorder --------------------------------------------------------

    fn valid_drop_inside(index: &TreeIndex, ids: &[String], target_id: &str) -> bool {
        let Some(target) = index.row(target_id) else { return false };
        if !target.is_folder {
            return false;
        }
        ids.iter().any(|id| {
            let Some(entry) = index.row(id) else { return false };
            if entry.is_root || entry.parent_id.is_none() {
                return false;
            }
            if entry.is_folder && target.path_ids.iter().any(|p| p == id) {
                return false;
            }
            entry.parent_id.as_deref() != Some(target_id)
        })
    }

    fn valid_drop_reorder(&self, index: &TreeIndex, ids: &[String], target_id: &str) -> bool {
        let Some(folder_id) = self.current_folder_view() else { return false };
        if ids.iter().any(|id| id == target_id) {
            return false;
        }
        let Some(target) = index.row(target_id) else { return false };
        if target.parent_id.as_deref() != Some(folder_id.as_str()) {
            return false;
        }
        ids.iter().any(|id| {
            index
                .row(id)
                .map(|r| !r.is_root && r.parent_id.as_deref() == Some(folder_id.as_str()))
                .unwrap_or(false)
        })
    }

    pub fn open_move_dialog(&mut self) {
        let entries = self.top_selected();
        if entries.is_empty() {
            return;
        }
        let ids: Vec<String> = entries.into_iter().map(|e| e.id).collect();
        self.open_move_dialog_for(&ids);
    }

    pub fn open_move_dialog_for(&mut self, raw_ids: &[String]) {
        if raw_ids.is_empty() || !self.ensure_editable_current() {
            return;
        }
        let Some(i) = self.current_index() else { return };
        let Some(file) = self.accounts[i].staged.as_ref() else { return };
        let index = TreeIndex::build(file);
        let entries: Vec<&RowInfo> = raw_ids
            .iter()
            .filter_map(|id| index.row(id))
            .filter(|r| !r.is_root && r.parent_id.is_some())
            .collect();
        if entries.is_empty() {
            return;
        }
        let selected_folder_ids: HashSet<&str> = entries
            .iter()
            .filter(|e| e.is_folder)
            .map(|e| e.id.as_str())
            .collect();
        let mut options: Vec<FolderOption> = Vec::new();
        for folder in folder_options(&index) {
            let is_selected = selected_folder_ids.contains(folder.id.as_str());
            let in_selected_subtree = folder
                .path_ids
                .iter()
                .any(|p| selected_folder_ids.contains(p.as_str()));
            if is_selected || in_selected_subtree {
                continue;
            }
            options.push(folder);
        }
        if options.is_empty() {
            self.show_toast("没有可移动到的其他文件夹。", ToastKind::Error, None);
            return;
        }
        let parent_id = if entries.len() == 1 {
            entries[0].parent_id.clone()
        } else {
            None
        };
        let preferred = options
            .iter()
            .find(|o| Some(&o.id) != parent_id.as_ref())
            .or_else(|| options.first())
            .map(|o| o.id.clone())
            .unwrap_or_default();
        let ids = entries.iter().map(|e| e.id.clone()).collect();
        self.menu = None;
        self.modal = Some(Modal::Move(MoveDialog {
            account_id: self.accounts[i].id().to_string(),
            ids,
            target_folder_id: preferred,
            options,
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn set_move_target(&mut self, folder_id: String) {
        if let Some(Modal::Move(dialog)) = self.modal.as_mut() {
            dialog.target_folder_id = folder_id;
        }
    }

    pub fn confirm_move(&mut self) {
        let Some(Modal::Move(dialog)) = self.modal.clone() else { return };
        if self.perform_move(&dialog.ids, &dialog.target_folder_id) {
            self.modal = None;
            self.after_render_js(js_focus_root());
        }
    }

    pub fn perform_move(&mut self, ids: &[String], target_folder_id: &str) -> bool {
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(i) = self.current_index() else { return false };
        let Some(file) = self.accounts[i].staged.as_ref() else { return false };
        let index = TreeIndex::build(file);
        let Some(target) = index.row(target_folder_id) else {
            self.show_toast("目标文件夹不存在。", ToastKind::Error, None);
            return false;
        };
        if !target.is_folder {
            self.show_toast("目标不是文件夹。", ToastKind::Error, None);
            return false;
        }
        let selected: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let entries: Vec<RowInfo> = index
            .rows
            .iter()
            .filter(|row| selected.contains(row.id.as_str()))
            .filter(|row| !row.is_root && row.parent_id.is_some())
            .filter(|row| row.parent_id.as_deref() != Some(target_folder_id))
            .filter(|row| !(row.is_folder && target.path_ids.iter().any(|p| p == &row.id)))
            .filter(|row| row.ancestor_ids().iter().all(|a| !selected.contains(a.as_str())))
            .cloned()
            .collect();
        if entries.is_empty() {
            self.show_toast(
                "不能移动到该位置：选中的项已经在这里，或不能移入自己的子文件夹。",
                ToastKind::Error,
                None,
            );
            return false;
        }
        let Some(before) = self.snap_at(i) else { return false };
        let target_name = target.name.clone();
        let target_path = target.path_ids.clone();
        let moved_ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let mut moved = 0usize;
        if let Some(file) = self.accounts[i].staged.as_mut() {
            for id in moved_ids {
                if let Some(node) = Self::remove_node_from_file(file, &id) {
                    if let Some(folder) = ops::find_folder_mut(file, target_folder_id) {
                        folder.children.push(node);
                        moved += 1;
                    }
                }
            }
        }
        if moved == 0 {
            return false;
        }
        self.accounts[i].dirty += moved;
        let Some(after) = self.snap_at(i) else { return false };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        for id in target_path {
            self.accounts[i].expanded.insert(id);
        }
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_scroll_top(), js_scroll_focus()));
        self.show_toast(
            format!("已移动 {moved} 项到“{target_name}”。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
        true
    }

    /// Intra-folder reorder: move `ids` right before or after `target_id` inside
    /// the currently open folder.
    pub fn perform_reorder(&mut self, ids: &[String], target_id: &str, after_target: bool) -> bool {
        let Some(folder_id) = self.current_folder_view() else { return false };
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(i) = self.current_index() else { return false };
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if id_set.is_empty() || id_set.contains(target_id) {
            return false;
        }
        let Some(before) = self.snap_at(i) else { return false };

        let mut moved_count = 0usize;
        let mut changed = false;
        let mut focus_id: Option<String> = None;

        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(folder) = ops::find_folder_mut(file, &folder_id) {
                let original_ids: Vec<String> = folder.children.iter().map(|c| c.id.clone()).collect();
                let mut extracted: Vec<BookmarkNode> = Vec::new();
                let mut remaining: Vec<BookmarkNode> = Vec::with_capacity(folder.children.len());
                for child in folder.children.drain(..) {
                    if id_set.contains(child.id.as_str()) {
                        extracted.push(child);
                    } else {
                        remaining.push(child);
                    }
                }
                if extracted.is_empty() {
                    folder.children = remaining;
                    return false;
                }
                let Some(pos) = remaining.iter().position(|c| c.id == target_id) else {
                    remaining.extend(extracted);
                    folder.children = remaining;
                    return false;
                };
                let insert_at = if after_target { pos + 1 } else { pos };
                moved_count = extracted.len();
                focus_id = extracted.first().map(|n| n.id.clone());
                remaining.splice(insert_at..insert_at, extracted);
                let next_ids: Vec<String> = remaining.iter().map(|c| c.id.clone()).collect();
                changed = next_ids != original_ids;
                folder.children = remaining;
                if changed {
                    folder.date_modified = Some(ops::now_chromium_micros());
                }
            }
        }
        if !changed || moved_count == 0 {
            return false;
        }
        self.accounts[i].dirty += moved_count;
        let Some(after) = self.snap_at(i) else { return false };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.drag = None;
        self.menu = None;
        if let (Some(fid), Some(rows)) = (focus_id, self.visible_rows()) {
            if let Some(pos) = rows.iter().position(|r| r.id == fid) {
                self.focus = Some(pos);
                self.last_click = Some(pos);
            }
        }
        self.after_render_js(js_scroll_focus());
        self.show_toast(
            format!("已调整 {moved_count} 项的顺序。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
        true
    }

    /// `Alt+ArrowUp` / `Alt+ArrowDown`: move focused item up/down by 1 in Folder view.
    pub fn nudge_focused(&mut self, delta: i32) -> bool {
        let Some(folder_id) = self.current_folder_view() else { return false };
        if !self.ensure_editable_current() {
            return false;
        }
        let Some(rows) = self.visible_rows() else { return false };
        let Some(idx) = self.focus else { return false };
        if idx >= rows.len() {
            return false;
        }
        let next_idx = idx as i32 + delta;
        if next_idx < 0 || next_idx >= rows.len() as i32 {
            return false;
        }
        let next_idx = next_idx as usize;
        let moved_id = rows[idx].id.clone();
        let Some(i) = self.current_index() else { return false };
        let Some(before) = self.snap_at(i) else { return false };
        if let Some(file) = self.accounts[i].staged.as_mut() {
            if let Some(folder) = ops::find_folder_mut(file, &folder_id) {
                if idx < folder.children.len() && next_idx < folder.children.len() {
                    folder.children.swap(idx, next_idx);
                    folder.date_modified = Some(ops::now_chromium_micros());
                } else {
                    return false;
                }
            }
        }
        self.accounts[i].dirty += 1;
        let Some(after) = self.snap_at(i) else { return false };
        let account_id = self.accounts[i].id().to_string();
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.focus = Some(next_idx);
        self.last_click = Some(next_idx);
        self.selection.clear();
        self.selection.insert(moved_id);
        self.after_render_js(js_scroll_focus());
        true
    }

    // -- drag & drop (same account only) --------------------------------------

    pub fn drag_ids_for(&self, row_id: &str) -> Vec<String> {
        let Some(rows) = self.visible_rows() else { return Vec::new() };
        let Some(row) = rows.iter().find(|r| r.id == row_id) else { return Vec::new() };
        if row.is_root || row.parent_id.is_none() {
            return Vec::new();
        }
        if self.selection.contains(row_id) {
            let top: Vec<String> = self.top_selected().into_iter().map(|r| r.id).collect();
            if !top.is_empty() {
                return top;
            }
        }
        vec![row_id.to_string()]
    }

    pub fn begin_drag(&mut self, row_id: &str) {
        if self.current_read_only() {
            return;
        }
        let ids = self.drag_ids_for(row_id);
        if ids.is_empty() {
            return;
        }
        self.menu = None;
        self.renaming = None;
        self.drag = Some(DragState { ids, hover: None });
    }

    pub fn drag_over_pos(&mut self, target_id: &str, pos: DropPosition) -> bool {
        let Some(drag) = self.drag.clone() else { return false };
        let Some((index, _)) = self.current_visible() else { return false };
        let valid = match pos {
            DropPosition::Inside => Self::valid_drop_inside(&index, &drag.ids, target_id),
            DropPosition::Before | DropPosition::After => {
                self.valid_drop_reorder(&index, &drag.ids, target_id)
            }
        };
        if valid {
            if let Some(d) = self.drag.as_mut() {
                let next = (target_id.to_string(), pos);
                if d.hover.as_ref() != Some(&next) {
                    d.hover = Some(next);
                }
            }
        } else if let Some(d) = self.drag.as_mut() {
            if d.hover.as_ref().map(|(id, _)| id.as_str()) == Some(target_id) {
                d.hover = None;
            }
        }
        valid
    }

    pub fn drag_leave(&mut self, target_id: &str) {
        if let Some(d) = self.drag.as_mut() {
            if d.hover.as_ref().map(|(id, _)| id.as_str()) == Some(target_id) {
                d.hover = None;
            }
        }
    }

    pub fn drop_on(&mut self, target_id: &str, fallback_pos: DropPosition) -> bool {
        let Some(drag) = self.drag.take() else { return false };
        let pos = match &drag.hover {
            Some((id, p)) if id == target_id => *p,
            _ => fallback_pos,
        };
        match pos {
            DropPosition::Inside => self.perform_move(&drag.ids, target_id),
            DropPosition::Before => self.perform_reorder(&drag.ids, target_id, false),
            DropPosition::After => self.perform_reorder(&drag.ids, target_id, true),
        }
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    // -- copy to many ----------------------------------------------------------

    pub fn open_copy_dialog(&mut self) {
        let entries = self.top_selected();
        if entries.is_empty() {
            return;
        }
        let ids: Vec<String> = entries.into_iter().map(|e| e.id).collect();
        self.open_copy_dialog_for(&ids);
    }

    pub fn open_copy_dialog_for(&mut self, source_ids: &[String]) {
        if source_ids.is_empty() {
            return;
        }
        let Some(source_i) = self.current_index() else { return };
        if self.accounts[source_i].staged.is_none() {
            return;
        }
        let source_account = self.accounts[source_i].id().to_string();
        let targets: Vec<CopyTarget> = self
            .accounts
            .iter()
            .filter(|a| a.id() != source_account && a.editable())
            .map(|a| {
                let file = a.staged.as_ref().expect("editable account has a staged tree");
                let default_folder = file.roots.bookmark_bar.id.clone();
                CopyTarget { account_id: a.id().to_string(), checked: false, folder_id: default_folder }
            })
            .collect();
        if targets.is_empty() {
            self.show_toast("没有其他可复制的账号。", ToastKind::Error, None);
            return;
        }
        self.menu = None;
        self.renaming = None;
        self.modal = Some(Modal::Copy(CopyDialog {
            source_account,
            source_ids: source_ids.to_vec(),
            targets,
            filter: String::new(),
        }));
        self.after_render_js(js_focus_modal());
    }

    pub fn copy_toggle_target(&mut self, account_id: &str) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if let Some(target) = dialog.targets.iter_mut().find(|t| t.account_id == account_id) {
                target.checked = !target.checked;
            }
        }
    }

    pub fn copy_set_folder(&mut self, account_id: &str, folder_id: String) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            if let Some(target) = dialog.targets.iter_mut().find(|t| t.account_id == account_id) {
                target.folder_id = folder_id;
            }
        }
    }

    pub fn copy_set_filter(&mut self, filter: String) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            dialog.filter = filter;
        }
    }

    pub fn copy_check_all(&mut self, checked: bool) {
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            for target in &mut dialog.targets {
                target.checked = checked;
            }
        }
    }

    pub fn copy_check_browser(&mut self, browser: Browser) {
        let matching: HashSet<String> = self
            .accounts
            .iter()
            .filter(|a| a.loaded.info.browser == browser)
            .map(|a| a.id().to_string())
            .collect();
        if let Some(Modal::Copy(dialog)) = self.modal.as_mut() {
            for target in &mut dialog.targets {
                target.checked = matching.contains(&target.account_id);
            }
        }
    }

    fn copy_sources(&self, dialog: &CopyDialog) -> Vec<BookmarkNode> {
        let Some(account) = self
            .accounts
            .iter()
            .find(|a| a.id() == dialog.source_account)
            .or_else(|| self.current_account())
        else {
            return Vec::new();
        };
        let Some(file) = account.staged.as_ref() else { return Vec::new() };
        dialog
            .source_ids
            .iter()
            .filter_map(|id| ops::find_node(file, id).cloned())
            .collect()
    }

    pub fn copy_views(&self, dialog: &CopyDialog) -> Vec<CopyTargetView> {
        let sources = self.copy_sources(dialog);
        let filter_tokens: Vec<String> = dialog
            .filter
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        let mut views = Vec::with_capacity(dialog.targets.len());
        for target in &dialog.targets {
            let Some(account) = self.accounts.iter().find(|a| a.id() == target.account_id) else {
                continue;
            };
            if !filter_tokens.is_empty() {
                let hay = format!(
                    "{} {} {}",
                    account.label().to_lowercase(),
                    account_email(&account.loaded.info).to_lowercase(),
                    account.loaded.info.profile_name.to_lowercase(),
                );
                if !filter_tokens.iter().all(|t| hay.contains(t)) {
                    continue;
                }
            }
            let Some(file) = account.staged.as_ref() else { continue };
            let index = TreeIndex::build(file);
            let options = folder_options(&index);
            let valid_folder = ops::find_folder(file, &target.folder_id).is_some();
            let stats = if target.checked && valid_folder {
                ops::copy_preview(file, &target.folder_id, &sources)
            } else {
                ops::CopyStats::default()
            };
            let display_name = account.display_name();
            views.push(CopyTargetView {
                account_id: target.account_id.clone(),
                label: account.label(),
                avatar_initial: avatar_initial(&display_name),
                avatar_color: account_color(account.id()),
                display_name,
                email: account_email(&account.loaded.info),
                browser: account.loaded.info.browser,
                link_count: file.link_count(),
                checked: target.checked,
                folder_id: target.folder_id.clone(),
                running: self.running.is_running(account.loaded.info.browser),
                added: stats.added,
                skipped: stats.skipped,
                valid_folder,
                options,
            });
        }
        views
    }

    pub fn confirm_copy(&mut self) {
        let Some(Modal::Copy(dialog)) = self.modal.clone() else { return };
        let sources = self.copy_sources(&dialog);
        if sources.is_empty() {
            self.show_toast("选中的内容已不存在，请重新选择。", ToastKind::Error, None);
            self.modal = None;
            return;
        }
        let mut plans: Vec<(usize, String)> = Vec::new();
        for target in dialog.targets.iter().filter(|t| t.checked) {
            let Some(i) = self.account_idx(&target.account_id) else { continue };
            let Some(file) = self.accounts[i].staged.as_ref() else { continue };
            if ops::find_folder(file, &target.folder_id).is_none() {
                continue;
            }
            let stats = ops::copy_preview(file, &target.folder_id, &sources);
            if stats.added > 0 {
                plans.push((i, target.folder_id.clone()));
            }
        }
        if plans.is_empty() {
            self.show_toast("没有可新增的书签：目标里都已存在相同网址。", ToastKind::Info, None);
            return;
        }
        let mut before: Vec<(String, AcctSnap)> = Vec::new();
        let mut after: Vec<(String, AcctSnap)> = Vec::new();
        let mut total_added = 0usize;
        let mut total_skipped = 0usize;
        let mut affected = 0usize;
        let mut failures: Vec<String> = Vec::new();
        for (i, folder_id) in plans {
            let account_id = self.accounts[i].id().to_string();
            let Some(before_snap) = self.snap_at(i) else { continue };
            let result = {
                let file = self.accounts[i].staged.as_mut().expect("editable account has a staged tree");
                ops::copy_nodes_to_folder(file, &folder_id, &sources)
            };
            match result {
                Ok(stats) if stats.added > 0 => {
                    self.accounts[i].dirty += stats.added;
                    total_added += stats.added;
                    total_skipped += stats.skipped;
                    affected += 1;
                    if let Some(after_snap) = self.snap_at(i) {
                        before.push((account_id.clone(), before_snap));
                        after.push((account_id, after_snap));
                    }
                }
                Ok(_) => {}
                Err(err) => failures.push(err),
            }
        }
        if total_added == 0 {
            let mut msg = "没有可新增的书签：目标里都已存在相同网址。".to_string();
            if !failures.is_empty() {
                msg = format!("复制失败：{}", failures.join("；"));
            }
            self.show_toast(msg, if failures.is_empty() { ToastKind::Info } else { ToastKind::Error }, None);
            return;
        }
        self.push_history(before, after);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        let extra = if total_skipped > 0 {
            format!("，跳过重复 {total_skipped} 项")
        } else {
            String::new()
        };
        let mut msg = format!("已复制到 {affected} 个账号：新增 {total_added} 项{extra}。已进入未保存更改。");
        if !failures.is_empty() {
            msg.push_str(&format!("（{} 个目标失败）", failures.len()));
        }
        self.show_toast(msg, ToastKind::Success, Some(ToastAction::Undo));
    }

    // -- save ------------------------------------------------------------------

    pub fn open_save_dialog(&mut self) {
        if self.dirty_total() == 0 {
            self.show_toast("还没有未保存更改。", ToastKind::Info, None);
            return;
        }
        self.running = browser_running();
        self.menu = None;
        self.drag = None;
        self.modal = Some(Modal::Save(SaveDialog { error: None }));
        self.after_render_js(js_focus_modal());
    }

    pub fn blocked_browsers(&self) -> Vec<Browser> {
        let mut blocked: Vec<Browser> = Vec::new();
        for (i, _) in self.changed_accounts() {
            let browser = self.accounts[i].loaded.info.browser;
            if self.running.is_running(browser) && !blocked.contains(&browser) {
                blocked.push(browser);
            }
        }
        blocked
    }

    fn prune_history_for_accounts(entries: &mut Vec<HistEntry>, saved_ids: &HashSet<String>) {
        entries.retain_mut(|entry| {
            entry.before.retain(|(id, _)| !saved_ids.contains(id));
            entry.after.retain(|(id, _)| !saved_ids.contains(id));
            !entry.before.is_empty() && !entry.after.is_empty()
        });
    }

    fn refresh_backups(&mut self) {
        match service::list_backups(&self.data_dir) {
            Ok(list) => {
                self.backups = list;
                self.backups_error = None;
            }
            Err(err) => {
                self.backups.clear();
                self.backups_error = Some(err);
            }
        }
    }

    pub fn apply_save_outcomes(&mut self, targets: &[service::SaveTarget], target_counts: &[(String, usize)], outcomes: Vec<service::SaveOutcome>) {
        let mut views: Vec<SavedOutcomeView> = Vec::new();
        let mut saved_ids: HashSet<String> = HashSet::new();
        let mut saved_items = 0usize;
        let mut attempted_items = 0usize;
        let mut all_ok = true;
        let count_map: HashMap<&str, usize> = target_counts
            .iter()
            .map(|(id, n)| (id.as_str(), *n))
            .collect();
        let _ = targets;
        for outcome in outcomes {
            let idx = self.account_idx(&outcome.account_id);
            let label = idx
                .map(|i| self.accounts[i].label())
                .unwrap_or_else(|| outcome.label.clone());
            let item_count = count_map.get(outcome.account_id.as_str()).copied().unwrap_or(0);
            attempted_items += item_count;
            if outcome.ok {
                saved_ids.insert(outcome.account_id.clone());
                saved_items += item_count;
                if let Some(i) = idx {
                    self.accounts[i].dirty = 0;
                    self.accounts[i].loaded.baseline_sha256 = outcome.new_baseline_sha256.clone();
                    if let Some(saved_file) = outcome.saved_file.clone() {
                        // Keep both baseline and staged trees identical to the
                        // verified file written on disk (important after a rebase).
                        self.accounts[i].loaded.file = Some(saved_file.clone());
                        self.accounts[i].staged = Some(saved_file);
                    } else if let Some(staged) = self.accounts[i].staged.clone() {
                        self.accounts[i].loaded.file = Some(staged);
                    }
                }
            } else {
                all_ok = false;
            }
            views.push(SavedOutcomeView {
                account_id: outcome.account_id,
                label,
                ok: outcome.ok,
                rebased: outcome.rebased,
                error: outcome.error,
                backup_path: outcome.backup_path.map(|p| p.display().to_string()),
            });
        }
        let any_ok = !saved_ids.is_empty();
        if all_ok && any_ok {
            self.history.clear();
            self.future.clear();
        } else if any_ok {
            Self::prune_history_for_accounts(&mut self.history, &saved_ids);
            Self::prune_history_for_accounts(&mut self.future, &saved_ids);
        }
        if any_ok && saved_ids.contains(&self.current) {
            self.selection.clear();
            self.focus = None;
            self.last_click = None;
            self.renaming = None;
            self.menu = None;
            self.drag = None;
        }
        self.refresh_backups();
        self.modal = Some(Modal::Saved(SavedDialog {
            total_items: if any_ok { saved_items } else { attempted_items },
            outcomes: views,
            all_ok: any_ok && all_ok,
        }));
        self.after_render_js(js_focus_root());
    }

    pub fn confirm_save(&mut self) {
        let changed = self.changed_accounts();
        if changed.is_empty() {
            self.modal = None;
            return;
        }
        let running = browser_running();
        self.running = running;
        let blocked: Vec<Browser> = changed
            .iter()
            .map(|(i, _)| self.accounts[*i].loaded.info.browser)
            .filter(|b| running.is_running(*b))
            .fold(Vec::new(), |mut acc, b| {
                if !acc.contains(&b) {
                    acc.push(b);
                }
                acc
            });
        if !blocked.is_empty() {
            let names = blocked.iter().map(|b| b.label()).collect::<Vec<_>>().join(" 和 ");
            if let Some(Modal::Save(dialog)) = self.modal.as_mut() {
                dialog.error = Some(format!(
                    "{names} 仍在运行。请先退出浏览器（可点下方按钮或手动退出），退出后保存按钮会自动解锁。"
                ));
            }
            return;
        }
        let mut targets = Vec::new();
        let mut target_counts = Vec::new();
        for (i, n) in &changed {
            let account = &self.accounts[*i];
            if account.loaded.read_only {
                continue;
            }
            if let Some(file) = account.staged.as_ref() {
                target_counts.push((account.id().to_string(), *n));
                targets.push(account.loaded.save_target(file.clone()));
            }
        }
        if targets.is_empty() {
            if let Some(Modal::Save(dialog)) = self.modal.as_mut() {
                dialog.error = Some("没有可保存的账号（账号为只读或没有可用的书签文件）。".to_string());
            }
            return;
        }
        let outcomes = service::save_targets(&targets, running, &self.data_dir);
        self.apply_save_outcomes(&targets, &target_counts, outcomes);
    }

    pub fn open_backups(&mut self) {
        self.menu = None;
        self.refresh_backups();
        self.modal = Some(Modal::Backups(BackupsDialog { error: None }));
        self.after_render_js(js_focus_modal());
    }

    pub fn backups_reload(&mut self) {
        self.refresh_backups();
        if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
            dialog.error = None;
        }
    }

    pub fn restore_backup(&mut self, backup_index: usize) {
        let Some(backup) = self.backups.get(backup_index).cloned() else {
            if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                dialog.error = Some("找不到这条备份，请重新载入备份列表。".to_string());
            }
            return;
        };
        let snapshot = match service::load_backup_snapshot(&backup) {
            Ok(file) => file,
            Err(err) => {
                if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                    dialog.error = Some(format!("无法载入这条备份：{err}"));
                }
                return;
            }
        };
        let Some(i) = self.accounts.iter().position(|a| {
            a.editable() && same_path(&a.loaded.info.bookmarks_path, &backup.source_path)
        }) else {
            if let Some(Modal::Backups(dialog)) = self.modal.as_mut() {
                dialog.error = Some(
                    "没有找到与这条备份对应的、当前已加载且可编辑的账号（该账号可能未加载或为只读）。".to_string(),
                );
            }
            return;
        };
        let Some(before) = self.snap_at(i) else { return };
        let label = self.accounts[i].label();
        self.accounts[i].staged = Some(snapshot);
        self.accounts[i].dirty = self.accounts[i].dirty.saturating_add(1).max(1);
        let account_id = self.accounts[i].id().to_string();
        let Some(after) = self.snap_at(i) else { return };
        self.push_history(vec![(account_id.clone(), before)], vec![(account_id, after)]);
        self.selection.clear();
        self.focus = None;
        self.last_click = None;
        self.renaming = None;
        self.menu = None;
        self.drag = None;
        self.modal = None;
        self.ensure_view_valid();
        self.after_render_js(format!("{} {}", js_focus_root(), js_scroll_top()));
        self.show_toast(
            format!("已把备份载入 {label} 的未保存更改；检查后再保存才会写回。"),
            ToastKind::Info,
            Some(ToastAction::Undo),
        );
    }

    // -- refresh / reload ------------------------------------------------------

    pub fn refresh_clicked(&mut self) {
        let dirty = self.dirty_total();
        if dirty > 0 {
            self.menu = None;
            self.modal = Some(Modal::Confirm(ConfirmDialog {
                title: "重新扫描账号？".to_string(),
                body: format!(
                    "重新从 Chrome / Edge 读取账号和书签会丢弃 {dirty} 项未保存更改（涉及 {} 个账号）。如果只是想保存，请先取消并点击“保存”。",
                    self.changed_accounts().len()
                ),
                confirm_label: "丢弃更改并刷新".to_string(),
                action: ConfirmAction::ReloadWorkspace,
                quitting: false,
            }));
            self.after_render_js(js_focus_modal());
            return;
        }
        self.reload_now();
    }

    pub fn confirm_action(&mut self) {
        let Some(Modal::Confirm(dialog)) = self.modal.clone() else { return };
        match dialog.action {
            ConfirmAction::ReloadWorkspace => self.reload_now(),
            ConfirmAction::QuitBrowser { browser, return_to_save } => {
                self.quit_browser_now(browser, return_to_save);
            }
            ConfirmAction::DiscardAccount(id) => self.discard_account_now(&id),
        }
    }

    pub fn reload_now(&mut self) {
        let snapshot = service::load_workspace();
        let previous_current = self.current.clone();
        let previous_filter = self.rail_filter;
        let previous_theme = self.theme;
        let previous_density = self.density;
        let previous_lang = self.lang;
        let previous_hide_empty = self.hide_empty_accounts;
        let mut next = Self::from_snapshot(snapshot);
        next.theme = previous_theme;
        next.density = previous_density;
        next.lang = previous_lang;
        next.hide_empty_accounts = previous_hide_empty;
        next.rail_filter = previous_filter;
        if next.accounts.iter().any(|a| a.id() == previous_current) {
            next.current = previous_current;
            next.ensure_view_valid();
            next.ensure_expanded_for_view();
            next.sync_tab_to_current();
        }
        let count = next.accounts.len();
        *self = next;
        self.after_render_js(format!("{} {}", js_scroll_top(), js_focus_root()));
        if count == 0 {
            self.show_toast("没有发现已加载账号。", ToastKind::Info, None);
        } else {
            self.show_toast(
                format!("已从 Chrome / Edge 重新加载 {count} 个账号。"),
                ToastKind::Success,
                None,
            );
        }
    }

    // -- menu helpers ----------------------------------------------------------

    pub fn open_new_menu(&mut self, x: f64, y: f64) {
        self.menu = Some(MenuState { kind: MenuKind::New, x, y });
    }

    pub fn toggle_browser_menu(&mut self, x: f64, y: f64) {
        if matches!(self.menu.as_ref().map(|m| &m.kind), Some(MenuKind::BrowserStatus)) {
            self.menu = None;
        } else {
            self.running = browser_running();
            self.menu = Some(MenuState { kind: MenuKind::BrowserStatus, x, y });
        }
    }

    pub fn toggle_lang_menu(&mut self, x: f64, y: f64) {
        if matches!(self.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Language)) {
            self.menu = None;
        } else {
            self.menu = Some(MenuState { kind: MenuKind::Language, x, y });
        }
    }

    pub fn toggle_top_more_menu(&mut self, x: f64, y: f64) {
        if matches!(self.menu.as_ref().map(|m| &m.kind), Some(MenuKind::TopMore)) {
            self.menu = None;
        } else {
            self.menu = Some(MenuState { kind: MenuKind::TopMore, x, y });
        }
    }

    pub fn open_folder_menu(&mut self, folder_id: &str, x: f64, y: f64) {
        self.renaming = None;
        self.menu = Some(MenuState { kind: MenuKind::Folder(folder_id.to_string()), x, y });
    }

    pub fn open_row_menu(&mut self, row_id: &str, x: f64, y: f64) {
        let Some(rows) = self.visible_rows() else { return };
        let Some(pos) = rows.iter().position(|r| r.id == row_id) else { return };
        if !self.selection.contains(row_id) {
            self.selection.clear();
            self.selection.insert(row_id.to_string());
            self.focus = Some(pos);
            self.last_click = Some(pos);
        }
        self.renaming = None;
        self.menu = Some(MenuState { kind: MenuKind::Row, x, y });
    }

    pub fn menu_open_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 {
            let id = selected[0].id.clone();
            self.open_entry(&id);
        }
    }

    pub fn menu_rename_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 {
            let id = selected[0].id.clone();
            self.start_rename(&id);
        } else if selected.len() > 1 {
            self.show_toast("一次只能重命名一项。", ToastKind::Info, None);
        }
    }

    pub fn menu_edit_selected(&mut self) {
        let selected = self.top_selected();
        if selected.len() == 1 && !selected[0].is_folder {
            let id = selected[0].id.clone();
            self.open_edit_bookmark(&id);
        }
    }

    pub fn menu_delete_selected(&mut self) {
        self.menu = None;
        self.delete_selected();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use markbay_core::model::BookmarkRoots;
    use serde_json::Map;

    fn node(id: &str, name: &str, kind: &str, url: Option<&str>, children: Vec<BookmarkNode>) -> BookmarkNode {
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
                node("2", "Rust", "folder", None, vec![
                    node("3", "Rust 官网", "url", Some("https://www.rust-lang.org/"), vec![]),
                    node("4", "Rust 官网", "url", Some("https://www.rust-lang.org/#top"), vec![]),
                ]),
                node("5", "空文件夹", "folder", None, vec![]),
                node("6", "MDN", "url", Some("https://developer.mozilla.org/"), vec![]),
            ],
        );
        let other = node("7", "其他收藏夹", "folder", None, vec![node("8", "Rust 官网", "url", Some("https://www.rust-lang.org/"), vec![])]);
        let synced = node("9", "移动设备书签", "folder", None, vec![]);
        BookmarksFile {
            version: 1,
            roots: BookmarkRoots { bookmark_bar: bar, other, synced, extra: Map::new() },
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
                file: Some(file),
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
            rail_filter: RailFilter::All,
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
            state.current_account().unwrap().staged.as_ref().unwrap(),
            &index,
            &View::Folder("2".into()),
            "",
        );
        assert_eq!(folder_view.rows.len(), 2);
        let dups = ListModel::build(
            state.current_account().unwrap().staged.as_ref().unwrap(),
            &index,
            &View::Duplicates,
            "",
        );
        assert_eq!(dups.groups.len(), 1);
        assert_eq!(dups.groups[0].rows.len(), 3);
        let empty = ListModel::build(
            state.current_account().unwrap().staged.as_ref().unwrap(),
            &index,
            &View::Empty,
            "",
        );
        assert_eq!(empty.rows.len(), 1);
        let search = ListModel::build(
            state.current_account().unwrap().staged.as_ref().unwrap(),
            &index,
            &View::All,
            "rust",
        );
        assert_eq!(search.kind, ListKind::Search);
        assert_eq!(search.rows.len(), 3);
        let hit_ids: Vec<&str> = search.rows.iter().map(|r| r.id.as_str()).collect();
        assert!(hit_ids.iter().all(|id| ["2", "3", "4", "5", "6", "8"].contains(id)));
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
        assert_eq!(state.current_account().unwrap().view, View::Folder("2".into()));
        assert_eq!(state.current_account().unwrap().dirty, 1);
        let name = state
            .current_account()
            .unwrap()
            .staged
            .as_ref()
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
        assert_eq!(state.current_account().unwrap().staged.as_ref().unwrap().link_count(), 3);
        state.undo();
        assert_eq!(state.current_account().unwrap().staged.as_ref().unwrap().link_count(), 4);
        state.selection.insert("3".to_string());
        state.selection.insert("4".to_string());
        assert!(state.perform_move(&["3".to_string(), "4".to_string()], "5"));
        let file = state.current_account().unwrap().staged.as_ref().unwrap();
        let empty_folder = ops::find_folder(file, "5").unwrap();
        assert_eq!(empty_folder.children.len(), 2);
        assert_eq!(state.current_account().unwrap().dirty, 2);
        state.undo();
        let file = state.current_account().unwrap().staged.as_ref().unwrap();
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
        assert_eq!(site_badge("https://developer.mozilla.org/zh-CN/").label, "MD");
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
        let mut rebased_file = state.accounts[0].staged.clone().unwrap();
        rebased_file.sync_metadata = Some("synced-v2".to_string());
        rebased_file.roots.bookmark_bar.name = "书签栏".to_string();
        rebased_file
            .roots
            .extra
            .insert("root_flag".to_string(), serde_json::json!(true));
        state.accounts[0].dirty = 2;

        let target = state.accounts[0]
            .loaded
            .save_target(state.accounts[0].staged.clone().unwrap());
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
        state.apply_save_outcomes(&[target], &[(target_id, 2)], vec![outcome]);
        assert_eq!(state.accounts[0].dirty, 0);
        assert_eq!(
            state.accounts[0].loaded.baseline_sha256.as_deref(),
            Some("new-hash")
        );
        assert_eq!(state.accounts[0].loaded.file.as_ref(), Some(&rebased_file));
        assert_eq!(state.accounts[0].staged.as_ref(), Some(&rebased_file));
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

        let t0 = state.accounts[0]
            .loaded
            .save_target(state.accounts[0].staged.clone().unwrap());
        let t1 = state.accounts[1]
            .loaded
            .save_target(state.accounts[1].staged.clone().unwrap());
        let saved_a0 = state.accounts[0].staged.clone().unwrap();
        state.apply_save_outcomes(
            &[t0, t1],
            &[(a0.clone(), 1), (a1.clone(), 1)],
            vec![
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
            ],
        );
        // Saved account 0 is cleared and removed from history; failed account 1
        // keeps its staged edit and can still undo it.
        assert_eq!(state.accounts[0].dirty, 0);
        assert_eq!(state.accounts[1].dirty, 1);
        assert_eq!(state.history.len(), 1);
        state.undo();
        assert_eq!(state.accounts[0].dirty, 0);
        assert_eq!(state.accounts[1].dirty, 0);
        assert_eq!(state.accounts[1].staged.as_ref().unwrap().link_count(), 4);
        assert_eq!(state.current, a1);
    }
}
