//! Dioxus 0.7 desktop UI for MarkBay: account-first Chrome / Edge bookmark workbench.
//!
//! Three-zone architecture:
//!   Account Rail -> Current-Account Sidebar -> Main Workspace (+ Floating Action Pill)
//! All edits live in staged in-memory clones inside `state::AppState`; only
//! `markbay_core::service::save_targets` ever writes browser files.

use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::task::spawn_blocking;

use dioxus::prelude::*;
use markbay_core::guard::{browser_running, quit_browser, BrowserRunning};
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
mod transfer;
mod workspace;

use confirm::{modal_confirm, modal_help};
use dialogs::{modal_head, modal_layer};
use keyboard::{key_shortcut, search_keydown};
use menus::{menu_layer, toast_view};
use navigation::{account_rail, empty_workspace, sidebar, topbar};
use save::{modal_backups, modal_save, modal_saved};
use sync::modal_sync;
use workspace::main_area;

const CSS: &str = include_str!("../assets/main.css");

#[component]
fn GlobalStyle() -> Element {
    rsx! {
        document::Style { {CSS} }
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
    let mut state = use_signal(AppState::load);
    let mut last_fx = use_signal(|| 0u64);

    // One-time DOM setup: restore theme/density/column widths from localStorage,
    // focus root, and attach drag/resize shims.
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

    // Background poll: real process guard + toast expiry.
    use_future(move || async move {
        loop {
            let fast = {
                let s = state.read();
                s.modal.as_ref().map(|m| m.is_save_like()).unwrap_or(false)
                    || matches!(
                        s.menu.as_ref().map(|m| &m.kind),
                        Some(MenuKind::BrowserStatus)
                    )
            };
            tokio::time::sleep(Duration::from_millis(if fast { 450 } else { 1500 })).await;
            let Ok(running) = spawn_blocking(browser_running).await else {
                continue;
            };
            let live_hints = {
                let s = state.read();
                crate::live::hints_from_state(&s)
            };
            crate::live::refresh_accounts(live_hints);
            crate::live::poll_idle();
            let connected = crate::live::connected_accounts();
            let live_error = crate::live::start_error();
            let (need_running, need_toast, need_live) = {
                let s = state.read();
                (
                    s.running != running,
                    s.toast_expires
                        .map(|expires| Instant::now() >= expires)
                        .unwrap_or(false),
                    s.live_connected != connected || s.live_error != live_error,
                )
            };
            if need_running || need_toast || need_live {
                let mut s = state.write();
                if need_running {
                    s.running = running;
                }
                if need_live {
                    s.live_connected = connected;
                    s.live_error = live_error;
                }
                s.expire_toast_if_needed();
            }
        }
    });

    let st = state.read();
    let empty = st.accounts.is_empty();
    let index = st
        .current_account()
        .and_then(|a| a.staged.as_deref())
        .map(TreeIndex::build);
    let theme = st.theme.as_str();
    let density = st.density.as_str();
    let lang = st.lang;
    let doc_title = lang.doc_title();
    let app_cls = if st.drag.is_some() {
        "app is-dragging"
    } else {
        "app"
    };

    rsx! {
        document::Title { "{doc_title}" }
        GlobalStyle {}
        div {
            class: "{app_cls}",
            id: "app-root",
            "inert": matches!(st.modal, Some(Modal::Saving)).then_some("true"),
            "data-theme": "{theme}",
            "data-density": "{density}",
            tabindex: "-1",
            onclick: move |_| {
                document::eval("setTimeout(() => { const a = document.activeElement; if (!a || a === document.body || a === document.documentElement) document.getElementById('app-root')?.focus({preventScroll:true}); }, 0);");
            },
            onkeydown: move |evt: KeyboardEvent| key_shortcut(state, evt),
            oncontextmenu: move |evt: MouseEvent| { evt.prevent_default(); },
            if empty {
                {empty_workspace(&st, state)}
            } else {
                {topbar(&st, state)}
                div { class: "workspace",
                    {account_rail(&st, state)}
                    div {
                        class: "col-resizer",
                        "data-resize": "rail",
                        role: "separator",
                        aria_orientation: "vertical",
                        aria_label: lang.resize_left_title(),
                        title: lang.resize_left_title(),
                        onclick: move |evt: MouseEvent| evt.stop_propagation(),
                    }
                    {sidebar(&st, state, index.as_ref())}
                    div {
                        class: "col-resizer",
                        "data-resize": "sidebar",
                        role: "separator",
                        aria_orientation: "vertical",
                        aria_label: lang.resize_mid_title(),
                        title: lang.resize_mid_title(),
                        onclick: move |evt: MouseEvent| evt.stop_propagation(),
                    }
                    {main_area(&st, state, index.as_ref())}
                }
            }
            {menu_layer(&st, state)}
            {modal_layer(&st, state)}
            if empty {
                {toast_view(&st, state)}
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
