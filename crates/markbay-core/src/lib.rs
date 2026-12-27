//! MarkBay core library.
//!
//! Module ownership (kept intentionally small):
//! - `model`: shared lossless bookmark model + Browser enum (root-owned)
//! - `codec`: Chromium Bookmarks JSON codec + checksum (codec-dev)
//! - `accounts`: browser roots, account discovery + metadata (platform-dev)
//! - `guard`: cross-platform browser process detection (platform-dev)
//! - `fsutil`: backups, atomic replacement, app data dirs (platform-dev)
//! - `ops`: pure tree/search/edit operations (lead)
//! - `service`: load/save orchestration (lead)

#![forbid(unsafe_code)]

pub mod accounts;
pub mod browser_transfer;
pub mod codec;
pub mod fsutil;
pub mod guard;
pub mod live_bridge;
pub mod model;
pub mod ops;
pub mod service;
pub mod ws;

pub use model::{BookmarkNode, BookmarkRoots, BookmarksFile, Browser, NodeKind};
