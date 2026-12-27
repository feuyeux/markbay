//! Inline SVG icon set for MarkBay.
//! No external icon font, image, or CDN is used anywhere in the app.

use dioxus::prelude::*;

pub fn icon(name: &str, extra_class: &str) -> Element {
    let class = if extra_class.is_empty() {
        "icon".to_string()
    } else {
        format!("icon {extra_class}")
    };
    match name {
        // Custom MarkBay emblem: a sheltered harbor bay ("U" dock) cradling a
        // sharp M-crowned notched bookmark ribbon with a seafoam beacon dot.
        "brand" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none",
                // Crisp white M-peaked ribbon with deep top valley and bottom V-notch
                path {
                    d: "M6.6 5.6a1.4 1.4 0 0 1 2.26-1.1L12 6.9l3.14-2.4a1.4 1.4 0 0 1 2.26 1.1v9.5a.8.8 0 0 1-1.3.63L12 12.6l-4.1 3.13a.8.8 0 0 1-1.3-.63V5.6Z",
                    fill: "#ffffff",
                }
                // Harbor bay crescent dock below the ribbon
                path {
                    d: "M4.1 14.9a8.0 7.6 0 0 0 15.8 0",
                    stroke: "#5eead4",
                    stroke_width: "2.3",
                    stroke_linecap: "round",
                }
                // Beacon dot hovering cleanly in the M-valley
                circle { cx: "12", cy: "3.35", r: "1.35", fill: "#99f6e4" }
            }
        },
        "chrome" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.85", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "9" }
                circle { cx: "12", cy: "12", r: "3.4" }
                path { d: "M12 8.6h7.8M9.05 13.7 5.15 6.95M14.95 13.7l-3.9 6.75" }
            }
        },
        "edge" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.85", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M20.3 13.4c.1-.45.2-.92.2-1.4A8.5 8.5 0 0 0 4.3 8.4" }
                path { d: "M19.8 14.5H11a3.2 3.2 0 0 0 1.4 6c2.6 0 4.8-1 6.3-2.5" }
                path { d: "M12.4 20.5A8.5 8.5 0 0 1 3.5 12c0-2.6 1.2-4.9 3.1-6.5 2.7-2.2 6.8-2.2 9.4.2 1.6 1.5 2 3.8.5 5.4-1.1 1.2-3.1 1.3-4.6.6" }
            }
        },
        "bookmark" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M7 4.8A1.8 1.8 0 0 1 8.8 3h6.4A1.8 1.8 0 0 1 17 4.8V21l-5-3.2L7 21Z" }
            }
        },
        "search" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "10.8", cy: "10.8", r: "6.8" }
                path { d: "m20 20-4.1-4.1" }
            }
        },
        "plus" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.85", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M12 5v14M5 12h14" }
            }
        },
        "folder-plus" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M3.5 7.2a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8.1a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z" }
                path { d: "M12 10.7v5.2M9.4 13.3h5.2" }
            }
        },
        "chevron" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m9.5 6.5 5.5 5.5-5.5 5.5" }
            }
        },
        "folder" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M3.5 7.2a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8.1a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z" }
            }
        },
        "folder-open" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M3.5 18.5V7.2a2 2 0 0 1 2-2h3.6l1.9 2h6.8a1.8 1.8 0 0 1 1.8 1.8v1.2" }
                path { d: "M3.5 18.5 5.6 11a1.5 1.5 0 0 1 1.45-1.1h12.6a1.1 1.1 0 0 1 1.05 1.4l-2 6.4a1.8 1.8 0 0 1-1.7 1.3H5.2a1.7 1.7 0 0 1-1.7-1.5Z" }
            }
        },
        "copy" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                rect { x: "8.5", y: "8.5", width: "11", height: "11", rx: "2.2" }
                path { d: "M15.5 8.5V6.2A2.2 2.2 0 0 0 13.3 4H6.2A2.2 2.2 0 0 0 4 6.2v7.1a2.2 2.2 0 0 0 2.2 2.2h2.3" }
            }
        },
        "duplicates" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                rect { x: "8", y: "7.5", width: "11.5", height: "12", rx: "2.2" }
                path { d: "M15.5 7.5V5.7A1.7 1.7 0 0 0 13.8 4H6.2A1.7 1.7 0 0 0 4.5 5.7v8.6A1.7 1.7 0 0 0 6.2 16H8" }
                path { d: "M11.5 12h4.5M11.5 15.2h3" }
            }
        },
        "clipboard" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M9 4.5h6a1 1 0 0 1 1 1v1a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1v-1a1 1 0 0 1 1-1Z" }
                path { d: "M8 6H6.5A2 2 0 0 0 4.5 8v10.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2H16" }
            }
        },
        "trash" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4.5 7h15M9.5 7V4.5a.8.8 0 0 1 .8-.8h3.4a.8.8 0 0 1 .8.8V7" }
                path { d: "M6.8 7 7.7 18.7a1.8 1.8 0 0 0 1.8 1.6h5a1.8 1.8 0 0 0 1.8-1.6L17.2 7" }
                path { d: "M10.2 11v5.2M13.8 11v5.2" }
            }
        },
        "undo" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M8.8 7 4 11.8l4.8 4.8" }
                path { d: "M4.5 11.8H14a5.5 5.5 0 0 1 5.5 5.5v1.2" }
            }
        },
        "redo" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m15.2 7 4.8 4.8-4.8 4.8" }
                path { d: "M19.5 11.8H10a5.5 5.5 0 0 0-5.5 5.5v1.2" }
            }
        },
        "help" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "9" }
                path { d: "M9.6 9.3a2.4 2.4 0 1 1 3.9 1.9c-.9.6-1.5 1.1-1.5 2.1" }
                circle { cx: "12", cy: "16.8", r: ".8", fill: "currentColor", stroke: "none" }
            }
        },
        "close" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.9", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m6.5 6.5 11 11M17.5 6.5l-11 11" }
            }
        },
        "grid" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                rect { x: "4", y: "4", width: "6.5", height: "6.5", rx: "1.6" }
                rect { x: "13.5", y: "4", width: "6.5", height: "6.5", rx: "1.6" }
                rect { x: "4", y: "13.5", width: "6.5", height: "6.5", rx: "1.6" }
                rect { x: "13.5", y: "13.5", width: "6.5", height: "6.5", rx: "1.6" }
            }
        },
        "empty" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M3.5 7.2a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8.1a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z" }
                path { d: "M9.2 13.2h5.6" }
            }
        },
        "more" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none",
                circle { cx: "5.5", cy: "12", r: "1.5", fill: "currentColor" }
                circle { cx: "12", cy: "12", r: "1.5", fill: "currentColor" }
                circle { cx: "18.5", cy: "12", r: "1.5", fill: "currentColor" }
            }
        },
        "check" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.3", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m5 12.6 4.4 4.4L19 7.2" }
            }
        },
        "minus" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2.4", stroke_linecap: "round",
                path { d: "M6 12h12" }
            }
        },
        "shield" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M12 3 4.5 6.5v5.2c0 4.4 3 7.5 7.5 9.1 4.5-1.6 7.5-4.7 7.5-9.1V6.5Z" }
                path { d: "m8.8 12.1 2.2 2.2 4.3-4.4" }
            }
        },
        "lock" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                rect { x: "5.5", y: "10.5", width: "13", height: "9.5", rx: "2.2" }
                path { d: "M8.5 10.5V7.8a3.5 3.5 0 0 1 7 0v2.7" }
            }
        },
        "warning" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M10.4 4.8 3.6 17a1.8 1.8 0 0 0 1.6 2.7h13.6a1.8 1.8 0 0 0 1.6-2.7L13.6 4.8a1.8 1.8 0 0 0-3.2 0Z" }
                path { d: "M12 9.5v4.3" }
                circle { cx: "12", cy: "16.6", r: ".85", fill: "currentColor", stroke: "none" }
            }
        },
        "external" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M14.5 4.5h5v5M19.5 4.5l-8.5 8.5" }
                path { d: "M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4" }
            }
        },
        "backup" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 8.8" }
                path { d: "M4.5 4.8v4h4" }
                path { d: "M12 8.2v4.1l2.7 1.6" }
            }
        },
        "open" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4 7.5A2.3 2.3 0 0 1 6.3 5.2h3.2l2 2h6.2A2.3 2.3 0 0 1 20 9.5v7.2a2.3 2.3 0 0 1-2.3 2.3H6.3A2.3 2.3 0 0 1 4 16.7Z" }
            }
        },
        "info" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "9" }
                path { d: "M12 11v5" }
                circle { cx: "12", cy: "8", r: ".85", fill: "currentColor", stroke: "none" }
            }
        },
        "move" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4 7.5A2.3 2.3 0 0 1 6.3 5.2h3.2l2 2h6.2A2.3 2.3 0 0 1 20 9.5v7.2a2.3 2.3 0 0 1-2.3 2.3H6.3A2.3 2.3 0 0 1 4 16.7Z" }
                path { d: "M9 12.8h6M12.7 10.3l2.5 2.5-2.5 2.5" }
            }
        },
        "edit" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4.5 19.5h4L19 9a1.8 1.8 0 0 0 0-2.6l-1.4-1.4a1.8 1.8 0 0 0-2.6 0L4.5 15.5Z" }
                path { d: "m13.2 6.8 4 4" }
            }
        },
        "link" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M10.2 13.8a3.8 3.8 0 0 0 5.4 0l2.7-2.7a3.8 3.8 0 0 0-5.4-5.4l-1.3 1.3" }
                path { d: "M13.8 10.2a3.8 3.8 0 0 0-5.4 0l-2.7 2.7a3.8 3.8 0 0 0 5.4 5.4l1.3-1.3" }
            }
        },
        "cloud" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" }
            }
        },
        "refresh" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M20 11a8 8 0 0 0-14.6-4.4L4 8.5" }
                path { d: "M4 4v4.5h4.5" }
                path { d: "M4 13a8 8 0 0 0 14.6 4.4L20 15.5" }
                path { d: "M20 20v-4.5h-4.5" }
            }
        },
        "sun" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "4.2" }
                path { d: "M12 2.8v2M12 19.2v2M4.8 4.8l1.4 1.4M17.8 17.8l1.4 1.4M2.8 12h2M19.2 12h2M4.8 19.2l1.4-1.4M17.8 6.2l1.4-1.4" }
            }
        },
        "moon" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M19.5 14.5A7.6 7.6 0 0 1 9.5 4.5a7.8 7.8 0 1 0 10 10Z" }
            }
        },
        "sparkles" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m12 3 1.7 5.2L19 10l-5.3 1.8L12 17l-1.7-5.2L5 10l5.3-1.8Z" }
                path { d: "M19 16.5v3M17.5 18h3M5.5 4.5v2.5M4.2 5.7h2.5" }
            }
        },
        "power" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.9", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M12 3.5v7.5" }
                path { d: "M7.2 6.8a7.4 7.4 0 1 0 9.6 0" }
            }
        },
        "switch" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "m7 8-3 3 3 3M4 11h12" }
                path { d: "m17 16 3-3-3-3M20 13H8" }
            }
        },
        "density-compact" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.85", stroke_linecap: "round",
                path { d: "M4.5 6.5h15M4.5 10.2h15M4.5 13.8h15M4.5 17.5h15" }
            }
        },
        "density-comfort" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.85", stroke_linecap: "round",
                path { d: "M4.5 7h15M4.5 12h15M4.5 17h15" }
            }
        },
        "grip" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none",
                circle { cx: "9.5", cy: "7", r: "1.3", fill: "currentColor" }
                circle { cx: "14.5", cy: "7", r: "1.3", fill: "currentColor" }
                circle { cx: "9.5", cy: "12", r: "1.3", fill: "currentColor" }
                circle { cx: "14.5", cy: "12", r: "1.3", fill: "currentColor" }
                circle { cx: "9.5", cy: "17", r: "1.3", fill: "currentColor" }
                circle { cx: "14.5", cy: "17", r: "1.3", fill: "currentColor" }
            }
        },
        "eye-off" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M3.5 3.5 20.5 20.5" }
                path { d: "M10.6 5.2A9.7 9.7 0 0 1 12 5c5.4 0 8.8 4.4 9.5 7-.3 1.1-1.2 2.7-2.7 4.1" }
                path { d: "M6.8 6.8C4.4 8.3 3 10.5 2.5 12c.7 2.6 4.1 7 9.5 7 1.7 0 3.2-.4 4.5-1.1" }
            }
        },
        "eye" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M2.5 12C3.3 9.3 6.7 5 12 5s8.7 4.3 9.5 7c-.8 2.7-4.2 7-9.5 7s-8.7-4.3-9.5-7Z" }
                circle { cx: "12", cy: "12", r: "3" }
            }
        },
        "arrow-up" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.9", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M12 19V5M6.5 10.5 12 5l5.5 5.5" }
            }
        },
        "arrow-down" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.9", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M12 5v14M6.5 13.5 12 19l5.5-5.5" }
            }
        },
        "keyboard" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                rect { x: "3", y: "6", width: "18", height: "12", rx: "2.2" }
                path { d: "M7 10h.01M10.5 10h.01M13.5 10h.01M17 10h.01M7 14h10" }
            }
        },
        "globe" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.75", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "8.8" }
                path { d: "M3.5 12h17M12 3.2c2.5 2.5 3.6 5.6 3.6 8.8s-1.1 6.3-3.6 8.8c-2.5-2.5-3.6-5.6-3.6-8.8s1.1-6.3 3.6-8.8Z" }
            }
        },
        "save" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M5 4.8A1.8 1.8 0 0 1 6.8 3h8.9L19.5 6.8v12.4a1.8 1.8 0 0 1-1.8 1.8H6.8A1.8 1.8 0 0 1 5 19.2Z" }
                path { d: "M8.5 3v5h6.5V3M8.5 21v-6.5h7V21" }
            }
        },
        "discard" => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                path { d: "M4 7h11.5a4.5 4.5 0 0 1 0 9H11" }
                path { d: "M7.5 3.5 4 7l3.5 3.5" }
            }
        },
        _ => rsx! {
            svg { class: "{class}", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round", stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "8" }
            }
        },
    }
}

/// Generate a crisp 4x4 supersampled RGBA native window icon matching the
/// MarkBay emblem (teal squircle + white M-ribbon + seafoam bay arc + beacon).
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The software rasterizer intentionally works in f32 over bounded pixel coordinates and clamps each channel to 0.0..=255.0 before casting to u8."
)]
pub fn window_icon_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size as usize) * (size as usize) * 4];
    let s = size as f32;
    let ss = 4usize;
    let inv = 1.0 / (ss * ss) as f32;

    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }

    fn blend(dst: &mut [f32; 4], rgb: [f32; 3], alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let out_a = a + dst[3] * (1.0 - a);
        if out_a > 1e-6 {
            for i in 0..3 {
                dst[i] = (rgb[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
            }
        }
        dst[3] = out_a;
    }

    fn inside_rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= r * r
    }

    fn inside_ribbon(x: f32, y: f32) -> bool {
        // Coordinates in 0..24 viewBox space matching the SVG emblem.
        if !(6.4..=17.6).contains(&x) || !(4.2..=15.8).contains(&y) {
            return false;
        }
        // Top M-crown valley (dipping down to y=7.1 at center x=12).
        let dist_c = (x - 12.0).abs();
        let top_y = if dist_c < 3.6 {
            7.1 - (dist_c / 3.6) * 2.9
        } else {
            4.2 + ((dist_c - 3.6) / 2.0).powi(2) * 0.9
        };
        // Bottom V-notch (cutting up to y=12.4 at center x=12).
        let bot_y = 12.4 + (dist_c / 5.6) * 3.4;
        y >= top_y && y <= bot_y
    }

    fn inside_bay_arc(x: f32, y: f32) -> bool {
        // Thick semicircular bay cradle centered at (12, 14.9), radius 7.9.
        let cx = 12.0f32;
        let cy = 14.9f32;
        if y < cy {
            let lx = x - 4.1;
            let ly = y - cy;
            let rx = x - 19.9;
            let ry = y - cy;
            return (lx * lx + ly * ly) <= 1.25 * 1.25 || (rx * rx + ry * ry) <= 1.25 * 1.25;
        }
        let dx = x - cx;
        let dy = y - cy;
        let d = (dx * dx + dy * dy).sqrt();
        (d - 7.9).abs() <= 1.25
    }

    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (px as f32 + (sx as f32 + 0.5) / ss as f32) / s * 24.0;
                    let v = (py as f32 + (sy as f32 + 0.5) / ss as f32) / s * 24.0;
                    let mut sample = [0.0f32; 4];

                    // Background squircle with diagonal teal -> deep cyan gradient.
                    if inside_rounded_rect(u, v, 0.5, 0.5, 23.5, 23.5, 5.8) {
                        let t = ((u + v) / 48.0).clamp(0.0, 1.0);
                        let bg = [
                            lerp(22.0, 7.0, t),
                            lerp(160.0, 68.0, t),
                            lerp(140.0, 75.0, t),
                        ];
                        blend(&mut sample, bg, 1.0);
                        // Subtle top specular highlight along inner bevel.
                        if v < 3.2 && inside_rounded_rect(u, v, 1.2, 1.2, 22.8, 22.8, 5.0) {
                            let h = ((3.2 - v) / 2.2) * 0.14;
                            blend(&mut sample, [255.0, 255.0, 255.0], h);
                        }
                        if inside_ribbon(u, v) {
                            blend(&mut sample, [255.0, 255.0, 255.0], 1.0);
                        }
                        if inside_bay_arc(u, v) {
                            blend(&mut sample, [94.0, 234.0, 212.0], 1.0);
                        }
                        let dx = u - 12.0;
                        let dy = v - 3.35;
                        if dx * dx + dy * dy <= 1.45 * 1.45 {
                            blend(&mut sample, [153.0, 246.0, 228.0], 1.0);
                        }
                    }

                    for i in 0..3 {
                        acc[i] += sample[i] * sample[3] * inv;
                    }
                    acc[3] += sample[3] * inv;
                }
            }
            let idx = ((py as usize) * (size as usize) + (px as usize)) * 4;
            let out_a = acc[3].clamp(0.0, 1.0);
            if out_a > 1e-6 {
                out[idx] = (acc[0] / out_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = (acc[1] / out_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = (acc[2] / out_a).round().clamp(0.0, 255.0) as u8;
            }
            out[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_has_expected_size_and_alpha() {
        let rgba = window_icon_rgba(64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        // Corner pixel outside rounded squircle is transparent; center ribbon is opaque white.
        assert_eq!(rgba[3], 0);
        let center = (32 * 64 + 32) * 4;
        assert_eq!(rgba[center + 3], 255);
        assert!(rgba[center] > 240 && rgba[center + 1] > 240 && rgba[center + 2] > 240);
    }
}
