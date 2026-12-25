//! Dioxus 0.7 desktop UI for MarkBay: account-first Chrome / Edge bookmark workbench.
//!
//! Three-zone architecture:
//!   Account Rail -> Current-Account Sidebar -> Main Workspace (+ Floating Action Pill)
//! All edits live in staged in-memory clones inside `state::AppState`; only
//! `markbay_core::service::save_targets` ever writes browser files.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dioxus::prelude::*;
use markbay_core::guard::{browser_running, quit_browser, BrowserRunning};
use markbay_core::model::Browser;
use markbay_core::ops;

use crate::i18n::{tr, Lang};
use crate::icons::icon;
use crate::state::*;

const CSS: &str = include_str!("../assets/main.css");

/// Run blocking OS/process work on a worker thread without adding `tokio/rt`.
async fn run_blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let slot = Arc::new(Mutex::new(None));
    let worker_slot = Arc::clone(&slot);
    std::thread::spawn(move || {
        let value = work();
        if let Ok(mut guard) = worker_slot.lock() {
            *guard = Some(value);
        }
    });
    loop {
        if let Ok(mut guard) = slot.lock() {
            if let Some(value) = guard.take() {
                return Some(value);
            }
        } else {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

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
  const RAIL_DEF = 112, RAIL_MIN = 80, RAIL_MAX = 260;
  const SIDE_DEF = 224, SIDE_MIN = 176, SIDE_MAX = 440;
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
    const savedRail = parsePx(localStorage.getItem(RAIL_KEY), RAIL_DEF);
    const savedSide = parsePx(localStorage.getItem(SIDE_KEY), SIDE_DEF);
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
                    || matches!(s.menu.as_ref().map(|m| &m.kind), Some(MenuKind::BrowserStatus))
            };
            tokio::time::sleep(Duration::from_millis(if fast { 450 } else { 1500 })).await;
            let Some(running) = run_blocking(browser_running).await else { continue };
            let need_running = state.read().running != running;
            let need_toast = state
                .read()
                .toast_expires
                .map(|expires| Instant::now() >= expires)
                .unwrap_or(false);
            if need_running || need_toast {
                let mut s = state.write();
                if need_running {
                    s.running = running;
                }
                s.expire_toast_if_needed();
            }
        }
    });

    let st = state.read();
    let empty = st.accounts.is_empty();
    let theme = st.theme.as_str();
    let density = st.density.as_str();
    let lang = st.lang;
    let doc_title = lang.doc_title();
    let app_cls = if st.drag.is_some() { "app is-dragging" } else { "app" };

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
                    {sidebar(&st, state)}
                    div {
                        class: "col-resizer",
                        "data-resize": "sidebar",
                        role: "separator",
                        aria_orientation: "vertical",
                        aria_label: lang.resize_mid_title(),
                        title: lang.resize_mid_title(),
                        onclick: move |evt: MouseEvent| evt.stop_propagation(),
                    }
                    {main_area(&st, state)}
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

// ---------------------------------------------------------------------------
// Keyboard handling
// ---------------------------------------------------------------------------

fn search_keydown(mut state: Signal<AppState>, evt: KeyboardEvent) {
    match evt.key() {
        Key::ArrowDown => {
            evt.prevent_default();
            state.write().move_focus(1);
        }
        Key::ArrowUp => {
            evt.prevent_default();
            state.write().move_focus(-1);
        }
        Key::Enter => {
            evt.prevent_default();
            if state.read().focus.is_none() {
                state.write().move_focus(1);
            }
            state.write().open_focused();
        }
        _ => {}
    }
}

fn key_shortcut(mut state: Signal<AppState>, evt: KeyboardEvent) {
    let key = evt.key();
    let mods = evt.modifiers();
    let ctrl = mods.contains(Modifiers::CONTROL) || mods.contains(Modifiers::META);
    let shift = mods.contains(Modifiers::SHIFT);
    let alt = mods.contains(Modifiers::ALT);
    let lower = match &key {
        Key::Character(c) => c.to_lowercase(),
        _ => String::new(),
    };

    // Escape closes layers top-down, then clears search / selection.
    if key == Key::Escape {
        let mut s = state.write();
        if s.modal.is_some() {
            s.close_modal();
            evt.prevent_default();
            return;
        }
        if s.menu.is_some() {
            s.close_menu();
            evt.prevent_default();
            return;
        }
        if s.renaming.is_some() {
            return;
        }
        if !s.search.is_empty() {
            s.clear_search();
            evt.prevent_default();
            return;
        }
        if !s.selection.is_empty() {
            s.clear_selection();
            evt.prevent_default();
        }
        return;
    }

    let search_focused = {
        let s = state.read();
        if s.renaming.is_some() || s.modal.is_some() {
            return;
        }
        s.search_focused
    };
    if search_focused {
        if ctrl && lower == "k" {
            evt.prevent_default();
            state.write().focus_search();
        } else if ctrl && lower == "j" {
            evt.prevent_default();
            state.write().open_account_switcher();
        }
        return;
    }

    if ctrl {
        match lower.as_str() {
            "k" => {
                evt.prevent_default();
                state.write().focus_search();
                return;
            }
            "j" => {
                evt.prevent_default();
                state.write().open_account_switcher();
                return;
            }
            "s" => {
                evt.prevent_default();
                state.write().open_save_dialog();
                return;
            }
            "z" => {
                evt.prevent_default();
                if shift {
                    state.write().redo();
                } else {
                    state.write().undo();
                }
                return;
            }
            "y" => {
                evt.prevent_default();
                state.write().redo();
                return;
            }
            "a" => {
                evt.prevent_default();
                state.write().select_all();
                return;
            }
            "c" if shift => {
                evt.prevent_default();
                state.write().open_copy_dialog();
                return;
            }
            "c" => {
                if !state.read().selection.is_empty() {
                    evt.prevent_default();
                    state.write().copy_selected_urls();
                    return;
                }
            }
            "m" if shift => {
                evt.prevent_default();
                state.write().open_move_dialog();
                return;
            }
            "n" if shift => {
                evt.prevent_default();
                state.write().create_new_folder();
                return;
            }
            "n" => {
                evt.prevent_default();
                state.write().open_new_bookmark();
                return;
            }
            _ => {}
        }
    }

    if alt {
        match key {
            Key::ArrowUp => {
                evt.prevent_default();
                state.write().nudge_focused(-1);
                return;
            }
            Key::ArrowDown => {
                evt.prevent_default();
                state.write().nudge_focused(1);
                return;
            }
            _ => {}
        }
    }

    match key {
        Key::F2 => {
            evt.prevent_default();
            let selected = state.read().top_selected();
            if selected.len() == 1 {
                let id = selected[0].id.clone();
                state.write().start_rename(&id);
            } else {
                state.write().show_toast("一次只能重命名一项。", ToastKind::Info, None);
            }
        }
        Key::Delete => {
            evt.prevent_default();
            state.write().delete_selected();
        }
        Key::ArrowDown => {
            evt.prevent_default();
            if shift {
                state.write().move_focus_extend(1);
            } else {
                state.write().move_focus(1);
            }
        }
        Key::ArrowUp => {
            evt.prevent_default();
            if shift {
                state.write().move_focus_extend(-1);
            } else {
                state.write().move_focus(-1);
            }
        }
        Key::Enter => {
            if state.read().focus.is_some() {
                evt.prevent_default();
                state.write().open_focused();
            }
        }
        Key::Character(ref c) if c == " " => {
            if state.read().focus.is_some() {
                evt.prevent_default();
                state.write().toggle_focus_selection();
            }
        }
        Key::Character(ref c) if c == "?" => {
            evt.prevent_default();
            state.write().open_help();
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Top Command Bar
// ---------------------------------------------------------------------------

fn brand() -> Element {
    rsx! {
        div { class: "brand", title: "MarkBay", aria_label: "MarkBay",
            div { class: "brand-mark", {icon("brand", "")} }
        }
    }
}

fn topbar(st: &AppState, mut state: Signal<AppState>) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let dirty = st.dirty_total();
    let changed = st.changed_accounts().len();
    let save_label = lang.save_btn_label(changed, dirty);
    let save_title = lang.save_btn_title(changed, dirty);
    let save_cls = if dirty > 0 { "btn primary save-btn has-dirty" } else { "btn save-btn clean" };

    let has_search = !st.search.is_empty();
    let scope_chip = st.current_account().map(|a| {
        (a.loaded.info.browser, a.display_name())
    });

    // Compact Browser Guard Pill state
    let running_count = usize::from(st.running.chrome) + usize::from(st.running.edge);
    let browser_pill_cls = if running_count > 0 {
        "guard-pill running"
    } else {
        "guard-pill ready"
    };
    let browser_pill_label = lang.guard_pill_label(st.running.chrome, st.running.edge);
    let browser_menu_open = matches!(st.menu.as_ref().map(|m| &m.kind), Some(MenuKind::BrowserStatus));
    let guard_cls = if browser_menu_open {
        format!("{browser_pill_cls} open")
    } else {
        browser_pill_cls.to_string()
    };

    let lang_menu_open = matches!(st.menu.as_ref().map(|m| &m.kind), Some(MenuKind::Language));
    let lang_cls = if lang_menu_open { "lang-btn open" } else { "lang-btn" };
    let more_menu_open = matches!(st.menu.as_ref().map(|m| &m.kind), Some(MenuKind::TopMore));
    let more_cls = if more_menu_open { "icon-btn subtle open" } else { "icon-btn subtle" };

    rsx! {
        header { class: "topbar",
            {brand()}

            div { class: "searchbox", id: "search-box",
                {icon("search", "search-icon")}
                if let Some((browser, name)) = scope_chip {
                    button {
                        class: "search-scope",
                        r#type: "button",
                        title: "{t.switch_account} (Ctrl+J)",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().open_account_switcher();
                        },
                        {browser_icon(browser, "xs")}
                        span { class: "search-scope-name", "{name}" }
                    }
                }
                input {
                    id: "search-input",
                    r#type: "text",
                    placeholder: "{t.search_placeholder}",
                    aria_label: "{t.search_aria}",
                    autocomplete: "off",
                    spellcheck: "false",
                    value: "{st.search}",
                    oninput: move |evt: FormEvent| state.write().set_search(evt.value()),
                    onfocus: move |_| { state.write().search_focused = true; },
                    onblur: move |_| { state.write().search_focused = false; },
                    onkeydown: move |evt: KeyboardEvent| search_keydown(state, evt),
                }
                if has_search {
                    button {
                        class: "search-clear",
                        r#type: "button",
                        aria_label: "{t.clear_search}",
                        title: "{t.clear_search} (Esc)",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().clear_search();
                        },
                        {icon("close", "xs")}
                    }
                } else {
                    kbd { class: "search-kbd", "Ctrl K" }
                }
            }

            div { class: "top-actions",
                button {
                    class: "{guard_cls}",
                    r#type: "button",
                    title: "{t.guard_tooltip}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_browser_menu(p.x - 160.0, 52.0);
                    },
                    span { class: "guard-dot" }
                    span { class: "guard-text", "{browser_pill_label}" }
                    {icon("chevron", "guard-chev")}
                }

                button {
                    class: "{save_cls}",
                    r#type: "button",
                    disabled: dirty == 0,
                    title: "{save_title}",
                    onclick: move |_| state.write().open_save_dialog(),
                    if dirty > 0 {
                        {icon("save", "sm")}
                    } else {
                        {icon("check", "sm")}
                    }
                    span { "{save_label}" }
                }

                button {
                    class: "{lang_cls}",
                    r#type: "button",
                    aria_label: "{t.language}",
                    title: "{t.language}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_lang_menu(p.x - 130.0, 52.0);
                    },
                    {icon("globe", "xs")}
                    span { "{lang.short_label()}" }
                }

                button {
                    class: "{more_cls}",
                    r#type: "button",
                    aria_label: "{t.more_menu}",
                    title: "{t.more_menu}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        let p = evt.client_coordinates();
                        state.write().toggle_top_more_menu(p.x - 180.0, 52.0);
                    },
                    {icon("more", "sm")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Empty / no-account workspace
// ---------------------------------------------------------------------------

fn empty_workspace(st: &AppState, mut state: Signal<AppState>) -> Element {
    let t = tr(st.lang);
    let warning_els: Vec<Element> = st
        .warnings
        .iter()
        .map(|w| {
            let text = w.clone();
            rsx! { div { class: "empty-ws-warning", {icon("info", "sm")} span { "{text}" } } }
        })
        .collect();
    let data_dir = st.data_dir.display().to_string();
    rsx! {
        div { class: "empty-workspace",
            div { class: "empty-ws-card",
                div { class: "empty-ws-brand", title: "MarkBay", aria_label: "MarkBay",
                    div { class: "brand-mark", {icon("brand", "")} }
                }
                div { class: "empty-ws-mark", {icon("folder", "")} }
                h1 { "{t.empty_ws_title}" }
                p { "{t.empty_ws_body}" }
                if !warning_els.is_empty() {
                    div { class: "empty-ws-warnings",
                        for el in warning_els { {el} }
                    }
                }
                div { class: "empty-ws-actions",
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().reload_now(),
                        {icon("refresh", "sm")} "{t.rescan_accounts}"
                    }
                    button { class: "btn", r#type: "button", onclick: move |_| state.write().open_help(),
                        {icon("help", "sm")} "{t.help_shortcuts}"
                    }
                }
                div { class: "empty-ws-hint", "{t.empty_ws_hint}" }
                div { class: "empty-ws-path", "{data_dir}" }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Left Loaded-Account Rail
// ---------------------------------------------------------------------------

fn rail_item(st: &AppState, mut state: Signal<AppState>, account: &AccountState) -> Element {
    let id = account.id().to_string();
    let active = st.current == id;
    let pending = account.dirty;
    let name = account.display_name();
    let initial = avatar_initial(&name);
    let color = account_color(&id);
    let browser = account.loaded.info.browser;
    let bcls = browser.as_str();
    let links = account.link_count();
    let read_only = account.loaded.read_only || account.staged.is_none();
    let is_empty_acct = links == 0 && pending == 0;
    let lang = st.lang;
    let t = tr(lang);
    let title = format!("{} · {} · {}", account.label(), account.subtitle(), lang.count_bookmarks(links));
    let aria = if pending > 0 {
        format!("{} ({})", account.label(), lang.count_dirty(pending))
    } else {
        account.label()
    };
    let mut cls = String::from("rail-item");
    if active {
        cls.push_str(" active");
    }
    if is_empty_acct {
        cls.push_str(" is-empty");
    }
    let pending_label = if pending > 99 { "99+".to_string() } else { pending.to_string() };
    let id_click = id.clone();

    rsx! {
        button {
            class: "{cls}",
            r#type: "button",
            aria_label: "{aria}",
            title: "{title}",
            onclick: move |_| state.write().switch_account(&id_click),
            span { class: "rail-active-pill" }
            span { class: "rail-avatar", style: "background:{color}",
                span { class: "rail-initial", "{initial}" }
                span { class: "rail-browser-emblem {bcls}",
                    {browser_icon(browser, "xxs")}
                }
                if read_only {
                    span { class: "rail-lock-badge", title: "{t.readonly}",
                        {icon("lock", "xxs")}
                    }
                }
                if pending > 0 {
                    span { class: "rail-pending", title: "{lang.count_dirty(pending)}", "{pending_label}" }
                }
            }
            span { class: "rail-name", "{name}" }
        }
    }
}

fn account_rail(st: &AppState, mut state: Signal<AppState>) -> Element {
    let chrome_count = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Chrome).count();
    let edge_count = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Edge).count();
    let chrome_dirty: usize = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Chrome).map(|a| a.dirty).sum();
    let edge_dirty: usize = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Edge).map(|a| a.dirty).sum();

    let visible = st.rail_visible_accounts();
    let chrome_items: Vec<Element> = visible
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Chrome)
        .map(|a| rail_item(st, state, a))
        .collect();
    let edge_items: Vec<Element> = visible
        .iter()
        .filter(|a| a.loaded.info.browser == Browser::Edge)
        .map(|a| rail_item(st, state, a))
        .collect();

    let show_group_headers = st.rail_filter == RailFilter::All && !chrome_items.is_empty() && !edge_items.is_empty();
    let empty_count = st.empty_account_count();
    let hide_empty = st.hide_empty_accounts;

    let t = tr(st.lang);
    let all_cls = if st.rail_filter == RailFilter::All { "rail-seg-btn active" } else { "rail-seg-btn" };
    let chr_cls = if st.rail_filter == RailFilter::Browser(Browser::Chrome) { "rail-seg-btn active" } else { "rail-seg-btn" };
    let edg_cls = if st.rail_filter == RailFilter::Browser(Browser::Edge) { "rail-seg-btn active" } else { "rail-seg-btn" };

    rsx! {
        aside { class: "account-rail", aria_label: "{t.bookmarks}",
            div { class: "rail-filter-bar", role: "tablist", aria_label: "{t.all}",
                button {
                    class: "{all_cls}", r#type: "button", title: "{t.all} ({st.accounts.len()})",
                    onclick: move |_| state.write().set_rail_filter(RailFilter::All),
                    "{t.all}"
                }
                div { class: "rail-seg-row",
                    button {
                        class: "{chr_cls}", r#type: "button",
                        title: if chrome_dirty > 0 { format!("Chrome ({chrome_count} · {chrome_dirty})") } else { format!("Chrome ({chrome_count})") },
                        onclick: move |_| state.write().set_rail_filter(RailFilter::Browser(Browser::Chrome)),
                        {browser_icon(Browser::Chrome, "xs")}
                        if chrome_dirty > 0 { span { class: "rail-mini-dot" } }
                    }
                    button {
                        class: "{edg_cls}", r#type: "button",
                        title: if edge_dirty > 0 { format!("Edge ({edge_count} · {edge_dirty})") } else { format!("Edge ({edge_count})") },
                        onclick: move |_| state.write().set_rail_filter(RailFilter::Browser(Browser::Edge)),
                        {browser_icon(Browser::Edge, "xs")}
                        if edge_dirty > 0 { span { class: "rail-mini-dot" } }
                    }
                }
            }

            div { class: "rail-scroll",
                if show_group_headers {
                    div { class: "rail-group-label", "CHROME" }
                }
                for el in chrome_items { {el} }
                if show_group_headers {
                    div { class: "rail-group-label", "EDGE" }
                }
                for el in edge_items { {el} }
                if visible.is_empty() {
                    div { class: "rail-empty", "{t.rail_no_match}" }
                }
            }

            div { class: "rail-footer",
                button {
                    class: "rail-tool-btn",
                    r#type: "button",
                    title: "{t.switch_account} (Ctrl+J)",
                    aria_label: "{t.switch_account}",
                    onclick: move |_| state.write().open_account_switcher(),
                    {icon("switch", "sm")}
                }
                if empty_count > 0 || hide_empty {
                    button {
                        class: if hide_empty { "rail-tool-btn active" } else { "rail-tool-btn" },
                        r#type: "button",
                        title: if hide_empty { t.show_empty } else { t.hide_empty },
                        aria_label: if hide_empty { t.show_empty } else { t.hide_empty },
                        onclick: move |_| state.write().toggle_hide_empty_accounts(),
                        {icon(if hide_empty { "eye" } else { "eye-off" }, "sm")}
                    }
                }
                button {
                    class: "rail-tool-btn",
                    r#type: "button",
                    title: "{t.rescan_accounts}",
                    aria_label: "{t.rescan_accounts}",
                    onclick: move |_| state.write().refresh_clicked(),
                    {icon("refresh", "sm")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Current-Account Sidebar
// ---------------------------------------------------------------------------

fn smart_item(
    mut state: Signal<AppState>,
    icon_name: &'static str,
    label: &'static str,
    count: usize,
    active: bool,
    warn_badge: bool,
    view: View,
) -> Element {
    let cls = if active { "side-item side-smart active" } else { "side-item side-smart" };
    let count_cls = if warn_badge && count > 0 && !active {
        "side-count attention"
    } else {
        "side-count"
    };
    rsx! {
        button {
            class: "{cls}", r#type: "button",
            onclick: move |_| state.write().navigate_smart(view.clone()),
            {icon(icon_name, "sm")}
            span { class: "side-label", "{label}" }
            span { class: "{count_cls}", "{count}" }
        }
    }
}

fn side_row_view(st: &AppState, mut state: Signal<AppState>, account: &AccountState, side: &SideRow) -> Element {
    let row = &side.row;
    let id = row.id.clone();
    let active = st.search.trim().is_empty()
        && matches!(&account.view, View::Folder(fid) if fid == &row.id);
    let hover = st
        .drag
        .as_ref()
        .and_then(|d| d.hover.as_ref())
        .map(|(hid, pos)| hid == &row.id && *pos == DropPosition::Inside)
        .unwrap_or(false);
    let mut cls = String::from("side-item side-tree-row");
    if row.is_root {
        cls.push_str(" root");
    }
    if active {
        cls.push_str(" active");
    }
    if hover {
        cls.push_str(" drop-target");
    }
    let pad = 8 + side.depth * 14;
    let title = format!("{}（{} 条书签）", row.path_names.join(" / "), row.link_count);
    let name = row.name.clone();
    let link_count = row.link_count;
    let id_toggle = id.clone();
    let id_label = id.clone();
    let id_ctx = id.clone();
    let id_over = id.clone();
    let id_leave = id.clone();
    let id_drop = id.clone();
    let chev_cls = if side.expanded { "side-chev open" } else { "side-chev" };
    let chev_label = if side.expanded { "收起" } else { "展开" };
    let folder_ic = if active || side.expanded { "folder-open" } else { "folder" };

    rsx! {
        div {
            class: "{cls}",
            style: "padding-left:{pad}px",
            oncontextmenu: move |evt: MouseEvent| {
                evt.prevent_default();
                evt.stop_propagation();
                let p = evt.client_coordinates();
                state.write().open_folder_menu(&id_ctx, p.x, p.y);
            },
            ondragover: move |evt: DragEvent| {
                if state.write().drag_over_pos(&id_over, DropPosition::Inside) {
                    evt.prevent_default();
                }
            },
            ondragleave: move |_| { state.write().drag_leave(&id_leave); },
            ondrop: move |evt: DragEvent| {
                evt.prevent_default();
                state.write().drop_on(&id_drop, DropPosition::Inside);
            },
            if side.depth > 0 {
                for d in 0..side.depth {
                    span { class: "tree-guide", key: "{d}", style: format!("left:{}px", 15 + d * 14) }
                }
            }
            if side.has_subfolders {
                button {
                    class: "{chev_cls}", r#type: "button", aria_label: "{chev_label} {name}", title: "{chev_label} {name}",
                    onclick: move |evt: MouseEvent| {
                        evt.stop_propagation();
                        state.write().toggle_expanded(&id_toggle);
                    },
                    {icon("chevron", "xs")}
                }
            } else {
                span { class: "side-chev-spacer" }
            }
            button {
                class: "side-label-btn", r#type: "button", title: "{title}",
                onclick: move |_| state.write().navigate_folder(&id_label),
                {icon(folder_ic, "folder-ic sm")}
                span { class: "side-label", "{name}" }
                if link_count > 0 {
                    span { class: "side-count", "{link_count}" }
                } else if !row.is_root {
                    span { class: "side-count zero", "空" }
                }
            }
        }
    }
}

fn sidebar(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(account) = st.current_account() else {
        return rsx! {};
    };
    let index = account.staged.as_ref().map(TreeIndex::build);
    let file = account.staged.as_ref();
    let all_count = file.map(|f| f.link_count()).unwrap_or(0);
    let dup_count = file.map(|f| ops::duplicate_groups(f).len()).unwrap_or(0);
    let empty_count = file.map(|f| ops::empty_folder_ids(f).len()).unwrap_or(0);
    let folder_total = index
        .as_ref()
        .map(|idx| idx.rows.iter().filter(|r| r.is_folder && !r.is_root).count())
        .unwrap_or(0);
    let search_empty = st.search.trim().is_empty();
    let active_view = &account.view;
    let all_active = search_empty && matches!(active_view, View::All);
    let dups_active = search_empty && matches!(active_view, View::Duplicates);
    let empty_active = search_empty && matches!(active_view, View::Empty);

    let acct_id = account.id().to_string();
    let name = account.display_name();
    let initial = avatar_initial(&name);
    let color = account_color(&acct_id);
    let browser = account.loaded.info.browser;
    let pending = account.dirty;
    let editable = account.editable();

    let tree: Vec<SideRow> = index
        .as_ref()
        .map(|idx| side_rows(idx, &account.expanded))
        .unwrap_or_default();
    let tree_els: Vec<Element> = tree
        .iter()
        .map(|side| side_row_view(st, state, account, side))
        .collect();
    let backup_count = st.backups.len();

    let lang = st.lang;
    let t = tr(lang);
    let subtitle = if account.loaded.info.signed_in {
        account.subtitle()
    } else {
        lang.account_subtitle_local(account.loaded.info.browser.label())
    };
    let bm_label = lang.count_bookmarks(all_count);
    let folder_label = lang.count_folders(folder_total);
    let dirty_label = lang.count_dirty(pending);

    rsx! {
        aside { class: "sidebar", aria_label: "{t.bookmarks}",
            div { class: "sidebar-top",
                button {
                    class: "acct-card",
                    r#type: "button",
                    title: "{t.switch_account} (Ctrl+J)",
                    onclick: move |_| state.write().open_account_switcher(),
                    div { class: "acct-avatar", style: "background:{color}", "{initial}" }
                    div { class: "acct-info",
                        div { class: "acct-name-row",
                            span { class: "acct-name", "{name}" }
                            if !editable {
                                span { class: "acct-ro-tag", {icon("lock", "xxs")} "{t.readonly}" }
                            }
                        }
                        div { class: "acct-sub",
                            {browser_icon(browser, "xxs")}
                            span { "{subtitle}" }
                        }
                    }
                    span { class: "acct-switch-ic", {icon("switch", "xs")} }
                }
                if pending > 0 {
                    div { class: "acct-dirty-strip",
                        span { class: "acct-dirty-dot" }
                        span { class: "acct-dirty-text", "{dirty_label}" }
                        button {
                            class: "acct-discard-btn",
                            r#type: "button",
                            title: "{t.restore_short}",
                            onclick: move |_| state.write().request_discard_account(&acct_id),
                            "{t.restore_short}"
                        }
                    }
                } else {
                    div { class: "acct-stats-strip",
                        span { "{bm_label}" }
                        span { class: "stats-dot", "·" }
                        span { "{folder_label}" }
                    }
                }
            }

            div { class: "sidebar-scroll",
                div { class: "side-section-head",
                    span { class: "side-section-label", "{t.views}" }
                }
                {smart_item(state, "grid", t.all_bookmarks, all_count, all_active, false, View::All)}
                {smart_item(state, "duplicates", t.duplicates, dup_count, dups_active, true, View::Duplicates)}
                {smart_item(state, "empty", t.empty_folders, empty_count, empty_active, true, View::Empty)}

                div { class: "side-section-head tree-head",
                    span { class: "side-section-label", "{t.bookmarks}" }
                    if editable {
                        button {
                            class: "side-add-btn",
                            r#type: "button",
                            title: "{t.new_folder} (Ctrl+Shift+N)",
                            aria_label: "{t.new_folder}",
                            onclick: move |_| state.write().create_new_folder(),
                            {icon("folder-plus", "xs")}
                        }
                    }
                }
                if tree_els.is_empty() {
                    div { class: "side-empty-tree", "{t.side_empty_tree}" }
                }
                for el in tree_els { {el} }
            }

            div { class: "sidebar-foot",
                button {
                    class: "foot-btn", r#type: "button",
                    onclick: move |_| state.write().open_backups(),
                    {icon("backup", "sm")}
                    span { "{t.backups_restore}" }
                    if backup_count > 0 {
                        span { class: "foot-count", "{backup_count}" }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Main Workspace Area
// ---------------------------------------------------------------------------

fn account_prefix(account: &AccountState) -> Element {
    let browser = account.loaded.info.browser;
    let label = account.display_name();
    rsx! {
        div { class: "crumb-prefix",
            {browser_icon(browser, "xs")}
            span { "{label}" }
        }
    }
}

fn crumb_node(mut state: Signal<AppState>, item: (String, String, bool)) -> Element {
    let (id, name, current) = item;
    if current {
        rsx! {
            span { class: "crumb-sep", {icon("chevron", "xxs")} }
            span { class: "crumb-title-static", "{name}" }
        }
    } else {
        rsx! {
            span { class: "crumb-sep", {icon("chevron", "xxs")} }
            button {
                class: "crumb", r#type: "button", title: "回到 {name}",
                onclick: move |_| state.write().navigate_folder(&id),
                "{name}"
            }
        }
    }
}

fn folder_crumbs(state: Signal<AppState>, path_ids: &[String], path_names: &[String]) -> Element {
    let last = path_names.len().saturating_sub(1);
    let items: Vec<(String, String, bool)> = path_names
        .iter()
        .enumerate()
        .map(|(i, name)| (path_ids.get(i).cloned().unwrap_or_default(), name.clone(), i == last))
        .collect();
    rsx! {
        for item in items { {crumb_node(state, item)} }
    }
}

fn main_head(st: &AppState, mut state: Signal<AppState>, account: &AccountState, model: &ListModel) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let editable = account.editable();
    let has_rows = !model.rows.is_empty();
    let density_icon = match st.density {
        Density::Comfortable => "density-compact",
        Density::Compact => "density-comfort",
    };
    let density_title = match st.density {
        Density::Comfortable => t.density_to_compact,
        Density::Compact => t.density_to_comfort,
    };

    let density_btn = if has_rows {
        let active_compact = st.density == Density::Compact;
        rsx! {
            button {
                class: if active_compact { "btn sm density-btn active" } else { "btn sm density-btn" },
                r#type: "button",
                title: "{density_title}",
                aria_label: "{density_title}",
                onclick: move |_| state.write().toggle_density(),
                {icon(density_icon, "xs")}
                span { if active_compact { "{t.density_compact}" } else { "{t.density_comfort}" } }
            }
        }
    } else {
        rsx! {}
    };

    let new_btn = if editable {
        rsx! {
            button {
                class: "btn new-btn",
                r#type: "button",
                title: "{t.new_bookmark} (Ctrl+N) / {t.new_folder} (Ctrl+Shift+N)",
                onclick: move |evt: MouseEvent| {
                    evt.stop_propagation();
                    let p = evt.client_coordinates();
                    state.write().open_new_menu(p.x - 165.0, p.y + 8.0);
                },
                {icon("plus", "sm")}
                span { "{t.new_item}" }
                {icon("chevron", "chev")}
            }
        }
    } else {
        rsx! { span { class: "readonly-pill", {icon("lock", "xxs")} "{t.readonly}" } }
    };

    let head: Element = match model.kind {
        ListKind::Search => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{lang.search_title(&model.query)}" }
                span { class: "head-count", "{lang.count_results(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                button {
                    class: "btn sm",
                    r#type: "button",
                    onclick: move |_| state.write().clear_search(),
                    {icon("close", "xs")} "{t.clear_search}"
                }
            }
        },
        ListKind::Folder => {
            let crumbs = folder_crumbs(state, &model.folder_path_ids, &model.folder_path_names);
            let count = model.rows.len();
            rsx! {
                div { class: "crumbs",
                    {account_prefix(account)}
                    {crumbs}
                    span { class: "head-count", "{lang.count_items(count)}" }
                }
                div { class: "head-actions",
                    {density_btn}
                    {new_btn}
                }
            }
        }
        ListKind::All => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{t.all_bookmarks}" }
                span { class: "head-count", "{lang.count_items(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                {new_btn}
            }
        },
        ListKind::Duplicates => {
            let extra_ids: Vec<&str> = model
                .groups
                .iter()
                .flat_map(|g| g.rows.iter().skip(1).map(|r| r.id.as_str()))
                .collect();
            let extras_count = extra_ids.len();
            let all_extras_selected = extras_count > 0
                && extra_ids.iter().all(|id| st.selection.contains(*id));
            rsx! {
                div { class: "crumbs",
                    {account_prefix(account)}
                    span { class: "crumb-sep", {icon("chevron", "xxs")} }
                    span { class: "crumb-title-static", "{t.duplicates}" }
                    span { class: "head-count", "{lang.count_groups(model.groups.len())}" }
                }
                div { class: "head-actions",
                    {density_btn}
                    if editable && extras_count > 0 {
                        button {
                            class: if all_extras_selected { "btn sm soft active" } else { "btn sm soft" },
                            r#type: "button",
                            onclick: move |_| state.write().select_duplicate_extras(),
                            {icon(if all_extras_selected { "check" } else { "sparkles" }, "xs")}
                            span { "{lang.select_dup_extras_btn(extras_count, all_extras_selected)}" }
                        }
                    }
                }
            }
        }
        ListKind::Empty => rsx! {
            div { class: "crumbs",
                {account_prefix(account)}
                span { class: "crumb-sep", {icon("chevron", "xxs")} }
                span { class: "crumb-title-static", "{t.empty_folders}" }
                span { class: "head-count", "{lang.count_folders(model.rows.len())}" }
            }
            div { class: "head-actions",
                {density_btn}
                if editable && has_rows {
                    button {
                        class: "btn sm soft",
                        r#type: "button",
                        onclick: move |_| state.write().toggle_select_all(),
                        {icon("check", "xs")}
                        span { "{t.select_all_empty}" }
                    }
                }
            }
        },
    };

    rsx! {
        div { class: "main-head", {head} }
    }
}

fn list_toolbar(st: &AppState, mut state: Signal<AppState>, model: &ListModel, editable: bool) -> Element {
    if model.rows.is_empty() {
        return rsx! {};
    }
    let lang = st.lang;
    let t = tr(lang);
    let total = model.rows.len();
    let sel_in_view = model.rows.iter().filter(|r| st.selection.contains(&r.id)).count();
    let all_sel = sel_in_view == total && total > 0;
    let partial_sel = sel_in_view > 0 && sel_in_view < total;
    let chk_cls = if all_sel {
        "check master checked"
    } else if partial_sel {
        "check master partial"
    } else {
        "check master"
    };
    let hint = if sel_in_view > 0 {
        lang.selected_of_total(sel_in_view, total)
    } else {
        match model.kind {
            ListKind::Folder if editable => t.hint_folder_edit.to_string(),
            ListKind::Folder => t.hint_folder_ro.to_string(),
            ListKind::All => t.hint_all.to_string(),
            ListKind::Duplicates => t.hint_dups.to_string(),
            ListKind::Empty => t.hint_empty.to_string(),
            ListKind::Search => t.hint_search.to_string(),
        }
    };
    let show_meta = matches!(
        model.kind,
        ListKind::All | ListKind::Duplicates | ListKind::Empty | ListKind::Search
    );

    let toolbar_cls = if model.kind == ListKind::Duplicates {
        "list-toolbar in-cards"
    } else {
        "list-toolbar"
    };

    rsx! {
        div { class: "{toolbar_cls}",
            div { class: "list-toolbar-inner",
                button {
                    class: "{chk_cls}",
                    r#type: "button",
                    role: "checkbox",
                    aria_checked: if all_sel { "true" } else if partial_sel { "mixed" } else { "false" },
                    aria_label: if all_sel { t.unselect_all } else { t.select_all },
                    title: if all_sel { t.unselect_all } else { t.select_all },
                    onclick: move |_| state.write().toggle_select_all(),
                    if all_sel {
                        {icon("check", "")}
                    } else if partial_sel {
                        {icon("minus", "")}
                    }
                }
                span { class: "list-toolbar-hint", "{hint}" }
                if show_meta {
                    span { class: "list-toolbar-col", "{t.folder_col}" }
                }
            }
        }
    }
}

fn main_unavailable(mut state: Signal<AppState>, account: &AccountState) -> Element {
    let info = &account.loaded.info;
    let (icon_name, title, text) = if let Some(err) = account.loaded.error.as_deref() {
        (
            "warning",
            "这个账号的书签暂时无法读取".to_string(),
            format!("{err}\n\n文件可能损坏、加密或格式不受支持。MarkBay 会让它保持只读、不会写入，你仍可管理其他账号。"),
        )
    } else if !info.has_bookmarks {
        (
            "folder",
            "这个账号还没有书签文件".to_string(),
            "Chrome / Edge 还没有为这个账号创建 Bookmarks。在浏览器里添加一条收藏后，回到这里重新扫描即可。".to_string(),
        )
    } else if account.loaded.read_only {
        (
            "shield",
            "这个账号目前为只读".to_string(),
            "该账号的 Bookmarks 文件可能已加密、版本未知或不支持写回。MarkBay 不会修改它，你仍可管理其他账号。".to_string(),
        )
    } else {
        (
            "warning",
            "没有可显示的书签".to_string(),
            "请重新扫描账号后重试。".to_string(),
        )
    };
    let name = account.display_name();
    rsx! {
        main { class: "main",
            div { class: "main-head",
                div { class: "crumbs",
                    {account_prefix(account)}
                    span { class: "crumb-sep", {icon("chevron", "xxs")} }
                    span { class: "crumb-title-static", "{name}" }
                }
            }
            div { class: "list-scroll",
                div { class: "empty-state",
                    div { class: "empty-icon", {icon(icon_name, "")} }
                    div { class: "empty-title", "{title}" }
                    div { class: "empty-text", "{text}" }
                    div { class: "empty-actions",
                        button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().refresh_clicked(),
                            {icon("refresh", "sm")} "重新扫描账号"
                        }
                        button { class: "btn sm ghost", r#type: "button", onclick: move |_| state.write().open_help(), "使用说明" }
                    }
                }
            }
        }
    }
}

fn main_area(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(account) = st.current_account() else {
        return rsx! {};
    };
    let Some(file) = account.staged.as_ref() else {
        return main_unavailable(state, account);
    };
    let index = TreeIndex::build(file);
    let model = ListModel::build(file, &index, &account.view, &st.search);
    let editable = account.editable();
    let head = main_head(st, state, account, &model);
    let toolbar = list_toolbar(st, state, &model, editable);
    let list = list_view(st, state, account, &model);
    let has_selection = !st.selection.is_empty();
    let action = if has_selection {
        floating_action_bar(st, state, account, model.kind)
    } else {
        rsx! {}
    };

    let warn_el: Element = if !st.warnings.is_empty() && !st.warnings_dismissed {
        let warnings: Vec<String> = st.warnings.clone();
        rsx! {
            div { class: "warn-banner",
                {icon("warning", "sm")}
                div { class: "warn-banner-main",
                    for w in warnings { div { "{w}" } }
                }
                button { class: "warn-banner-close", r#type: "button", aria_label: "关闭提示",
                    onclick: move |_| { state.write().warnings_dismissed = true; },
                    {icon("close", "xs")}
                }
            }
        }
    } else {
        rsx! {}
    };

    let scroll_cls = if has_selection {
        "list-scroll has-selection"
    } else {
        "list-scroll"
    };

    rsx! {
        main { class: "main",
            {head}
            {toolbar}
            div { class: "{scroll_cls}", id: "list-scroll",
                {warn_el}
                {list}
            }
            {action}
            {toast_view(st, state)}
        }
    }
}

fn empty_state(lang: Lang, mut state: Signal<AppState>, account: &AccountState, model: &ListModel) -> Element {
    let t = tr(lang);
    let editable = account.editable();
    let (icon_name, title, text): (&'static str, String, String) = match model.kind {
        ListKind::Folder => (
            "folder",
            t.empty_folder_title.to_string(),
            t.empty_folder_text.to_string(),
        ),
        ListKind::Search => (
            "search",
            lang.no_search_hit(&model.query),
            t.empty_search_text.to_string(),
        ),
        ListKind::Duplicates => (
            "check",
            t.empty_dups_title.to_string(),
            t.empty_dups_text.to_string(),
        ),
        ListKind::Empty => (
            "check",
            t.empty_dirs_title.to_string(),
            t.empty_dirs_text.to_string(),
        ),
        ListKind::All => (
            "bookmark",
            t.empty_all_title.to_string(),
            t.empty_all_text.to_string(),
        ),
    };
    let actions: Element = match model.kind {
        ListKind::Folder | ListKind::All if editable => rsx! {
            div { class: "empty-actions",
                button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().open_new_bookmark(),
                    {icon("plus", "xs")} "{t.new_bookmark}"
                }
                button { class: "btn sm ghost", r#type: "button", onclick: move |_| state.write().create_new_folder(),
                    {icon("folder-plus", "xs")} "{t.new_folder}"
                }
            }
        },
        ListKind::Search => rsx! {
            div { class: "empty-actions",
                button { class: "btn sm soft", r#type: "button", onclick: move |_| state.write().clear_search(), "{t.clear_search}" }
            }
        },
        _ => rsx! {},
    };
    rsx! {
        div { class: "empty-state",
            div { class: "empty-icon", {icon(icon_name, "")} }
            div { class: "empty-title", "{title}" }
            div { class: "empty-text", "{text}" }
            {actions}
        }
    }
}

fn list_view(st: &AppState, state: Signal<AppState>, account: &AccountState, model: &ListModel) -> Element {
    let editable = account.editable();
    let show_meta = matches!(
        model.kind,
        ListKind::All | ListKind::Duplicates | ListKind::Empty | ListKind::Search
    );
    let can_reorder = model.kind == ListKind::Folder && editable;
    let query = if model.kind == ListKind::Search { model.query.as_str() } else { "" };

    let lang = st.lang;
    let t = tr(lang);
    let empty = empty_state(lang, state, account, model);
    let readonly_el: Element = if account.loaded.read_only {
        rsx! {
            div { class: "readonly-banner",
                {icon("shield", "sm")}
                span { "{t.ro_banner}" }
            }
        }
    } else {
        rsx! {}
    };

    let body: Element = if model.rows.is_empty() {
        empty
    } else if model.kind == ListKind::Duplicates {
        rsx! {
            div { class: "dup-list",
                for group in model.groups.iter() {
                    {dup_group_card(st, state, group, model, editable)}
                }
            }
        }
    } else {
        rsx! {
            div { class: "list",
                for idx in 0..model.rows.len() {
                    {row_view(st, state, &model.rows[idx], idx, show_meta, editable, can_reorder, query, false)}
                }
            }
        }
    };

    rsx! {
        {readonly_el}
        {body}
    }
}

fn dup_group_card(
    st: &AppState,
    mut state: Signal<AppState>,
    group: &DupGroupView,
    model: &ListModel,
    editable: bool,
) -> Element {
    let url = group.url.clone();
    let url_btn = url.clone();
    let pretty = ops::pretty_url(&url);
    let count = group.rows.len();
    let all_extras_sel = group.rows.len() > 1
        && group.rows.iter().skip(1).all(|r| st.selection.contains(&r.id));
    let lang = st.lang;
    let t = tr(lang);
    let badge = site_badge(&url);

    rsx! {
        div { class: "dup-card", key: "{url}",
            div { class: "dup-card-head",
                span { class: "dup-badge {badge.tone}", "{badge.label}" }
                span { class: "dup-card-url", title: "{url}", "{pretty}" }
                span { class: "dup-card-count", "{lang.count_copies(count)}" }
                if editable && count > 1 {
                    button {
                        class: if all_extras_sel { "dup-select-btn active" } else { "dup-select-btn" },
                        r#type: "button",
                        onclick: move |_| state.write().select_group_extras(&url_btn),
                        if all_extras_sel { "{t.dup_unselect_extras}" } else { "{t.dup_select_extras}" }
                    }
                }
            }
            div { class: "dup-card-rows",
                for (g_idx, row) in group.rows.iter().enumerate() {
                    {row_view(
                        st,
                        state,
                        row,
                        model.rows.iter().position(|r| r.id == row.id).unwrap_or(0),
                        true,
                        editable,
                        false,
                        "",
                        g_idx == 0,
                    )}
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn row_view(
    st: &AppState,
    mut state: Signal<AppState>,
    row: &RowInfo,
    idx: usize,
    show_meta: bool,
    editable: bool,
    can_reorder: bool,
    search_query: &str,
    keep_tag: bool,
) -> Element {
    let id = row.id.clone();
    let selected = st.selection.contains(&id);
    let any_selected = !st.selection.is_empty();
    let focused = st.focus == Some(idx);
    let renaming_value: Option<String> = st
        .renaming
        .as_ref()
        .filter(|r| r.id == id)
        .map(|r| r.value.clone());
    let is_renaming = renaming_value.is_some();
    let is_dragging_any = st.drag.is_some();
    let dragging = st
        .drag
        .as_ref()
        .map(|d| d.ids.iter().any(|x| x == &id))
        .unwrap_or(false);
    let hover_pos: Option<DropPosition> = st
        .drag
        .as_ref()
        .and_then(|d| d.hover.as_ref())
        .filter(|(hid, _)| hid == &id)
        .map(|(_, pos)| *pos);

    let mut cls = String::from("row");
    if selected {
        cls.push_str(" selected");
    }
    if any_selected {
        cls.push_str(" sel-mode");
    }
    if focused {
        cls.push_str(" focused");
    }
    if dragging {
        cls.push_str(" dragging");
    }
    match hover_pos {
        Some(DropPosition::Inside) => cls.push_str(" drop-inside"),
        Some(DropPosition::Before) => cls.push_str(" drop-before"),
        Some(DropPosition::After) => cls.push_str(" drop-after"),
        None => {}
    }

    let title = row.name.clone();
    let is_folder = row.is_folder;
    let url_value = row.url.clone().unwrap_or_default();
    let pretty = if is_folder { String::new() } else { ops::pretty_url(&url_value) };
    let badge = if is_folder {
        SiteBadge { label: String::new(), tone: "folder" }
    } else {
        site_badge(&url_value)
    };
    let lang = st.lang;
    let t = tr(lang);
    let path = row.folder_path_text();
    let folder_sub = lang.folder_sub(row.link_count, row.child_count);

    let c_click = id.clone();
    let c_dbl = id.clone();
    let c_ctx = id.clone();
    let c_more = id.clone();
    let c_check = id.clone();
    let c_pd = id.clone();
    let c_ds = id.clone();
    let c_over_in = id.clone();
    let c_leave_in = id.clone();
    let c_drop_in = id.clone();
    let c_over_top = id.clone();
    let c_drop_top = id.clone();
    let c_over_bot = id.clone();
    let c_drop_bot = id.clone();
    let c_reveal = id.clone();
    let c_open = id.clone();
    let c_edit = id.clone();
    let c_copy_to = id.clone();
    let c_url_copy = url_value.clone();
    let c_key = id.clone();
    let rename_value = renaming_value.unwrap_or_default();
    let can_open_url = !is_folder && (url_value.starts_with("http://") || url_value.starts_with("https://"));

    rsx! {
        div {
            class: "{cls}",
            key: "{c_key}",
            role: "option",
            aria_selected: if selected { "true" } else { "false" },
            tabindex: "-1",
            draggable: if editable && !is_renaming { "true" } else { "false" },
            onclick: move |evt: MouseEvent| {
                let m = evt.modifiers();
                state.write().row_click(
                    &c_click,
                    m.contains(Modifiers::CONTROL) || m.contains(Modifiers::META),
                    m.contains(Modifiers::SHIFT),
                );
            },
            ondoubleclick: move |_| { state.write().open_entry(&c_dbl); },
            oncontextmenu: move |evt: MouseEvent| {
                evt.prevent_default();
                let p = evt.client_coordinates();
                state.write().open_row_menu(&c_ctx, p.x, p.y);
            },
            onpointerdown: move |_| {
                if editable {
                    let ids = state.read().drag_ids_for(&c_pd);
                    if !ids.is_empty() {
                        let literal = serde_json::to_string(&ids.join(",")).unwrap_or_default();
                        document::eval(&format!("window.__mnDragIds = {literal};"));
                    }
                }
            },
            ondragstart: move |evt: DragEvent| {
                if editable {
                    state.write().begin_drag(&c_ds);
                    if state.read().drag.is_none() {
                        evt.prevent_default();
                    }
                } else {
                    evt.prevent_default();
                }
            },
            ondragend: move |_| { state.write().end_drag(); },
            ondragover: move |evt: DragEvent| {
                let target_pos = if is_folder { DropPosition::Inside } else { DropPosition::After };
                if state.write().drag_over_pos(&c_over_in, target_pos) {
                    evt.prevent_default();
                }
            },
            ondragleave: move |_| { state.write().drag_leave(&c_leave_in); },
            ondrop: move |evt: DragEvent| {
                evt.prevent_default();
                let fallback = if is_folder { DropPosition::Inside } else { DropPosition::After };
                state.write().drop_on(&c_drop_in, fallback);
            },

            // Invisible drop-reorder strips (active only while dragging inside a folder).
            if is_dragging_any && can_reorder && !dragging {
                div {
                    class: "drop-strip top",
                    ondragover: move |evt: DragEvent| {
                        evt.stop_propagation();
                        if state.write().drag_over_pos(&c_over_top, DropPosition::Before) {
                            evt.prevent_default();
                        }
                    },
                    ondrop: move |evt: DragEvent| {
                        evt.stop_propagation();
                        evt.prevent_default();
                        state.write().drop_on(&c_drop_top, DropPosition::Before);
                    },
                }
                div {
                    class: "drop-strip bottom",
                    ondragover: move |evt: DragEvent| {
                        evt.stop_propagation();
                        if state.write().drag_over_pos(&c_over_bot, DropPosition::After) {
                            evt.prevent_default();
                        }
                    },
                    ondrop: move |evt: DragEvent| {
                        evt.stop_propagation();
                        evt.prevent_default();
                        state.write().drop_on(&c_drop_bot, DropPosition::After);
                    },
                }
            }

            button {
                class: "check",
                r#type: "button",
                role: "checkbox",
                aria_checked: if selected { "true" } else { "false" },
                aria_label: "选择 {title}",
                onclick: move |evt: MouseEvent| {
                    evt.stop_propagation();
                    state.write().toggle_check(&c_check, idx);
                },
                {icon("check", "")}
            }

            if is_folder {
                span { class: "tile folder", {icon("folder", "")} }
            } else {
                span { class: "tile {badge.tone}", "{badge.label}" }
            }

            div { class: "row-main",
                div { class: "row-title",
                    if is_renaming {
                        input {
                            class: "rename-input",
                            r#type: "text",
                            value: "{rename_value}",
                            aria_label: "重命名 {title}",
                            spellcheck: "false",
                            autocomplete: "off",
                            autofocus: true,
                            oninput: move |evt: FormEvent| state.write().set_rename_value(evt.value()),
                            onkeydown: move |evt: KeyboardEvent| {
                                match evt.key() {
                                    Key::Enter => { evt.prevent_default(); state.write().commit_rename(); }
                                    Key::Escape => { evt.prevent_default(); state.write().cancel_rename(); }
                                    _ => {}
                                }
                            },
                            onblur: move |_| { state.write().commit_rename(); },
                            onclick: move |evt: MouseEvent| { evt.stop_propagation(); },
                            onpointerdown: move |evt: PointerEvent| { evt.stop_propagation(); },
                            ondoubleclick: move |evt: MouseEvent| { evt.stop_propagation(); },
                        }
                    } else {
                        span { class: "row-title-text", title: "{title}",
                            {highlighted_text(&title, search_query)}
                        }
                        if keep_tag {
                            span { class: "keep-tag", "{t.keep_tag}" }
                        }
                    }
                }
                div { class: "row-sub",
                    if is_folder {
                        span { class: "folder-sub", "{folder_sub}" }
                    } else {
                        span { class: "url-text", title: "{url_value}",
                            {highlighted_text(&pretty, search_query)}
                        }
                    }
                }
            }

            div { class: "row-right",
                if show_meta && !path.is_empty() {
                    button {
                        class: "row-path-btn",
                        r#type: "button",
                        title: "定位到：{path}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().reveal_in_folder(&c_reveal);
                        },
                        {icon("folder", "xxs")}
                        span { class: "row-path-text",
                            {highlighted_text(&path, search_query)}
                        }
                    }
                }
                div { class: "row-hover-actions",
                    if can_open_url {
                        button {
                            class: "row-act", r#type: "button", title: "{t.open_link} (Enter)", aria_label: "{t.open_link}",
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                state.write().open_entry(&c_open);
                            },
                            {icon("external", "xs")}
                        }
                    }
                    if !is_folder && !url_value.is_empty() {
                        button {
                            class: "row-act", r#type: "button", title: "{t.copy_url} (Ctrl+C)", aria_label: "{t.copy_url}",
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                state.write().copy_url(&c_url_copy);
                            },
                            {icon("link", "xs")}
                        }
                    }
                    if editable {
                        button {
                            class: "row-act", r#type: "button",
                            title: if is_folder { t.rename } else { t.edit_bookmark },
                            aria_label: if is_folder { t.rename } else { t.edit_bookmark },
                            onclick: move |evt: MouseEvent| {
                                evt.stop_propagation();
                                if is_folder {
                                    state.write().start_rename(&c_edit);
                                } else {
                                    state.write().open_edit_bookmark(&c_edit);
                                }
                            },
                            {icon("edit", "xs")}
                        }
                    }
                    button {
                        class: "row-act", r#type: "button", title: "{t.copy_to_others}", aria_label: "{t.copy_to_others}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            state.write().open_copy_dialog_for(std::slice::from_ref(&c_copy_to));
                        },
                        {icon("copy", "xs")}
                    }
                    button {
                        class: "row-act", r#type: "button", aria_label: "{t.more_menu}", title: "{t.more_menu}",
                        onclick: move |evt: MouseEvent| {
                            evt.stop_propagation();
                            let p = evt.client_coordinates();
                            state.write().open_row_menu(&c_more, p.x - 196.0, p.y + 8.0);
                        },
                        {icon("more", "xs")}
                    }
                }
            }
        }
    }
}

fn floating_action_bar(st: &AppState, mut state: Signal<AppState>, account: &AccountState, kind: ListKind) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let selected = st.selection.len();
    let editable = account.editable();
    let has_links = st.top_selected().iter().any(|r| !r.is_folder);
    let cleanup_mode = matches!(kind, ListKind::Duplicates | ListKind::Empty);

    rsx! {
        div { class: "action-pill-wrap",
            div { class: "action-pill", role: "toolbar", aria_label: "{t.more_menu}",
                div { class: "pill-count",
                    span { class: "pill-dot" }
                    span { "{lang.selected_count(selected)}" }
                }
                div { class: "pill-sep" }
                div { class: "pill-actions",
                    if has_links {
                        button {
                            class: "pill-btn", r#type: "button", title: "{t.copy_url} (Ctrl+C)",
                            onclick: move |_| state.write().copy_selected_urls(),
                            {icon("link", "xs")}
                            span { "{t.copy_url}" }
                        }
                    }
                    if editable {
                        button {
                            class: "pill-btn", r#type: "button", title: "{t.move_to} (Ctrl+Shift+M)",
                            onclick: move |_| state.write().open_move_dialog(),
                            {icon("move", "xs")}
                            span { "{t.move_to}" }
                        }
                    }
                    button {
                        class: if cleanup_mode { "pill-btn" } else { "pill-btn accent" },
                        r#type: "button",
                        title: "{t.copy_to_others} (Ctrl+Shift+C)",
                        onclick: move |_| state.write().open_copy_dialog(),
                        {icon("copy", "xs")}
                        span { "{t.copy_to_others}" }
                    }
                    if editable {
                        button {
                            class: if cleanup_mode { "pill-btn danger-primary" } else { "pill-btn danger" },
                            r#type: "button",
                            title: "{t.delete} (Delete)",
                            onclick: move |_| state.write().delete_selected(),
                            {icon("trash", "xs")}
                            span { "{t.delete}" }
                        }
                    }
                }
                div { class: "pill-sep" }
                button {
                    class: "pill-close", r#type: "button", title: "{t.unselect_all} (Esc)", aria_label: "{t.unselect_all}",
                    onclick: move |_| state.write().clear_selection(),
                    {icon("close", "xs")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Context menus & Browser Guard Popover
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum RowAction {
    Open,
    CopyUrl,
    Rename,
    EditBookmark,
    Copy,
    Move,
    Delete,
}

struct MenuRow {
    sep: bool,
    label: String,
    icon: &'static str,
    shortcut: &'static str,
    danger: bool,
    disabled: bool,
    action: Option<RowAction>,
}

impl MenuRow {
    fn sep() -> Self {
        Self { sep: true, label: String::new(), icon: "", shortcut: "", danger: false, disabled: false, action: None }
    }
    fn item(label: impl Into<String>, icon: &'static str, shortcut: &'static str, danger: bool, disabled: bool, action: RowAction) -> Self {
        Self { sep: false, label: label.into(), icon, shortcut, danger, disabled, action: Some(action) }
    }
}

fn run_row_action(mut state: Signal<AppState>, action: RowAction) {
    let mut s = state.write();
    s.close_menu();
    match action {
        RowAction::Open => s.menu_open_selected(),
        RowAction::CopyUrl => s.copy_selected_urls(),
        RowAction::Rename => s.menu_rename_selected(),
        RowAction::EditBookmark => s.menu_edit_selected(),
        RowAction::Copy => s.open_copy_dialog(),
        RowAction::Move => s.open_move_dialog(),
        RowAction::Delete => s.menu_delete_selected(),
    }
}

fn row_menu_rows(st: &AppState) -> Vec<MenuRow> {
    let lang = st.lang;
    let t = tr(lang);
    let selected = st.top_selected();
    let editable = st.current_account().map(|a| a.editable()).unwrap_or(false);
    let single = if selected.len() == 1 { selected.first() } else { None };
    let mut rows: Vec<MenuRow> = Vec::new();
    if let Some(row) = single {
        rows.push(MenuRow::item(
            if row.is_folder { t.open_folder } else { t.open_in_browser },
            if row.is_folder { "open" } else { "external" },
            "Enter",
            false,
            false,
            RowAction::Open,
        ));
        if !row.is_folder {
            rows.push(MenuRow::item(t.copy_url, "clipboard", "Ctrl C", false, false, RowAction::CopyUrl));
            rows.push(MenuRow::item(t.edit_title_url, "edit", "", false, !editable, RowAction::EditBookmark));
        }
        rows.push(MenuRow::item(t.inline_rename, "edit", "F2", false, !editable, RowAction::Rename));
        rows.push(MenuRow::sep());
    } else if selected.iter().any(|r| !r.is_folder) {
        rows.push(MenuRow::item(t.copy_url, "clipboard", "Ctrl C", false, false, RowAction::CopyUrl));
        rows.push(MenuRow::sep());
    }
    rows.push(MenuRow::item(t.copy_to_others, "copy", "Ctrl Shift C", false, selected.is_empty(), RowAction::Copy));
    rows.push(MenuRow::item(t.move_modal_title, "move", "Ctrl Shift M", false, !editable || selected.is_empty(), RowAction::Move));
    rows.push(MenuRow::sep());
    rows.push(MenuRow::item(lang.delete_n_label(selected.len()), "trash", "Delete", true, !editable || selected.is_empty(), RowAction::Delete));
    rows
}

fn menu_layer(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(menu) = st.menu.as_ref() else {
        return rsx! {};
    };
    let lang = st.lang;
    let t = tr(lang);
    let x = menu.x;
    let y = menu.y;

    match &menu.kind {
        MenuKind::Language => {
            let style = format!("right: 54px; top: {y}px; min-width: 168px;");
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", aria_label: "{t.language}", style: "{style}",
                    for option in Lang::ALL {
                        {
                            let active = option == lang;
                            let cls = if active { "menu-item lang-active" } else { "menu-item" };
                            let name = option.native_name();
                            let code = option.short_label();
                            rsx! {
                                button {
                                    class: "{cls}",
                                    key: "{option.as_str()}",
                                    r#type: "button",
                                    role: "menuitemradio",
                                    aria_checked: if active { "true" } else { "false" },
                                    onclick: move |_| {
                                        let mut s = state.write();
                                        s.set_lang(option);
                                        s.close_menu();
                                    },
                                    span { class: "lang-code-pill", "{code}" }
                                    span { class: "menu-label", "{name}" }
                                    if active {
                                        span { class: "menu-check", {icon("check", "xs")} }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        MenuKind::TopMore => {
            let style = format!("right: 14px; top: {y}px; min-width: 224px;");
            let theme_icon = if st.theme == Theme::Light { "moon" } else { "sun" };
            let theme_label = if st.theme == Theme::Light { t.theme_to_dark } else { t.theme_to_light };
            let density_icon = if st.density == Density::Comfortable { "density-compact" } else { "density-comfort" };
            let density_label = if st.density == Density::Comfortable { t.density_to_compact } else { t.density_to_comfort };
            let undo_label = t.undo;
            let redo_label = t.redo;
            let undo_empty = st.history.is_empty();
            let redo_empty = st.future.is_empty();
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", aria_label: "{t.more_menu}", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button", disabled: undo_empty, title: "{lang.undo_title(st.history.len())}",
                        onclick: move |_| { state.write().close_menu(); state.write().undo(); },
                        {icon("undo", "sm")}
                        span { class: "menu-label", "{undo_label}" }
                        span { class: "menu-shortcut", "Ctrl Z" }
                    }
                    button {
                        class: "menu-item", r#type: "button", disabled: redo_empty, title: "{lang.redo_title(st.future.len())}",
                        onclick: move |_| { state.write().close_menu(); state.write().redo(); },
                        {icon("redo", "sm")}
                        span { class: "menu-label", "{redo_label}" }
                        span { class: "menu-shortcut", "Ctrl Shift Z" }
                    }
                    div { class: "menu-sep" }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().toggle_theme(); },
                        {icon(theme_icon, "sm")}
                        span { class: "menu-label", "{theme_label}" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().toggle_density(); },
                        {icon(density_icon, "sm")}
                        span { class: "menu-label", "{density_label}" }
                    }
                    div { class: "menu-sep" }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_backups(); },
                        {icon("backup", "sm")}
                        span { class: "menu-label", "{t.backups_restore}" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_help(); },
                        {icon("help", "sm")}
                        span { class: "menu-label", "{t.help_shortcuts}" }
                        span { class: "menu-shortcut", "?" }
                    }
                }
            }
        }
        MenuKind::New => {
            let style = format!("left: min({x}px, calc(100vw - 230px)); top: min({y}px, calc(100vh - 140px));");
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().open_new_bookmark(); },
                        {icon("bookmark", "sm")}
                        span { class: "menu-label", "{t.new_bookmark}" }
                        span { class: "menu-shortcut", "Ctrl N" }
                    }
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().create_new_folder(); },
                        {icon("folder-plus", "sm")}
                        span { class: "menu-label", "{t.new_folder}" }
                        span { class: "menu-shortcut", "Ctrl Shift N" }
                    }
                }
            }
        }
        MenuKind::BrowserStatus => {
            let style = format!("right: 20px; top: {y}px;");
            let chrome_run = st.running.chrome;
            let edge_run = st.running.edge;
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "browser-popover", role: "dialog", aria_label: "{t.browser_status}", style: "{style}",
                    div { class: "bp-head",
                        span { class: "bp-title", "{t.browser_status}" }
                        button {
                            class: "bp-recheck", r#type: "button",
                            onclick: move |_| state.write().recheck_running(),
                            {icon("refresh", "xs")} "{t.recheck}"
                        }
                    }
                    div { class: "bp-list",
                        div { class: if chrome_run { "bp-row running" } else { "bp-row ready" },
                            div { class: "bp-info",
                                span { class: "bp-icon-well", {browser_icon(Browser::Chrome, "sm")} }
                                div {
                                    div { class: "bp-name", "Google Chrome" }
                                    div { class: "bp-state",
                                        span { class: "bp-dot" }
                                        if chrome_run { "{t.browser_running_hint}" } else { "{t.browser_stopped_hint}" }
                                    }
                                }
                            }
                            if chrome_run {
                                button {
                                    class: "btn sm bp-quit-btn", r#type: "button",
                                    onclick: move |_| state.write().request_quit_browser(Browser::Chrome, false),
                                    {icon("power", "xs")} "{t.quit}"
                                }
                            }
                        }
                        div { class: if edge_run { "bp-row running" } else { "bp-row ready" },
                            div { class: "bp-info",
                                span { class: "bp-icon-well", {browser_icon(Browser::Edge, "sm")} }
                                div {
                                    div { class: "bp-name", "Microsoft Edge" }
                                    div { class: "bp-state",
                                        span { class: "bp-dot" }
                                        if edge_run { "{t.browser_running_hint}" } else { "{t.browser_stopped_hint}" }
                                    }
                                }
                            }
                            if edge_run {
                                button {
                                    class: "btn sm bp-quit-btn", r#type: "button",
                                    onclick: move |_| state.write().request_quit_browser(Browser::Edge, false),
                                    {icon("power", "xs")} "{t.quit}"
                                }
                            }
                        }
                    }
                    div { class: "bp-foot",
                        {icon("shield", "xs")}
                        span { "{t.guard_footer}" }
                    }
                }
            }
        }
        MenuKind::Folder(folder_id) => {
            let fid = folder_id.clone();
            let style = format!("left: min({x}px, calc(100vw - 236px)); top: min({y}px, calc(100vh - 280px));");
            let editable = st.current_account().map(|a| a.editable()).unwrap_or(false);
            let is_root = st
                .current_account()
                .and_then(|a| a.staged.as_ref())
                .map(TreeIndex::build)
                .and_then(|idx| idx.row(&fid).map(|r| r.is_root))
                .unwrap_or(true);
            let fid_open = fid.clone();
            let fid_new_bm = fid.clone();
            let fid_new_dir = fid.clone();
            let fid_ren = fid.clone();
            let fid_copy = fid.clone();
            let fid_move = fid.clone();
            let fid_del = fid;
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    button {
                        class: "menu-item", r#type: "button",
                        onclick: move |_| { state.write().close_menu(); state.write().navigate_folder(&fid_open); },
                        {icon("open", "sm")}
                        span { class: "menu-label", "{t.open_folder}" }
                    }
                    if editable {
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().open_new_bookmark_in(&fid_new_bm); },
                            {icon("plus", "sm")}
                            span { class: "menu-label", "{t.new_bm_here}" }
                        }
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().create_new_folder_in(&fid_new_dir); },
                            {icon("folder-plus", "sm")}
                            span { class: "menu-label", "{t.new_subfolder}" }
                        }
                    }
                    if !is_root {
                        div { class: "menu-sep" }
                        button {
                            class: "menu-item", r#type: "button", disabled: !editable,
                            onclick: move |_| {
                                let mut s = state.write();
                                s.close_menu();
                                s.reveal_in_folder(&fid_ren);
                                s.start_rename(&fid_ren);
                            },
                            {icon("edit", "sm")}
                            span { class: "menu-label", "{t.rename}" }
                        }
                        button {
                            class: "menu-item", r#type: "button",
                            onclick: move |_| { state.write().close_menu(); state.write().open_copy_dialog_for(std::slice::from_ref(&fid_copy)); },
                            {icon("copy", "sm")}
                            span { class: "menu-label", "{t.copy_to_others}" }
                        }
                        button {
                            class: "menu-item", r#type: "button", disabled: !editable,
                            onclick: move |_| { state.write().close_menu(); state.write().open_move_dialog_for(std::slice::from_ref(&fid_move)); },
                            {icon("move", "sm")}
                            span { class: "menu-label", "{t.move_modal_title}" }
                        }
                        div { class: "menu-sep" }
                        button {
                            class: "menu-item danger", r#type: "button", disabled: !editable,
                            onclick: move |_| { state.write().close_menu(); state.write().delete_ids(std::slice::from_ref(&fid_del)); },
                            {icon("trash", "sm")}
                            span { class: "menu-label", "{t.delete_folder}" }
                        }
                    }
                }
            }
        }
        MenuKind::Row => {
            let style = format!("left: min({x}px, calc(100vw - 246px)); top: min({y}px, calc(100vh - 340px));");
            let rows = row_menu_rows(st);
            let items: Vec<Element> = rows
                .into_iter()
                .map(|item| {
                    if item.sep {
                        return rsx! { div { class: "menu-sep" } };
                    }
                    let cls = if item.danger { "menu-item danger" } else { "menu-item" };
                    let action = item.action;
                    let label = item.label;
                    let shortcut = item.shortcut;
                    let disabled = item.disabled;
                    rsx! {
                        button {
                            class: "{cls}", r#type: "button", disabled: disabled,
                            onclick: move |_| { if let Some(a) = action { run_row_action(state, a); } },
                            {icon(item.icon, "sm")}
                            span { class: "menu-label", "{label}" }
                            if !shortcut.is_empty() {
                                span { class: "menu-shortcut", "{shortcut}" }
                            }
                        }
                    }
                })
                .collect();
            rsx! {
                div { class: "menu-backdrop", onclick: move |_| state.write().close_menu() }
                div { class: "context-menu", role: "menu", style: "{style}",
                    for el in items { {el} }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

fn toast_view(st: &AppState, mut state: Signal<AppState>) -> Element {
    let Some(toast) = st.toast.as_ref() else {
        return rsx! {};
    };
    let kind = match toast.kind {
        ToastKind::Info => "info",
        ToastKind::Error => "error",
        ToastKind::Success => "success",
    };
    let cls = format!("toast {kind}");
    let icon_name = match toast.kind {
        ToastKind::Error => "warning",
        ToastKind::Success => "check",
        ToastKind::Info => "info",
    };
    let text = toast.text.clone();
    let has_action = toast.action.is_some();
    let toast_id = toast.id;
    let layer_cls = if !st.selection.is_empty() {
        "toast-layer above-pill"
    } else {
        "toast-layer"
    };
    let t = tr(st.lang);
    rsx! {
        div { class: "{layer_cls}", aria_live: "polite",
            div {
                class: "{cls}",
                key: "{toast_id}",
                role: if toast.kind == ToastKind::Error { "alert" } else { "status" },
                {icon(icon_name, "sm")}
                span { "{text}" }
                if has_action {
                    button { class: "toast-action", r#type: "button", onclick: move |_| state.write().toast_action(), "{t.undo}" }
                }
                button { class: "toast-close", r#type: "button", aria_label: "{t.close}", onclick: move |_| state.write().close_toast(),
                    {icon("close", "xs")}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Modals
// ---------------------------------------------------------------------------

fn modal_head(mut state: Signal<AppState>, title: &str, sub: &str) -> Element {
    let title = title.to_string();
    let sub = sub.to_string();
    let has_sub = !sub.is_empty();
    rsx! {
        div { class: "modal-head",
            div { class: "modal-title-wrap",
                div { class: "modal-title", "{title}" }
                if has_sub { div { class: "modal-sub", "{sub}" } }
            }
            button {
                class: "modal-close", r#type: "button", aria_label: "关闭",
                onclick: move |_| state.write().close_modal(),
                {icon("close", "sm")}
            }
        }
    }
}

fn modal_layer(st: &AppState, state: Signal<AppState>) -> Element {
    let Some(modal) = st.modal.as_ref() else {
        return rsx! {};
    };
    let lang = st.lang;
    match modal {
        Modal::Copy(dialog) => modal_copy(st, state, dialog),
        Modal::Move(dialog) => modal_move(st, state, dialog),
        Modal::NewBookmark(dialog) => modal_new_bookmark(lang, state, dialog),
        Modal::EditBookmark(dialog) => modal_edit_bookmark(lang, state, dialog),
        Modal::Save(dialog) => modal_save(st, state, dialog),
        Modal::Saved(dialog) => modal_saved(lang, state, dialog),
        Modal::Backups(dialog) => modal_backups(st, state, dialog),
        Modal::AccountSwitcher(dialog) => modal_account_switcher(st, state, dialog),
        Modal::Help => modal_help(lang, state),
        Modal::Confirm(dialog) => modal_confirm(lang, state, dialog),
    }
}

fn describe_ids(st: &AppState, account_id: &str, ids: &[String]) -> Element {
    let Some(account) = st.accounts.iter().find(|a| a.id() == account_id) else {
        return rsx! { "已选内容" };
    };
    let Some(file) = account.staged.as_ref() else {
        return rsx! { "已选内容" };
    };
    let index = TreeIndex::build(file);
    let rows: Vec<&RowInfo> = ids.iter().filter_map(|id| index.row(id)).collect();
    if rows.len() == 1 {
        let row = rows[0];
        if row.is_folder {
            let n = row.link_count;
            rsx! { strong { "{row.name}" } " · 文件夹（含 {n} 条书签）" }
        } else {
            rsx! { strong { "{row.name}" } " · 书签" }
        }
    } else {
        let folders = rows.iter().filter(|r| r.is_folder).count();
        let links = rows.len() - folders;
        if folders == 0 {
            rsx! { strong { "已选 {links} 条书签" } }
        } else if links == 0 {
            rsx! { strong { "已选 {folders} 个文件夹" } }
        } else {
            let n = rows.len();
            rsx! { strong { "已选 {n} 项" } " · {folders} 个文件夹、{links} 条书签" }
        }
    }
}

// -- Quick Account Switcher (Ctrl+J) -----------------------------------------

fn modal_account_switcher(st: &AppState, mut state: Signal<AppState>, dialog: &AccountSwitcherDialog) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let matches = st.switcher_matches(dialog);
    let query = dialog.query.clone();
    let focused = dialog.focused.min(matches.len().saturating_sub(1));
    let total = st.accounts.len();
    let chrome_n = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Chrome).count();
    let edge_n = st.accounts.iter().filter(|a| a.loaded.info.browser == Browser::Edge).count();

    let all_cls = if dialog.browser_filter.is_none() { "chip-filter active" } else { "chip-filter" };
    let chr_cls = if dialog.browser_filter == Some(Browser::Chrome) { "chip-filter active" } else { "chip-filter" };
    let edg_cls = if dialog.browser_filter == Some(Browser::Edge) { "chip-filter active" } else { "chip-filter" };

    let rows: Vec<Element> = matches
        .iter()
        .enumerate()
        .map(|(idx, acct)| {
            let id = acct.id().to_string();
            let is_cur = st.current == id;
            let is_foc = idx == focused;
            let name = acct.display_name();
            let initial = avatar_initial(&name);
            let color = account_color(&id);
            let browser = acct.loaded.info.browser;
            let sub = if acct.loaded.info.signed_in {
                acct.subtitle()
            } else {
                lang.account_subtitle_local(browser.label())
            };
            let links = acct.link_count();
            let dirty = acct.dirty;
            let ro = !acct.editable();
            let mut cls = String::from("switcher-row");
            if is_foc {
                cls.push_str(" focused");
            }
            if is_cur {
                cls.push_str(" current");
            }
            rsx! {
                button {
                    class: "{cls}",
                    key: "{id}",
                    r#type: "button",
                    onclick: move |_| {
                        state.write().close_modal();
                        state.write().switch_account(&id);
                    },
                    span { class: "switcher-avatar", style: "background:{color}", "{initial}" }
                    div { class: "switcher-info",
                        div { class: "switcher-name-line",
                            span { class: "switcher-name", {highlighted_text(&name, &query)} }
                            if is_cur { span { class: "switcher-cur-tag", "{t.current_tag}" } }
                            if ro { span { class: "acct-ro-tag", {icon("lock", "xxs")} "{t.readonly}" } }
                            if dirty > 0 { span { class: "switcher-dirty-tag", "{lang.count_dirty(dirty)}" } }
                        }
                        div { class: "switcher-sub",
                            {browser_icon(browser, "xxs")}
                            span { {highlighted_text(&sub, &query)} }
                        }
                    }
                    span { class: "switcher-count", "{lang.count_items(links)}" }
                    if is_foc {
                        span { class: "switcher-enter-hint", "↵" }
                    }
                }
            }
        })
        .collect();

    rsx! {
        div {
            class: "modal-backdrop",
            onclick: move |_| state.write().close_modal(),
            div {
                class: "modal switcher-modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{t.switch_account}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                div { class: "switcher-search-bar",
                    {icon("search", "sm")}
                    input {
                        class: "switcher-input",
                        r#type: "text",
                        placeholder: "{lang.switcher_placeholder(total)}",
                        autofocus: true,
                        autocomplete: "off",
                        spellcheck: "false",
                        value: "{query}",
                        oninput: move |evt: FormEvent| state.write().switcher_set_query(evt.value()),
                        onkeydown: move |evt: KeyboardEvent| match evt.key() {
                            Key::ArrowDown => { evt.prevent_default(); state.write().switcher_move(1); }
                            Key::ArrowUp => { evt.prevent_default(); state.write().switcher_move(-1); }
                            Key::Enter => { evt.prevent_default(); state.write().switcher_confirm(); }
                            _ => {}
                        },
                    }
                    kbd { class: "k", "Esc" }
                }
                div { class: "switcher-filters",
                    button { class: "{all_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(None), "{t.all} ({total})" }
                    button { class: "{chr_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(Some(Browser::Chrome)),
                        {browser_icon(Browser::Chrome, "xs")} "Chrome ({chrome_n})"
                    }
                    button { class: "{edg_cls}", r#type: "button", onclick: move |_| state.write().switcher_set_browser(Some(Browser::Edge)),
                        {browser_icon(Browser::Edge, "xs")} "Edge ({edge_n})"
                    }
                }
                div { class: "switcher-list",
                    if rows.is_empty() {
                        div { class: "switcher-empty", "{t.no_match_accounts}" }
                    } else {
                        for row in rows { {row} }
                    }
                }
                div { class: "switcher-foot",
                    span { kbd { class: "k", "↑" } " " kbd { class: "k", "↓" } " {t.switcher_select}" }
                    span { kbd { class: "k", "Enter" } " {t.switcher_enter}" }
                    span { class: "grow" }
                    span { "{t.switcher_keep_hint}" }
                }
            }
        }
    }
}

// -- Copy to Many Modal ------------------------------------------------------

fn copy_target_row(lang: Lang, mut state: Signal<AppState>, view: &CopyTargetView) -> Element {
    let t = tr(lang);
    let aid_chk = view.account_id.clone();
    let aid_sel = view.account_id.clone();
    let is_noop = view.checked && view.valid_folder && view.added == 0;
    let cls = if is_noop {
        "target-row checked noop"
    } else if view.checked {
        "target-row checked"
    } else {
        "target-row"
    };
    let brow = view.browser.label();
    let label = view.label.clone();
    let folder_id = view.folder_id.clone();
    let options: Vec<(String, String, bool)> = view
        .options
        .iter()
        .map(|o| (o.id.clone(), o.label.clone(), o.id == view.folder_id))
        .collect();
    let checked = view.checked;
    let email = view.email.clone();
    let sub_line = if email.is_empty() {
        lang.account_subtitle_local(brow)
    } else {
        format!("{brow} · {email}")
    };
    let added = view.added;
    let skipped = view.skipped;
    let running = view.running;
    let valid_folder = view.valid_folder;
    let color = view.avatar_color;
    let initial = view.avatar_initial.clone();
    let display_name = view.display_name.clone();
    let links = view.link_count;

    rsx! {
        div { class: "{cls}",
            div { class: "target-top",
                label { class: "target-check-label",
                    input {
                        r#type: "checkbox",
                        checked: checked,
                        onchange: move |_| state.write().copy_toggle_target(&aid_chk),
                    }
                    span { class: "check-ui", {icon("check", "")} }
                    span { class: "target-avatar", style: "background:{color}", "{initial}" }
                    div { class: "target-meta",
                        div { class: "target-profile",
                            span { class: "target-name", "{display_name}" }
                            span { class: "target-links", "{lang.count_items(links)}" }
                        }
                        div { class: "target-email-line",
                            {browser_icon(view.browser, "xxs")}
                            span { class: "target-email", "{sub_line}" }
                        }
                    }
                }
                div { class: "target-folder",
                    select {
                        class: "target-select",
                        value: "{folder_id}",
                        disabled: !checked,
                        aria_label: "{label}",
                        onchange: move |evt: FormEvent| state.write().copy_set_folder(&aid_sel, evt.value()),
                        for opt in options {
                            option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                        }
                    }
                }
            }
            div { class: "target-preview",
                if !checked {
                    span { class: "muted", "{t.copy_unchecked_hint}" }
                } else if !valid_folder {
                    span { class: "skipped", "{t.copy_invalid_folder}" }
                } else {
                    if added > 0 {
                        span { class: "diff-pill add", "{lang.diff_add(added)}" }
                    } else {
                        span { class: "diff-pill zero", "{t.copy_noop}" }
                    }
                    if skipped > 0 {
                        span { class: "diff-pill skip", "{lang.diff_skip(skipped)}" }
                    }
                    if running {
                        span { class: "diff-pill run",
                            span { class: "guard-dot" }
                            "{lang.browser_running_later(brow)}"
                        }
                    }
                }
            }
        }
    }
}

fn modal_copy(st: &AppState, mut state: Signal<AppState>, dialog: &CopyDialog) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let views = st.copy_views(dialog);
    let source_label = st
        .accounts
        .iter()
        .find(|a| a.id() == dialog.source_account)
        .map(|a| a.label())
        .unwrap_or_default();
    let desc = describe_ids(st, &dialog.source_account, &dialog.source_ids);
    let total_targets = dialog.targets.len();
    let show_filter = total_targets > 4;
    let filter_val = dialog.filter.clone();

    let all_views = if dialog.filter.is_empty() {
        views.clone()
    } else {
        let mut unfiltered = dialog.clone();
        unfiltered.filter.clear();
        st.copy_views(&unfiltered)
    };
    let checked_count = all_views.iter().filter(|v| v.checked).count();
    let total_added: usize = all_views.iter().filter(|v| v.checked).map(|v| v.added).sum();
    let total_skipped: usize = all_views.iter().filter(|v| v.checked).map(|v| v.skipped).sum();
    let can_copy = checked_count > 0 && total_added > 0;
    let btn_label = lang.copy_btn_label(checked_count, total_added);

    let has_chrome_targets = dialog.targets.iter().any(|t| {
        st.accounts.iter().any(|a| a.id() == t.account_id && a.loaded.info.browser == Browser::Chrome)
    });
    let has_edge_targets = dialog.targets.iter().any(|t| {
        st.accounts.iter().any(|a| a.id() == t.account_id && a.loaded.info.browser == Browser::Edge)
    });

    let rows: Vec<Element> = views.iter().map(|v| copy_target_row(lang, state, v)).collect();

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal wide", role: "dialog", aria_modal: "true", aria_label: "{t.copy_to_others}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.copy_to_others, t.copy_modal_sub)}
                div { class: "modal-body",
                    div { class: "copy-source",
                        {icon("copy", "sm")}
                        span { strong { "{source_label}" } " · " {desc} }
                    }
                    if show_filter {
                        div { class: "copy-filter-wrap",
                            {icon("search", "xs")}
                            input {
                                class: "copy-filter-input",
                                r#type: "text",
                                placeholder: "{t.copy_filter_placeholder}",
                                value: "{filter_val}",
                                oninput: move |evt: FormEvent| state.write().copy_set_filter(evt.value()),
                            }
                        }
                    }
                    div { class: "copy-targets-head",
                        span { class: "copy-targets-label", "{lang.copy_targets_label(total_targets)}" }
                        div { class: "copy-quick-btns",
                            button { class: "quick-chip", r#type: "button", onclick: move |_| state.write().copy_check_all(true), "{t.select_all}" }
                            if has_chrome_targets && has_edge_targets {
                                button { class: "quick-chip", r#type: "button", onclick: move |_| state.write().copy_check_browser(Browser::Chrome), "Chrome" }
                                button { class: "quick-chip", r#type: "button", onclick: move |_| state.write().copy_check_browser(Browser::Edge), "Edge" }
                            }
                            button { class: "quick-chip", r#type: "button", onclick: move |_| state.write().copy_check_all(false), "{t.clear_short}" }
                        }
                    }
                    div { class: "target-list",
                        if rows.is_empty() {
                            div { class: "switcher-empty", "{t.no_match_accounts}" }
                        } else {
                            for row in rows { {row} }
                        }
                    }
                    div { class: "modal-note",
                        {icon("info", "xs")}
                        span { "{t.copy_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow copy-foot-summary",
                        if checked_count == 0 {
                            span { class: "muted", "{t.copy_pick_target}" }
                        } else {
                            span { strong { "{checked_count}" } " · " {lang.diff_add(total_added)} }
                            if total_skipped > 0 {
                                span { class: "muted", " ({lang.diff_skip(total_skipped)})" }
                            }
                        }
                    }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button { class: "btn primary", r#type: "button", disabled: !can_copy, onclick: move |_| state.write().confirm_copy(), "{btn_label}" }
                }
            }
        }
    }
}

// -- Move Modal --------------------------------------------------------------

fn modal_move(st: &AppState, mut state: Signal<AppState>, dialog: &MoveDialog) -> Element {
    let t = tr(st.lang);
    let desc = describe_ids(st, &dialog.account_id, &dialog.ids);
    let options: Vec<(String, String, bool)> = dialog
        .options
        .iter()
        .map(|o| (o.id.clone(), o.label.clone(), o.id == dialog.target_folder_id))
        .collect();
    let current = dialog.target_folder_id.clone();
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.move_modal_title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.move_modal_title, t.move_modal_sub)}
                div { class: "modal-body",
                    div { class: "copy-source", {icon("move", "sm")} span { {desc} } }
                    div { class: "form-field",
                        label { class: "field-label", r#for: "move-folder-select", "{t.target_folder}" }
                        select {
                            class: "text-input", id: "move-folder-select", value: "{current}", autofocus: true,
                            onchange: move |evt: FormEvent| state.write().set_move_target(evt.value()),
                            for opt in options {
                                option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                            }
                        }
                    }
                    div { class: "modal-note",
                        {icon("info", "xs")}
                        span { "{t.move_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().confirm_move(), "{t.move_confirm}" }
                }
            }
        }
    }
}

// -- New Bookmark Modal ------------------------------------------------------

fn modal_new_bookmark(lang: Lang, mut state: Signal<AppState>, dialog: &NewBookmarkDialog) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let url = dialog.url.clone();
    let folder_id = dialog.folder_id.clone();
    let options: Vec<(String, String, bool)> = dialog
        .options
        .iter()
        .map(|o| (o.id.clone(), o.label.clone(), o.id == dialog.folder_id))
        .collect();
    let error_el: Element = match &dialog.error {
        Some(err) => rsx! { div { class: "field-error show", "{err}" } },
        None => rsx! {},
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.new_bookmark}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.new_bookmark, t.new_bm_sub)}
                form {
                    class: "modal-form",
                    onsubmit: move |evt: FormEvent| { evt.prevent_default(); state.write().submit_new_bookmark(); },
                    div { class: "modal-body",
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-title", "{t.title_label}" }
                            input {
                                id: "new-bookmark-title", class: "text-input", r#type: "text",
                                placeholder: "Rust Docs", autocomplete: "off", autofocus: true, value: "{title}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.title = evt.value(); }
                                },
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-url", "{t.url_label}" }
                            input {
                                id: "new-bookmark-url", class: "text-input mono", r#type: "text",
                                placeholder: "https://example.com", autocomplete: "off", spellcheck: "false", value: "{url}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.url = evt.value(); d.error = None; }
                                },
                            }
                            {error_el}
                            div { class: "field-hint", "{t.url_hint}" }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "new-bookmark-folder", "{t.folder_label}" }
                            select {
                                id: "new-bookmark-folder", class: "text-input", value: "{folder_id}",
                                onchange: move |evt: FormEvent| {
                                    if let Some(Modal::NewBookmark(d)) = state.write().modal.as_mut() { d.folder_id = evt.value(); }
                                },
                                for opt in options {
                                    option { value: "{opt.0}", selected: opt.2, "{opt.1}" }
                                }
                            }
                        }
                    }
                    div { class: "modal-foot",
                        div { class: "grow" }
                        button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                        button { class: "btn primary", r#type: "submit", "{t.new_bm_submit}" }
                    }
                }
            }
        }
    }
}

// -- Unified Edit Bookmark Modal ---------------------------------------------

fn modal_edit_bookmark(lang: Lang, mut state: Signal<AppState>, dialog: &EditBookmarkDialog) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let url = dialog.url.clone();
    let url_copy = url.clone();
    let folder_path = dialog.folder_path.clone();
    let added_date = dialog.added_date.clone();
    let error_el: Element = match &dialog.error {
        Some(err) => rsx! { div { class: "field-error show", "{err}" } },
        None => rsx! {},
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.edit_bookmark}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.edit_bookmark, t.edit_bm_sub)}
                form {
                    class: "modal-form",
                    onsubmit: move |evt: FormEvent| { evt.prevent_default(); state.write().submit_edit_bookmark(); },
                    div { class: "modal-body",
                        div { class: "edit-meta-strip",
                            span { class: "edit-meta-item", {icon("folder", "xxs")} "{folder_path}" }
                            if let Some(date) = added_date {
                                span { class: "edit-meta-item", "{lang.added_on(&date)}" }
                            }
                            button {
                                class: "link-btn edit-copy-url",
                                r#type: "button",
                                onclick: move |_| state.write().copy_url(&url_copy),
                                "{t.copy_url}"
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "edit-bookmark-title", "{t.title_label}" }
                            input {
                                id: "edit-bookmark-title", class: "text-input", r#type: "text",
                                autocomplete: "off", autofocus: true, value: "{title}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::EditBookmark(d)) = state.write().modal.as_mut() { d.title = evt.value(); d.error = None; }
                                },
                            }
                        }
                        div { class: "form-field",
                            label { class: "field-label", r#for: "edit-bookmark-url", "{t.url_label}" }
                            input {
                                id: "edit-bookmark-url", class: "text-input mono", r#type: "text",
                                autocomplete: "off", spellcheck: "false", value: "{url}",
                                oninput: move |evt: FormEvent| {
                                    if let Some(Modal::EditBookmark(d)) = state.write().modal.as_mut() { d.url = evt.value(); d.error = None; }
                                },
                            }
                            {error_el}
                            div { class: "field-hint", "{t.url_hint}" }
                        }
                    }
                    div { class: "modal-foot",
                        div { class: "grow" }
                        button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                        button { class: "btn primary", r#type: "submit", "{t.edit_bm_submit}" }
                    }
                }
            }
        }
    }
}

// -- Save Modal (with inline Quit Browser!) ----------------------------------

fn modal_save(st: &AppState, mut state: Signal<AppState>, dialog: &SaveDialog) -> Element {
    let lang = st.lang;
    let t = tr(lang);
    let changed = st.changed_accounts();
    let blocked = st.blocked_browsers();
    let blocked_names = blocked.iter().map(|b| b.label()).collect::<Vec<_>>().join(lang.and_word());
    let can_save = !changed.is_empty() && blocked.is_empty();

    let row_els: Vec<Element> = changed
        .iter()
        .map(|(i, count)| {
            let account = &st.accounts[*i];
            let browser = account.loaded.info.browser;
            let running = st.running.is_running(browser);
            let cls = if running { "save-row blocked" } else { "save-row" };
            let name = account.display_name();
            let initial = avatar_initial(&name);
            let color = account_color(account.id());
            let label = account.label();
            let acct_key = account.id().to_string();
            let email = account_email(&account.loaded.info);
            let state_cls = if running { "save-row-state wait" } else { "save-row-state ok" };
            let state_label = if running {
                lang.need_quit_browser(browser.label())
            } else {
                t.ready.to_string()
            };
            let state_icon = if running { "warning" } else { "check" };
            rsx! {
                div { class: "{cls}", key: "{acct_key}",
                    span { class: "save-avatar", style: "background:{color}", "{initial}" }
                    div { class: "save-row-main",
                        div { class: "save-row-name-line",
                            {browser_icon(browser, "xxs")}
                            span { class: "save-row-name", "{label}" }
                        }
                        if !email.is_empty() {
                            span { class: "save-row-email", "{email}" }
                        }
                    }
                    span { class: "save-row-count", "{lang.count_items(*count)}" }
                    span { class: "{state_cls}", {icon(state_icon, "xxs")} "{state_label}" }
                }
            }
        })
        .collect();

    let blocked_btns: Vec<Element> = blocked
        .iter()
        .map(|&browser| {
            let b_label = browser.label();
            let quit_text = lang.quit_browser_btn(b_label);
            rsx! {
                button {
                    class: "btn sm bp-quit-btn",
                    key: "{b_label}",
                    r#type: "button",
                    onclick: move |_| state.write().request_quit_browser(browser, true),
                    {icon("power", "xs")}
                    "{quit_text}"
                }
            }
        })
        .collect();

    let callout: Element = if !blocked.is_empty() {
        let names = blocked_names.clone();
        rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main",
                    div {
                        strong { "{names} · {t.browser_running_hint}" }
                    }
                    div { class: "callout-action",
                        for btn in blocked_btns { {btn} }
                    }
                }
            }
        }
    } else if let Some(err) = dialog.error.as_deref() {
        let err = err.to_string();
        rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main", "{err}" }
            }
        }
    } else {
        rsx! {
            div { class: "callout ok",
                {icon("shield", "sm")}
                div { class: "callout-main",
                    strong { "{t.save_all_ready}" }
                    "{t.save_all_ready_sub}"
                }
            }
        }
    };

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.save_changes}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.save_changes, t.save_modal_sub)}
                div { class: "modal-body",
                    div { class: "save-targets",
                        for row in row_els { {row} }
                    }
                    {callout}
                    div { class: "sync-line",
                        {icon("info", "xs")}
                        span { "{t.save_sync_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow",
                        div { class: "foot-hint",
                            {icon("backup", "xs")}
                            span { "{t.save_foot_hint}" }
                        }
                    }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button { class: "btn primary", r#type: "button", disabled: !can_save, onclick: move |_| state.write().confirm_save(),
                        {icon("save", "sm")} "{t.backup_and_save}"
                    }
                }
            }
        }
    }
}

// -- Saved Results Modal -----------------------------------------------------

fn modal_saved(lang: Lang, mut state: Signal<AppState>, dialog: &SavedDialog) -> Element {
    let t = tr(lang);
    let ok_count = dialog.outcomes.iter().filter(|o| o.ok).count();
    let fail_count = dialog.outcomes.len().saturating_sub(ok_count);
    let all_ok = dialog.all_ok && fail_count == 0 && ok_count > 0;
    let any_failed = fail_count > 0;

    let title = lang.saved_summary_title(ok_count, fail_count, all_ok);
    let sub = lang.saved_summary_sub(dialog.total_items, ok_count, all_ok);
    let icon_name = if all_ok { "check" } else { "warning" };
    let icon_cls = if all_ok { "success-icon" } else { "success-icon failed" };

    let rows: Vec<Element> = dialog
        .outcomes
        .iter()
        .map(|o| {
            let cls = if o.ok { "saved-row" } else { "saved-row failed" };
            let state_cls = if o.ok { "save-row-state ok" } else { "save-row-state wait" };
            let state_label = if o.ok { t.save_ok_badge } else { t.save_fail_badge };
            let state_icon = if o.ok { "check" } else { "warning" };
            let account_id = o.account_id.clone();
            let label = o.label.clone();
            let err_el: Element = match &o.error {
                Some(err) => rsx! { div { class: "saved-row-error", "{err}" } },
                None => rsx! {},
            };
            let backup_el: Element = match &o.backup_path {
                Some(p) => rsx! { div { class: "saved-row-backup", {icon("backup", "xxs")} code { "{p}" } } },
                None => rsx! {},
            };
            let rebased_el: Element = if o.ok && o.rebased {
                rsx! {
                    div { class: "saved-row-rebased", "{t.saved_rebased_note}" }
                }
            } else {
                rsx! {}
            };
            rsx! {
                div { class: "{cls}", key: "{account_id}",
                    div { class: "saved-row-top",
                        span { class: "save-row-name", "{label}" }
                        span { class: "{state_cls}", {icon(state_icon, "xxs")} "{state_label}" }
                    }
                    {err_el}
                    {rebased_el}
                    {backup_el}
                }
            }
        })
        .collect();

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{t.save_results}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.save_results, "")}
                div { class: "modal-body",
                    div { class: "success-wrap",
                        div { class: "{icon_cls}", {icon(icon_name, "")} }
                        div { class: "success-title", "{title}" }
                        div { class: "success-sub", "{sub}" }
                    }
                    div { class: "saved-results",
                        for row in rows { {row} }
                    }
                    if any_failed {
                        div { class: "callout warn",
                            {icon("warning", "sm")}
                            div { class: "callout-main",
                                strong { "{t.saved_fail_callout_title}" }
                                "{t.saved_fail_callout_body}"
                            }
                        }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow",
                        div { class: "foot-hint",
                            {icon("shield", "xs")}
                            span { "{t.saved_foot_hint}" }
                        }
                    }
                    if any_failed {
                        button { class: "btn", r#type: "button",
                            onclick: move |_| { state.write().close_modal(); state.write().refresh_clicked(); },
                            "{t.rescan_accounts}"
                        }
                    }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.done}" }
                }
            }
        }
    }
}

// -- Backups Modal -----------------------------------------------------------

fn format_bytes(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn modal_backups(st: &AppState, mut state: Signal<AppState>, dialog: &BackupsDialog) -> Element {
    let t = tr(st.lang);
    let backups = st.backups.clone();
    let error_el: Element = match dialog.error.as_deref().or(st.backups_error.as_deref()) {
        Some(err) => rsx! {
            div { class: "callout warn",
                {icon("warning", "sm")}
                div { class: "callout-main", "{err}" }
            }
        },
        None => rsx! {},
    };
    let list_el: Element = if backups.is_empty() {
        let note = st
            .backups_error
            .clone()
            .unwrap_or_else(|| t.backups_empty_note.to_string());
        rsx! {
            div { class: "backup-empty",
                div { class: "empty-icon", {icon("backup", "")} }
                div { class: "empty-title", "{t.backups_empty_title}" }
                div { class: "empty-text", "{note}" }
            }
        }
    } else {
        let rows: Vec<Element> = backups
            .iter()
            .enumerate()
            .map(|(i, backup)| {
                let matched = st.backup_account_match(backup);
                let title = backup.created_at.clone();
                let source = backup.source_path.display().to_string();
                let size = format_bytes(backup.byte_len);
                let path = backup.backup_path.display().to_string();
                let acct_badge = matched.map(|a| {
                    (
                        a.label(),
                        a.loaded.info.browser,
                        account_color(a.id()),
                        avatar_initial(&a.display_name()),
                    )
                });
                rsx! {
                    div { class: "backup-row", key: "{path}",
                        if let Some((_, _, color, initial)) = &acct_badge {
                            span { class: "backup-avatar", style: "background:{color}", "{initial}" }
                        } else {
                            span { class: "backup-avatar fallback", {icon("backup", "xs")} }
                        }
                        div { class: "backup-main",
                            div { class: "backup-title",
                                if let Some((label, browser, _, _)) = &acct_badge {
                                    span { class: "backup-acct",
                                        {browser_icon(*browser, "xxs")}
                                        "{label}"
                                    }
                                }
                                span { class: "backup-time", "{title}" }
                                span { class: "backup-size", "{size}" }
                            }
                            div { class: "backup-meta", title: "{source}", "{source}" }
                        }
                        button {
                            class: "btn sm soft", r#type: "button",
                            onclick: move |_| state.write().restore_backup(i),
                            "{t.load_draft}"
                        }
                    }
                }
            })
            .collect();
        rsx! {
            div { class: "backup-list",
                for row in rows { {row} }
            }
        }
    };

    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal backups", role: "dialog", aria_modal: "true", aria_label: "{t.backups_restore}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.backups_restore, t.backups_sub)}
                div { class: "modal-body",
                    {error_el}
                    {list_el}
                    div { class: "modal-note",
                        {icon("info", "xs")}
                        span { "{t.backups_note}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", onclick: move |_| state.write().backups_reload(), "{t.refresh_list}" }
                    button { class: "btn primary", r#type: "button", onclick: move |_| state.write().close_modal(), "{t.close}" }
                }
            }
        }
    }
}

// -- Confirm Modal -----------------------------------------------------------

fn modal_confirm(lang: Lang, mut state: Signal<AppState>, dialog: &ConfirmDialog) -> Element {
    let t = tr(lang);
    let title = dialog.title.clone();
    let body = dialog.body.clone();
    let confirm_label = dialog.confirm_label.clone();
    let action = dialog.action.clone();
    let is_busy = dialog.quitting;
    let btn_label = if is_busy {
        t.quitting_label.to_string()
    } else {
        confirm_label
    };
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal", role: "dialog", aria_modal: "true", aria_label: "{title}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, &title, "")}
                div { class: "modal-body",
                    div { class: "callout warn",
                        {icon("warning", "sm")}
                        div { class: "callout-main", "{body}" }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn ghost", r#type: "button", disabled: is_busy, onclick: move |_| state.write().close_modal(), "{t.cancel}" }
                    button {
                        class: "btn primary danger-solid",
                        r#type: "button",
                        autofocus: true,
                        disabled: is_busy,
                        onclick: move |_| {
                            if let ConfirmAction::QuitBrowser { browser, return_to_save } = action.clone() {
                                state.write().set_confirm_quitting(true);
                                spawn(async move {
                                    let outcome = run_blocking(move || (quit_browser(browser), browser_running())).await;
                                    if let Some((result, running)) = outcome {
                                        state.write().finish_quit_browser(browser, return_to_save, result, running);
                                    } else {
                                        state.write().finish_quit_browser(
                                            browser,
                                            return_to_save,
                                            Err("后台退出任务中断，请重试。".to_string()),
                                            BrowserRunning { chrome: true, edge: true },
                                        );
                                    }
                                });
                            } else {
                                state.write().confirm_action();
                            }
                        },
                        "{btn_label}"
                    }
                }
            }
        }
    }
}

// -- Help & Shortcuts Modal --------------------------------------------------

fn shortcut_row(keys: &[&str], label: &str) -> Element {
    let keys: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    let label = label.to_string();
    rsx! {
        div { class: "shortcut-row",
            span { "{label}" }
            span { class: "keys",
                for k in keys { kbd { class: "k", "{k}" } }
            }
        }
    }
}

fn modal_help(lang: Lang, mut state: Signal<AppState>) -> Element {
    let t = tr(lang);
    let left_shortcuts: Vec<Element> = vec![
        shortcut_row(&["Ctrl", "K"], t.search_aria),
        shortcut_row(&["Ctrl", "J"], t.switch_account),
        shortcut_row(&["↑", "↓"], "↑ / ↓"),
        shortcut_row(&["Shift", "↑/↓"], "Shift + ↑ / ↓"),
        shortcut_row(&["Alt", "↑/↓"], "Alt + ↑ / ↓"),
        shortcut_row(&["Space"], t.select_all),
        shortcut_row(&["Enter"], t.open_link),
        shortcut_row(&["Esc"], t.clear_search),
    ];
    let right_shortcuts: Vec<Element> = vec![
        shortcut_row(&["Ctrl", "N"], t.new_bookmark),
        shortcut_row(&["Ctrl", "Shift", "N"], t.new_folder),
        shortcut_row(&["F2"], t.inline_rename),
        shortcut_row(&["Ctrl", "C"], t.copy_url),
        shortcut_row(&["Ctrl", "Shift", "C"], t.copy_to_others),
        shortcut_row(&["Ctrl", "Shift", "M"], t.move_modal_title),
        shortcut_row(&["Delete"], t.delete),
        shortcut_row(&["Ctrl", "Z", "/", "S"], t.save_changes),
    ];
    rsx! {
        div { class: "modal-backdrop", onclick: move |_| state.write().close_modal(),
            div {
                class: "modal help", role: "dialog", aria_modal: "true", aria_label: "{t.help_shortcuts}",
                onclick: move |evt: MouseEvent| evt.stop_propagation(),
                {modal_head(state, t.help_shortcuts, t.help_sub)}
                div { class: "modal-body",
                    div { class: "help-body",
                        div { class: "help-lead",
                            {icon("shield", "sm")}
                            span { "{t.help_lead}" }
                        }
                        div { class: "help-cols",
                            div { class: "help-section",
                                h4 { "{t.help_nav}" }
                                div { class: "shortcut-list",
                                    for row in left_shortcuts { {row} }
                                }
                            }
                            div { class: "help-section",
                                h4 { "{t.help_org}" }
                                div { class: "shortcut-list",
                                    for row in right_shortcuts { {row} }
                                }
                            }
                        }
                    }
                }
                div { class: "modal-foot",
                    div { class: "grow" }
                    button { class: "btn primary", r#type: "button", autofocus: true, onclick: move |_| state.write().close_modal(), "{t.got_it}" }
                }
            }
        }
    }
}
