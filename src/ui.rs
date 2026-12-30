//! Dioxus 0.7 desktop UI for MarkBay: account-first Chrome / Edge bookmark workbench.
//!
//! Three-zone architecture:
//!   Account Rail -> Current-Account Sidebar -> Main Workspace (+ Floating Action Pill)
//! Every edit updates `state::AppState` optimistically and immediately pushes
//! the resulting tree to the connected browser through `MarkBay-Bridge`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::spawn_blocking;

use dioxus::prelude::*;
use markbay_core::model::Browser;
use markbay_core::ops;

use crate::i18n::{tr, Lang};
use crate::icons::icon;
use crate::state::*;

mod confirm;
mod dialogs;
mod keyboard;
mod menus;
mod navigation;
mod save;
mod sync;
mod topbar;
mod transfer;
mod workspace;

use confirm::{modal_confirm, modal_help};
use dialogs::{modal_head, modal_layer};
use keyboard::{key_shortcut, search_keydown};
use menus::{menu_layer, toast_view};
use navigation::{account_rail, empty_workspace, sidebar};
use save::{modal_backups, run_live_sync_batch};
use sync::modal_sync;
use topbar::topbar;
use workspace::main_area;

const CSS: &str = include_str!("../assets/main.css");

#[component]
fn GlobalStyle() -> Element {
    rsx! {
        document::Style { {CSS} }
    }
}

/// Cheap identity for the current account's tree. The index and sidebar
/// counts are rebuilt only when the tree revision changes, not when search or
/// selection changes.
#[derive(Clone, PartialEq, Eq)]
struct TreeKey {
    account_id: String,
    staged_ptr: usize,
    edit_seq: u64,
}

fn tree_key(st: &AppState) -> TreeKey {
    let account = st.current_account();
    TreeKey {
        account_id: st.current.clone(),
        staged_ptr: account
            .and_then(|account| account.staged.as_ref())
            .map(|staged| Arc::as_ptr(staged) as usize)
            .unwrap_or(0),
        edit_seq: account.map(|account| account.edit_seq).unwrap_or(0),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ListModelKey {
    tree: TreeKey,
    search: String,
    view: Option<View>,
}

fn list_model_key(st: &AppState) -> ListModelKey {
    ListModelKey {
        tree: tree_key(st),
        search: st.search.clone(),
        view: st.current_account().map(|account| account.view.clone()),
    }
}

/// Tree-derived data for the current account. Sidebar counts live here so a
/// selection tick no longer traverses the whole bookmark tree.
pub(super) struct TreeData {
    pub(super) index: Option<TreeIndex>,
    pub(super) all_count: usize,
    pub(super) duplicate_count: usize,
    pub(super) empty_folder_count: usize,
    pub(super) folder_total: usize,
}

#[derive(Clone)]
pub(super) struct SharedTreeData(Arc<TreeData>);

impl SharedTreeData {
    pub(super) fn get(&self) -> &TreeData {
        &self.0
    }
}

impl PartialEq for SharedTreeData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for SharedTreeData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedTreeData").finish_non_exhaustive()
    }
}

/// Search/view-level data over a cached tree index.
pub(super) struct ListData {
    pub(super) tree: SharedTreeData,
    pub(super) model: Option<ListModel>,
    pub(super) generation: u64,
}

#[derive(Clone)]
pub(super) struct SharedListData(Arc<ListData>);

impl SharedListData {
    pub(super) fn get(&self) -> &ListData {
        &self.0
    }
}

impl PartialEq for SharedListData {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for SharedListData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedListData")
            .field("generation", &self.0.generation)
            .finish()
    }
}

fn build_tree_data(st: &AppState) -> TreeData {
    let Some(file) = st
        .current_account()
        .and_then(|account| account.staged.as_deref())
    else {
        return TreeData {
            index: None,
            all_count: 0,
            duplicate_count: 0,
            empty_folder_count: 0,
            folder_total: 0,
        };
    };
    let index = TreeIndex::build(file);
    let folder_total = index
        .rows
        .iter()
        .filter(|row| row.is_folder && !row.is_root)
        .count();
    TreeData {
        index: Some(index),
        all_count: file.link_count(),
        duplicate_count: ops::duplicate_groups(file).len(),
        empty_folder_count: ops::empty_folder_ids(file).len(),
        folder_total,
    }
}

fn build_list_data(st: &AppState, tree: SharedTreeData, generation: u64) -> ListData {
    let account = st.current_account();
    let model = account.and_then(|account| {
        let file = account.staged.as_deref()?;
        let index = tree.get().index.as_ref()?;
        Some(ListModel::build(file, index, &account.view, &st.search))
    });
    ListData {
        tree,
        model,
        generation,
    }
}

// Region-level components keep the root shell from subscribing to the entire
// AppState. Heavy list data is shared through the memo above.
#[component]
fn EmptyWorkspacePane(state: Signal<AppState>) -> Element {
    let st = state.read();
    empty_workspace(&st, state)
}

#[component]
fn TopbarPane(state: Signal<AppState>) -> Element {
    let st = state.read();
    topbar(&st, state)
}

#[component]
fn AccountRailPane(state: Signal<AppState>) -> Element {
    let st = state.read();
    account_rail(&st, state)
}

#[component]
fn SidebarPane(state: Signal<AppState>, data: Memo<SharedListData>) -> Element {
    let st = state.read();
    sidebar(&st, state, data().get())
}

#[component]
fn MainAreaPane(state: Signal<AppState>, data: Memo<SharedListData>) -> Element {
    let mut list_window = use_signal(workspace::VirtualWindow::default);
    let mut last_generation = use_signal(|| 0u64);
    use_effect(move || {
        let generation = data().get().generation;
        if *last_generation.peek() != generation {
            last_generation.set(generation);
            let focus = state.peek().focus;
            list_window.set(workspace::reset_virtual_window(focus));
        }
    });
    let st = state.read();
    main_area(&st, state, data, list_window)
}

#[component]
fn MenuPane(state: Signal<AppState>) -> Element {
    let st = state.read();
    menu_layer(&st, state)
}

#[component]
fn ModalPane(state: Signal<AppState>) -> Element {
    let st = state.read();
    modal_layer(&st, state)
}

#[component]
fn ToastPane(state: Signal<AppState>) -> Element {
    let st = state.read();
    toast_view(&st, state)
}

#[component]
fn WorkspacePane(state: Signal<AppState>, data: Memo<SharedListData>, lang: Memo<Lang>) -> Element {
    let lang = lang();
    rsx! {
        div { class: "workspace",
            AccountRailPane { state }
            div {
                class: "col-resizer",
                "data-resize": "rail",
                role: "separator",
                aria_orientation: "vertical",
                aria_label: lang.resize_left_title(),
                title: lang.resize_left_title(),
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
            }
            SidebarPane { state, data }
            div {
                class: "col-resizer",
                "data-resize": "sidebar",
                role: "separator",
                aria_orientation: "vertical",
                aria_label: lang.resize_mid_title(),
                title: lang.resize_mid_title(),
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
            }
            MainAreaPane { state, data }
        }
    }
}

// ---------------------------------------------------------------------------
// App root
// ---------------------------------------------------------------------------

const COL_RESIZE_JS: &str = r#"
(function () {
  if (window.__mnResizerHooked) return;
  window.__mnResizerHooked = true;

  const RAIL_KEY = 'markbay-rail-w';
  const SIDE_KEY = 'markbay-sidebar-w';
  const RAIL_DEF = 168, RAIL_MIN = 120, RAIL_MAX = 260;
  const SIDE_DEF = 260, SIDE_MIN = 184, SIDE_MAX = 440;
  const MAIN_MIN = 380;

  function clamp(v, lo, hi) { return Math.max(lo, Math.min(hi, v)); }
  function parsePx(raw, fallback) {
    const n = parseFloat(raw);
    return Number.isFinite(n) ? n : fallback;
  }
  function getWsWidth() {
    const ws = document.querySelector('.workspace');
    return ws ? ws.getBoundingClientRect().width : window.innerWidth;
  }
  function readVars() {
    const root = document.documentElement;
    const cs = getComputedStyle(root);
    return {
      rail: parsePx(root.style.getPropertyValue('--rail-w') || cs.getPropertyValue('--rail-w'), RAIL_DEF),
      side: parsePx(root.style.getPropertyValue('--sidebar-w') || cs.getPropertyValue('--sidebar-w'), SIDE_DEF),
    };
  }
  function applyWidths(rail, side, save) {
    const wsW = getWsWidth();
    const r = Math.round(clamp(rail, RAIL_MIN, Math.min(RAIL_MAX, Math.max(RAIL_MIN, wsW - SIDE_MIN - MAIN_MIN))));
    const s = Math.round(clamp(side, SIDE_MIN, Math.min(SIDE_MAX, Math.max(SIDE_MIN, wsW - r - MAIN_MIN))));
    const root = document.documentElement;
    root.style.setProperty('--rail-w', r + 'px');
    root.style.setProperty('--sidebar-w', s + 'px');
    if (save) {
      try {
        localStorage.setItem(RAIL_KEY, String(r));
        localStorage.setItem(SIDE_KEY, String(s));
      } catch (_) {}
    }
  }

  try {
    const savedRailRaw = localStorage.getItem(RAIL_KEY);
    let savedRail = parsePx(savedRailRaw, RAIL_DEF);
    if (savedRailRaw !== null && (savedRail === 112 || savedRail === 148)) savedRail = RAIL_DEF;
    const savedSideRaw = localStorage.getItem(SIDE_KEY);
    let savedSide = parsePx(savedSideRaw, SIDE_DEF);
    if (savedSideRaw !== null && savedSide === 224) savedSide = SIDE_DEF;
    applyWidths(savedRail, savedSide, false);
  } catch (_) {}

  window.addEventListener('resize', function () {
    const cur = readVars();
    applyWidths(cur.rail, cur.side, false);
  });

  let active = null;

  function endDrag() {
    if (!active) return;
    const cur = readVars();
    applyWidths(cur.rail, cur.side, true);
    active.handle.classList.remove('is-dragging');
    document.body.classList.remove('is-col-resizing');
    try { active.handle.releasePointerCapture(active.pointerId); } catch (_) {}
    active = null;
  }

  document.addEventListener('pointerdown', function (e) {
    if (e.button !== 0) return;
    const handle = e.target && e.target.closest ? e.target.closest('.col-resizer') : null;
    if (!handle) return;
    const kind = handle.getAttribute('data-resize');
    if (kind !== 'rail' && kind !== 'sidebar') return;
    e.preventDefault();
    e.stopPropagation();
    const cur = readVars();
    active = { kind, handle, pointerId: e.pointerId, startX: e.clientX, startRail: cur.rail, startSide: cur.side };
    handle.classList.add('is-dragging');
    document.body.classList.add('is-col-resizing');
    try { handle.setPointerCapture(e.pointerId); } catch (_) {}
  }, true);

  window.addEventListener('pointermove', function (e) {
    if (!active) return;
    e.preventDefault();
    const dx = e.clientX - active.startX;
    const wsW = getWsWidth();
    if (active.kind === 'rail') {
      const maxRail = Math.min(RAIL_MAX, Math.max(RAIL_MIN, wsW - active.startSide - MAIN_MIN));
      const nextRail = clamp(active.startRail + dx, RAIL_MIN, maxRail);
      applyWidths(nextRail, active.startSide, false);
    } else {
      const maxSide = Math.min(SIDE_MAX, Math.max(SIDE_MIN, wsW - active.startRail - MAIN_MIN));
      const nextSide = clamp(active.startSide + dx, SIDE_MIN, maxSide);
      applyWidths(active.startRail, nextSide, false);
    }
  });

  window.addEventListener('pointerup', endDrag);
  window.addEventListener('pointercancel', endDrag);
  window.addEventListener('blur', endDrag);

  document.addEventListener('dblclick', function (e) {
    const handle = e.target && e.target.closest ? e.target.closest('.col-resizer') : null;
    if (!handle) return;
    const kind = handle.getAttribute('data-resize');
    const cur = readVars();
    if (kind === 'rail') applyWidths(RAIL_DEF, cur.side, true);
    else if (kind === 'sidebar') applyWidths(cur.rail, SIDE_DEF, true);
  }, true);
})();
"#;

#[component]
pub fn App() -> Element {
    let mut state = use_signal(AppState::initial_loading);
    let mut last_fx = use_signal(|| 0u64);
    let mut last_sync_tick = use_signal(|| 0u64);

    // One-time DOM setup: restore theme/density/column widths from localStorage,
    // focus root, attach drag/resize shims, and trigger the async browser scan.
    use_effect(move || {
        document::eval("setTimeout(() => document.getElementById('app-root')?.focus({preventScroll:true}), 90);");
        document::eval(
            "window.__mnDragIds = null; if (!window.__mnDragHooked) { window.__mnDragHooked = true; document.addEventListener('dragstart', function (e) { try { if (window.__mnDragIds && e.dataTransfer) { e.dataTransfer.setData('text/plain', window.__mnDragIds); e.dataTransfer.effectAllowed = 'move'; } } catch (_) {} }, true); }",
        );
        document::eval(COL_RESIZE_JS);
        spawn(async move {
            if let Ok(val) = document::eval(
                "try { return (localStorage.getItem('markbay-theme') || '') + '|' + (localStorage.getItem('markbay-density') || '') + '|' + (localStorage.getItem('markbay-lang') || ''); } catch (_) { return '||'; }",
            )
            .await
            {
                if let Some(raw) = val.as_str() {
                    let mut parts = raw.splitn(3, '|');
                    let theme_str = parts.next().unwrap_or("");
                    let density_str = parts.next().unwrap_or("");
                    let lang_str = parts.next().unwrap_or("");
                    let mut s = state.write();
                    if theme_str == "dark" {
                        s.set_theme(Theme::Dark);
                    }
                    if density_str == "compact" {
                        s.set_density(Density::Compact);
                    }
                    if let Some(lang) = Lang::from_code(lang_str) {
                        s.set_lang_silent(lang);
                    }
                }
            }
        });
        spawn(async move {
            // On macOS, let Cocoa finish activating the visible window before
            // touching TCC-protected Chrome/Edge directories so any system
            // consent dialog attaches cleanly on top.
            #[cfg(target_os = "macos")]
            tokio::time::sleep(Duration::from_millis(160)).await;
            if let Ok(snapshot) = spawn_blocking(markbay_core::service::load_workspace).await {
                let live_hints = {
                    let mut s = state.write();
                    s.apply_loaded_snapshot(snapshot);
                    crate::live::hints_from_state(&s)
                };
                if crate::live::start_error().is_none() {
                    let result =
                        spawn_blocking(move || crate::live::refresh_accounts(live_hints)).await;
                    if let Err(error) = result.map_err(|err| err.to_string()).and_then(|r| r) {
                        state.write().show_toast(error, ToastKind::Error, None);
                    }
                }
            }
        });
    });

    // Run queued focus / scroll / clipboard scripts after the DOM patch.
    use_effect(move || {
        let tick = state.read().fx_tick;
        if tick != 0 && tick != last_fx() {
            let js = state.read().fx_js.clone();
            last_fx.set(tick);
            document::eval(&js);
        }
    });

    // Push queued edits immediately to connected browser profiles.
    use_effect(move || {
        let tick = state.read().sync_tick;
        if tick != 0 && tick != last_sync_tick() {
            last_sync_tick.set(tick);
            let (data_dir, requests) = {
                let mut s = state.write();
                (s.data_dir.clone(), s.take_pending_sync())
            };
            run_live_sync_batch(state, data_dir, requests);
        }
    });

    // Background poll: live bridge connection status, profile probes, remote edits & toast expiry.
    use_future(move || async move {
        let mut last_hints_epoch = 0u64;
        let mut poll_tick = 0u64;
        loop {
            let fast = {
                let s = state.peek();
                let active_pending = s
                    .active_setup_account
                    .as_deref()
                    .is_some_and(|id| !s.live_connected.contains(id));
                matches!(s.modal, Some(Modal::Sync | Modal::Copy(_))) || active_pending
            };
            tokio::time::sleep(Duration::from_millis(if fast { 450 } else { 1000 })).await;
            poll_tick = poll_tick.wrapping_add(1);
            let should_retry_access = {
                let s = state.peek();
                !s.loading && !s.access_denied.is_empty() && poll_tick.is_multiple_of(2)
            };
            if should_retry_access {
                if let Ok(snapshot) = spawn_blocking(markbay_core::service::load_workspace).await {
                    if state.peek().should_apply_access_recovery(&snapshot) {
                        state.write().apply_loaded_snapshot(snapshot);
                    }
                }
            }
            let hints_update = {
                let s = state.peek();
                if s.hints_epoch != last_hints_epoch {
                    Some((s.hints_epoch, crate::live::hints_from_state(&s)))
                } else {
                    None
                }
            };
            if let Some((epoch, live_hints)) = hints_update {
                last_hints_epoch = epoch;
                if crate::live::start_error().is_none() {
                    let result =
                        spawn_blocking(move || crate::live::refresh_accounts(live_hints)).await;
                    if let Err(error) = result.map_err(|err| err.to_string()).and_then(|r| r) {
                        state.write().show_toast(error, ToastKind::Error, None);
                    }
                }
            }
            let probe_targets = {
                let s = state.peek();
                let modal_open = matches!(s.modal, Some(Modal::Sync | Modal::Copy(_)));
                if modal_open && poll_tick.is_multiple_of(8) {
                    Some((s.probe_targets(), s.data_dir.clone()))
                } else if poll_tick.is_multiple_of(2) {
                    s.active_setup_account
                        .as_deref()
                        .filter(|id| !s.live_connected.contains(*id))
                        .and_then(|id| s.probe_target(id))
                        .map(|target| (vec![target], s.data_dir.clone()))
                } else {
                    None
                }
            };
            let refreshed_probes = if let Some((targets, data_dir)) = probe_targets {
                spawn_blocking(move || {
                    crate::live::probe_all_accounts(
                        targets
                            .iter()
                            .map(|(id, path)| (id.as_str(), path.as_path())),
                        &data_dir,
                    )
                })
                .await
                .ok()
            } else {
                None
            };
            let connected = crate::live::connected_accounts();
            let outdated = crate::live::outdated_accounts();
            let live_error = crate::live::start_error();
            let remote_updates = crate::live::drain_remote_updates(&state.peek());
            let (need_toast, need_live, need_probes, newly_outdated) = {
                let s = state.peek();
                let newly_outdated = outdated
                    .iter()
                    .find(|id| {
                        !s.bridge_outdated.contains(*id)
                            && s.accounts.iter().any(|a| a.id() == id.as_str())
                    })
                    .cloned();
                (
                    s.toast_expires
                        .map(|expires| Instant::now() >= expires)
                        .unwrap_or(false),
                    s.live_connected != connected
                        || s.live_error != live_error
                        || s.bridge_outdated != outdated,
                    refreshed_probes.as_ref().is_some_and(|next| {
                        next.iter()
                            .any(|(id, probe)| s.bridge_probes.get(id) != Some(probe))
                    }),
                    newly_outdated,
                )
            };
            if need_toast || need_live || need_probes || !remote_updates.is_empty() {
                let mut s = state.write();
                if need_live {
                    s.live_connected = connected;
                    s.live_error = live_error;
                    s.bridge_outdated = outdated;
                    if let Some(account_id) = newly_outdated {
                        let message = crate::i18n::tr(s.lang).bridge_outdated_toast;
                        s.show_toast(
                            message,
                            ToastKind::Error,
                            Some(ToastAction::SetupAccount(account_id)),
                        );
                    }
                }
                if let Some(next_probes) = refreshed_probes {
                    if need_probes {
                        s.bridge_probes.extend(next_probes);
                    }
                }
                for (account_id, scopes) in remote_updates {
                    s.apply_remote_snapshot(&account_id, &scopes);
                }
                s.expire_toast_if_needed();
            }
        }
    });

    // Shell-level memos: each one filters the whole AppState down to a value the
    // shell actually renders. The root no longer reads AppState directly, so a
    // selection/search tick cannot re-execute the entire window.
    let empty = use_memo(move || state.read().accounts.is_empty());
    let theme = use_memo(move || state.read().theme.as_str());
    let density = use_memo(move || state.read().density.as_str());
    let lang = use_memo(move || state.read().lang);
    let doc_title = use_memo(move || state.read().lang.doc_title());
    let dragging = use_memo(move || state.read().drag.is_some());
    let app_cls = if dragging() { "app is-dragging" } else { "app" };

    // The key memo runs cheaply on state changes; the data memo only reads the
    // key and uses `peek` for the payload, so it rebuilds only on real list
    // changes (account/view/search/tree revision), never on selection ticks.
    let tree_key = use_memo(move || tree_key(&state.read()));
    let tree_data = use_memo(move || {
        let _ = tree_key();
        let st = state.peek();
        SharedTreeData(Arc::new(build_tree_data(&st)))
    });
    let list_key = use_memo(move || list_model_key(&state.read()));
    let next_generation = use_hook(|| Rc::new(Cell::new(0u64)));
    let list_data = use_memo(move || {
        let _ = list_key();
        let tree = tree_data();
        let generation = next_generation.get().wrapping_add(1);
        next_generation.set(generation);
        let st = state.peek();
        SharedListData(Arc::new(build_list_data(&st, tree, generation)))
    });

    rsx! {
        document::Title { "{doc_title}" }
        GlobalStyle {}
        div {
            class: "{app_cls}",
            id: "app-root",
            "data-theme": "{theme}",
            "data-density": "{density}",
            tabindex: "-1",
            onclick: move |_| {
                document::eval("setTimeout(() => { const a = document.activeElement; if (!a || a === document.body || a === document.documentElement) document.getElementById('app-root')?.focus({preventScroll:true}); }, 0);");
            },
            onkeydown: move |evt: KeyboardEvent| key_shortcut(state, evt),
            oncontextmenu: move |evt: MouseEvent| { evt.prevent_default(); },
            if empty() {
                EmptyWorkspacePane { state }
            } else {
                TopbarPane { state }
                WorkspacePane { state, data: list_data, lang }
            }
            MenuPane { state }
            ModalPane { state }
            if empty() {
                ToastPane { state }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Text highlighting helper
// ---------------------------------------------------------------------------

fn highlighted_text(text: &str, query: &str) -> Element {
    if query.trim().is_empty() {
        return rsx! { "{text}" };
    }
    let segs = highlight_segments(text, query);
    rsx! {
        for (idx, (seg, hit)) in segs.into_iter().enumerate() {
            if hit {
                mark { class: "hl", key: "{idx}", "{seg}" }
            } else {
                span { key: "{idx}", "{seg}" }
            }
        }
    }
}

fn browser_icon(browser: Browser, extra: &str) -> Element {
    match browser {
        Browser::Chrome => icon("chrome", &format!("b-ic chrome {extra}")),
        Browser::Edge => icon("edge", &format!("b-ic edge {extra}")),
    }
}

/// Show the browser's cached real account picture when one exists, otherwise
/// fall back to the colored initial built by the surrounding avatar element.
fn avatar_face(data_url: Option<Arc<str>>, initial: &str) -> Element {
    if let Some(src) = data_url {
        rsx! {
            img {
                class: "avatar-img",
                src: "{src}",
                alt: "",
                draggable: "false",
            }
        }
    } else {
        rsx! { "{initial}" }
    }
}
