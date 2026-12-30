//! MarkBay desktop entry point (Dioxus 0.7.10 desktop renderer).
//!
//! Windows notes:
//! - The UI uses the installed WebView2 Evergreen runtime (shipped with Windows
//!   11 / current Windows 10). If the runtime is missing, install it from
//!   <https://developer.microsoft.com/microsoft-edge/webview2/>; an explicit
//!   `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` override is still honoured by WebView2.
//! - Dioxus creates the window hidden while wry builds the WebView2 controller.
//!   wry 0.53 then calls `controller.MoveFocus(PROGRAMMATIC)`, which returns
//!   E_INVALIDARG and panics when the window is hidden. Showing + focusing the
//!   window in `with_on_window` fixes startup (verified on WebView2 142).
//! - `MARKBAY_CDP_PORT` is a debug-build-only local diagnostics hook; it is
//!   ignored in release builds.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod i18n;
mod icons;
mod live;
mod state;
mod ui;

use dioxus::desktop::tao::window::Icon;
use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

fn main() {
    // Start the loopback bridge before opening the window without touching
    // browser profile directories yet. Scanning runs asynchronously once the
    // native window is active (so macOS privacy prompts present cleanly and
    // Windows/Linux startup never stalls before first paint).
    let data_dir = markbay_core::fsutil::default_data_dir();
    if let Err(err) = live::start(&data_dir) {
        eprintln!("MarkBay live sync unavailable: {err}");
    }

    let window = WindowBuilder::new()
        .with_title("MarkBay")
        .with_inner_size(LogicalSize::new(1180.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1000.0, 680.0))
        .with_always_on_top(false);
    let mut cfg = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_disable_context_menu(true)
        .with_disable_drag_drop_handler(true)
        .with_on_window(|window, _dom| {
            window.set_visible(true);
            window.set_focus();
        });
    if let Ok(icon) = Icon::from_rgba(icons::window_icon_rgba(64), 64, 64) {
        cfg = cfg.with_icon(icon);
    }

    #[cfg(all(target_os = "windows", debug_assertions))]
    if let Ok(port) = std::env::var("MARKBAY_CDP_PORT") {
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            cfg = cfg.with_windows_browser_args(format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
            ));
        }
    }

    dioxus::LaunchBuilder::desktop()
        .with_cfg(cfg)
        .launch(ui::App);
}
