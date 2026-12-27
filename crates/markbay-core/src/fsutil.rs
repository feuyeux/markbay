//! Backups, atomic replacement and app data directories.
//!
//! ## Backup layout
//!
//! `backup_bookmarks(source, backup_root)` creates one directory per backup:
//!
//! ```text
//! <backup_root>/
//!   <id>/
//!     Bookmarks          <- raw snapshot: exact original bytes, same basename
//!     manifest.json      <- metadata (schema, id, created_at, source_path,
//!                           snapshot_file, byte_len, sha256)
//! ```
//!
//! * `id` is the backup directory name:
//!   `YYYYMMDD-HHMMSS-mmm-<8 lowercase hex>` in **UTC** (timestamp + random
//!   suffix so several accounts backed up in the same millisecond never clash).
//! * `BackupInfo.backup_path` points to the copied **raw snapshot file**
//!   (normally `<id>/Bookmarks`; the source file's basename is preserved),
//!   whose bytes are exactly the bytes that were read from the source.
//! * `BackupInfo.manifest_path` points to `<id>/manifest.json`.
//! * Both files live in the per-backup directory `<backup_root>/<id>/`.
//! * `BackupInfo.created_at` is UTC RFC 3339 with milliseconds, e.g.
//!   `2026-12-25T10:44:16.789Z` (fixed width, so lexical order == time order).
//!   Within one process, timestamps are strictly increasing: if two backups
//!   start in the same millisecond the later one is advanced by 1 ms, so
//!   "newest first" is deterministic even for rapid back-to-back backups.
//! * `BackupInfo.byte_len` is the snapshot length in bytes.
//!
//! The source is only ever read. Backups are never deleted by this module.
//! If writing the snapshot or manifest fails, the incomplete backup directory
//! is removed and an error is returned; `list_backups` ignores directories
//! without a valid manifest + snapshot.
//!
//! `list_backups(backup_root)` scans immediate subdirectories, skips anything
//! that is not a well-formed backup, and returns them newest first (by
//! `created_at`, then `id` descending). A missing `backup_root` is treated as
//! "no backups yet" (`Ok(vec![])`); an unreadable path is an error.
//!
//! ## Atomic writes
//!
//! `atomic_write(path, bytes)`:
//!
//! 1. creates a uniquely named temp file in the **same directory** as `path`
//!    (`.markbay-write-<uuid>.tmp`), so it is on the same volume;
//! 2. writes all bytes and calls `sync_all()` (fsync);
//! 3. on Unix, carries over the existing destination's permission bits;
//! 4. closes the temp file and replaces `path` with `std::fs::rename`
//!    (`rename(2)` on Unix; `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)` on
//!    Windows), which atomically replaces an existing destination file;
//! 5. on Unix, best-effort fsyncs the parent directory;
//! 6. removes the temp file if any step before the rename failed.
//!
//! If writing or replacing fails, the original destination is left untouched
//! and no temp file is left behind. The destination's parent directory must
//! already exist (it is not created implicitly).
//!
//! ## App data
//!
//! `default_data_dir()` returns the **local, non-roaming** data directory:
//!
//! * Windows: `%LOCALAPPDATA%\MarkBay` (never `%APPDATA%` / Roaming);
//! * macOS: `~/Library/Application Support/MarkBay`;
//! * Linux: `$XDG_DATA_HOME/MarkBay` or `~/.local/share/MarkBay`.
//!
//! Backups live under `default_data_dir().join("backups")` (see
//! [`default_backup_dir`]); `save_targets` calls
//! `backup_bookmarks(bookmarks_path, &data_dir.join("backups"))`.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::accounts::Platform;

/// Directory name MarkBay uses under the platform's local data directory.
pub const APP_DIR_NAME: &str = "MarkBay";
/// Subdirectory of the data dir that holds backups.
pub const BACKUPS_DIR_NAME: &str = "backups";

const MANIFEST_FILE_NAME: &str = "manifest.json";
const FALLBACK_SNAPSHOT_FILE_NAME: &str = "Bookmarks";
const MANIFEST_SCHEMA: u32 = 1;
const TEMP_FILE_PREFIX: &str = ".markbay-write-";

/// Metadata for one backup under `backup_root`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    /// Backup directory name, e.g. `20261225-104416-789-a1b2c3d4`.
    pub id: String,
    /// Path recorded when the backup was taken (the file that was read).
    pub source_path: PathBuf,
    /// Copied raw snapshot **file** (exact original bytes), e.g.
    /// `<backup_root>/<id>/Bookmarks`.
    pub backup_path: PathBuf,
    /// `<backup_root>/<id>/manifest.json`.
    pub manifest_path: PathBuf,
    /// UTC RFC 3339 timestamp with milliseconds, e.g. `2026-12-25T10:44:16.789Z`.
    pub created_at: String,
    /// Length of the snapshot in bytes.
    pub byte_len: u64,
}

/// On-disk `manifest.json` format (schema 1).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupManifest {
    schema: u32,
    id: String,
    created_at: String,
    source_path: String,
    snapshot_file: String,
    byte_len: u64,
    sha256: String,
}

// ---------------------------------------------------------------------------
// App data directories
// ---------------------------------------------------------------------------

/// Local (non-roaming) MarkBay data directory for the current user.
///
/// See the module docs for the per-OS mapping. If the home directory cannot be
/// resolved, the environment-based mapping in [`local_data_dir_for`] is used,
/// with the OS temp directory as a last resort.
pub fn default_data_dir() -> PathBuf {
    if let Some(base) = directories::BaseDirs::new() {
        return base.data_local_dir().join(APP_DIR_NAME);
    }
    local_data_dir_for(Platform::current(), |key| std::env::var_os(key))
}

/// Default backup root (`<data dir>/backups`).
pub fn default_backup_dir() -> PathBuf {
    default_data_dir().join(BACKUPS_DIR_NAME)
}

/// Pure, host-independent mapping for the local data directory. Exposed so the
/// Windows/macOS/Linux layout can be verified on any host (and used as the
/// fallback when `directories` cannot resolve the home directory).
///
/// * Windows: `%LOCALAPPDATA%\MarkBay`, falling back to
///   `%USERPROFILE%\AppData\Local\MarkBay` (never roaming `%APPDATA%`).
/// * macOS: `~/Library/Application Support/MarkBay`.
/// * Linux: `$XDG_DATA_HOME/MarkBay` or `~/.local/share/MarkBay`.
///
/// Empty/whitespace environment values are ignored. If nothing is available
/// the OS temp directory is the last resort.
pub fn local_data_dir_for(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let base = match platform {
        Platform::Windows => env_nonempty(&env, "LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env_nonempty(&env, "USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Local"))
            })
            .unwrap_or_else(std::env::temp_dir),
        Platform::MacOs => env_nonempty(&env, "HOME")
            .map(PathBuf::from)
            .map(|home| home.join("Library").join("Application Support"))
            .unwrap_or_else(std::env::temp_dir),
        Platform::Linux => env_nonempty(&env, "XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env_nonempty(&env, "HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(std::env::temp_dir),
    };
    base.join(APP_DIR_NAME)
}

fn env_nonempty(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<OsString> {
    let value = env(key)?;
    if value.is_empty() || value.to_string_lossy().trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

// ---------------------------------------------------------------------------
// Backups
// ---------------------------------------------------------------------------

/// Copy `source` (normally a profile's `Bookmarks`) byte-for-byte into a new
/// timestamped backup directory under `backup_root`, together with a
/// `manifest.json`. Returns the metadata of the created backup.
///
/// The source is only read, never modified or deleted. See the module docs for
/// the exact on-disk layout. Errors leave no incomplete backup directory.
pub fn backup_bookmarks(source: &Path, backup_root: &Path) -> io::Result<BackupInfo> {
    let metadata = fs::metadata(source)
        .map_err(|err| io_context(err, format!("无法读取书签文件 {}", source.display())))?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("书签源不是普通文件：{}", source.display()),
        ));
    }
    // Read once; these exact bytes are written to the snapshot (no encoding or
    // newline conversion is applied).
    let bytes = fs::read(source)
        .map_err(|err| io_context(err, format!("无法读取书签文件 {}", source.display())))?;

    backup_bytes(source, backup_root, &bytes, sha256_hex(&bytes))
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Snapshot exactly the version validated by the caller.
pub(crate) fn backup_bytes(
    source: &Path,
    backup_root: &Path,
    bytes: &[u8],
    sha256: String,
) -> io::Result<BackupInfo> {
    fs::create_dir_all(backup_root)
        .map_err(|err| io_context(err, format!("无法创建备份目录 {}", backup_root.display())))?;

    let snapshot_file = snapshot_file_name(source);
    let now = UtcDateTime::from_unix_millis(next_backup_millis());
    let created_at = now.iso8601();
    let timestamp_part = now.compact();
    let source_path = source.to_string_lossy().into_owned();
    let byte_len = bytes.len() as u64;

    let mut last_collision: Option<io::Error> = None;
    for _ in 0..8 {
        let id = format!("{timestamp_part}-{}", short_random_suffix());
        let backup_dir = backup_root.join(&id);
        match fs::create_dir(&backup_dir) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                last_collision = Some(err);
                continue;
            }
            Err(err) => {
                return Err(io_context(
                    err,
                    format!("无法创建备份目录 {}", backup_dir.display()),
                ));
            }
        }

        let snapshot_path = backup_dir.join(&snapshot_file);
        let manifest_path = backup_dir.join(MANIFEST_FILE_NAME);
        let manifest = BackupManifest {
            schema: MANIFEST_SCHEMA,
            id: id.clone(),
            created_at: created_at.clone(),
            source_path,
            snapshot_file,
            byte_len,
            sha256,
        };
        let manifest_bytes = match serde_json::to_vec_pretty(&manifest) {
            Ok(bytes) => bytes,
            Err(err) => {
                let cleanup = match fs::remove_dir_all(&backup_dir) {
                    Ok(()) => String::new(),
                    Err(cleanup_err) => format!("；清理备份目录失败：{cleanup_err}"),
                };
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("无法序列化备份清单：{err}{cleanup}"),
                ));
            }
        };

        let write_result: io::Result<()> = (|| {
            write_new_synced(&snapshot_path, bytes)?;
            // Manifest appears atomically: a crash cannot leave half a JSON
            // file that would make the backup look valid.
            atomic_write(&manifest_path, &manifest_bytes)?;
            Ok(())
        })();

        match write_result {
            Ok(()) => {
                sync_dir_best_effort(&backup_dir);
                return Ok(BackupInfo {
                    id,
                    source_path: source.to_path_buf(),
                    backup_path: snapshot_path,
                    manifest_path,
                    created_at,
                    byte_len,
                });
            }
            Err(err) => {
                // Do not leave a partial backup that list_backups or the UI
                // could mistake for restorable data.
                let cleanup = match fs::remove_dir_all(&backup_dir) {
                    Ok(()) => String::new(),
                    Err(cleanup_err) => format!("；清理备份目录失败：{cleanup_err}"),
                };
                return Err(io_context(
                    err,
                    format!("写入备份失败 {}{cleanup}", backup_dir.display()),
                ));
            }
        }
    }

    Err(last_collision.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("无法在 {} 下生成唯一备份目录", backup_root.display()),
        )
    }))
}

/// List backups under `backup_root`, newest first.
///
/// Only immediate subdirectories with a valid `manifest.json` (schema 1) and
/// an existing snapshot file are returned; unrelated/corrupt directories are
/// skipped. A missing `backup_root` yields an empty list.
pub fn list_backups(backup_root: &Path) -> io::Result<Vec<BackupInfo>> {
    let entries = match fs::read_dir(backup_root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(io_context(
                err,
                format!("无法读取备份目录 {}", backup_root.display()),
            ));
        }
    };

    let mut backups = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let backup_dir = entry.path();
        if !backup_dir.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if id.starts_with('.') {
            continue;
        }
        if let Some(info) = read_backup(&backup_dir, &id) {
            backups.push(info);
        }
    }

    backups.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(backups)
}

fn read_backup(backup_dir: &Path, id: &str) -> Option<BackupInfo> {
    let manifest_path = backup_dir.join(MANIFEST_FILE_NAME);
    let manifest_bytes = fs::read(&manifest_path).ok()?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_bytes).ok()?;
    if manifest.schema != MANIFEST_SCHEMA {
        return None;
    }
    if !is_safe_file_name(&manifest.snapshot_file)
        || manifest
            .snapshot_file
            .eq_ignore_ascii_case(MANIFEST_FILE_NAME)
    {
        return None;
    }
    let backup_path = backup_dir.join(&manifest.snapshot_file);
    if !backup_path.is_file() {
        return None;
    }
    Some(BackupInfo {
        id: id.to_string(),
        source_path: PathBuf::from(manifest.source_path),
        backup_path,
        manifest_path,
        created_at: manifest.created_at,
        byte_len: manifest.byte_len,
    })
}

/// Re-read the manifest at restore time so a stale listing cannot bypass validation.
pub(crate) fn verified_snapshot(info: &BackupInfo) -> io::Result<Vec<u8>> {
    let manifest: BackupManifest = serde_json::from_slice(&fs::read(&info.manifest_path)?)?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "备份清单与快照不一致");
    if manifest.schema != MANIFEST_SCHEMA
        || manifest.id != info.id
        || Path::new(&manifest.source_path) != info.source_path
        || !is_safe_file_name(&manifest.snapshot_file)
        || info.manifest_path.with_file_name(&manifest.snapshot_file) != info.backup_path
        || manifest.byte_len != info.byte_len
    {
        return Err(invalid());
    }
    let bytes = fs::read(&info.backup_path)?;
    if bytes.len() as u64 != manifest.byte_len || sha256_hex(&bytes) != manifest.sha256 {
        return Err(invalid());
    }
    Ok(bytes)
}

/// Snapshot filename inside the backup directory: preserve the source's
/// basename (normally `Bookmarks`) unless it collides with `manifest.json` or
/// is not a plain file name.
fn snapshot_file_name(source: &Path) -> String {
    match source.file_name().and_then(|name| name.to_str()) {
        Some(name) if is_safe_file_name(name) && !name.eq_ignore_ascii_case(MANIFEST_FILE_NAME) => {
            name.to_string()
        }
        _ => FALLBACK_SNAPSHOT_FILE_NAME.to_string(),
    }
}

/// A single, plain file name (no path separators, no `.`/`..`).
fn is_safe_file_name(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.contains('/') || name.contains('\\') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

// ---------------------------------------------------------------------------
// Atomic write
// ---------------------------------------------------------------------------

/// Atomically replace `path` with `bytes`.
///
/// Writes a unique temp file in the same directory, fsyncs it, then renames it
/// over `path` (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on Windows, so
/// an existing destination file is replaced atomically). On failure the
/// original destination is untouched and the temp file is removed. The parent
/// directory must already exist.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write_checked(path, bytes, || Ok(()))
}

pub(crate) fn atomic_write_checked(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("写入目标缺少文件名：{}", path.display()),
        ));
    }
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };

    let temp_path = parent.join(format!(
        "{TEMP_FILE_PREFIX}{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));

    let result: io::Result<()> = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|err| {
                io_context(
                    err,
                    format!("无法在目标目录创建临时文件 {}", temp_path.display()),
                )
            })?;
        file.write_all(bytes)
            .map_err(|err| io_context(err, format!("写入临时文件失败 {}", temp_path.display())))?;
        file.sync_all()
            .map_err(|err| io_context(err, format!("同步临时文件失败 {}", temp_path.display())))?;

        #[cfg(unix)]
        {
            // Keep the original file mode (e.g. 0600 vs 0644); a new file keeps
            // the process default. Windows has no comparable permission bits.
            if let Ok(meta) = fs::metadata(path) {
                if meta.is_file() {
                    fs::set_permissions(&temp_path, meta.permissions()).map_err(|err| {
                        io_context(err, format!("无法保留目标文件权限 {}", path.display()))
                    })?;
                }
            }
        }

        // Close the handle before renaming/replacing (required on Windows).
        drop(file);

        before_replace()?;
        fs::rename(&temp_path, path)
            .map_err(|err| io_context(err, format!("无法用临时文件替换目标 {}", path.display())))?;
        Ok(())
    })();

    if let Err(err) = result {
        if let Err(cleanup_err) = fs::remove_file(&temp_path) {
            return Err(io_context(
                err,
                format!(
                    "写入失败后无法清理临时文件 {}：{cleanup_err}",
                    temp_path.display()
                ),
            ));
        }
        return Err(err);
    }

    // Best-effort durability of the rename itself (directory entry).
    sync_dir_best_effort(parent);
    Ok(())
}

/// Create a brand-new file, write all bytes and fsync it. Used for the backup
/// snapshot inside its fresh backup directory.
fn write_new_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| io_context(err, format!("无法创建备份文件 {}", path.display())))?;
    file.write_all(bytes)
        .map_err(|err| io_context(err, format!("写入备份文件失败 {}", path.display())))?;
    file.sync_all()
        .map_err(|err| io_context(err, format!("同步备份文件失败 {}", path.display())))?;
    Ok(())
}

/// Best-effort fsync of a directory after a rename/create. Not supported on
/// Windows (opening a directory handle this way fails), and a failure here
/// must not turn an already-completed write into an error.
fn sync_dir_best_effort(dir: &Path) {
    #[cfg(unix)]
    {
        if let Ok(handle) = fs::File::open(dir) {
            let _ = handle.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

fn io_context(err: io::Error, context: impl std::fmt::Display) -> io::Error {
    io::Error::new(err.kind(), format!("{context}：{err}"))
}

// ---------------------------------------------------------------------------
// Timestamps (std-only UTC formatting)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UtcDateTime {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millis: u32,
}

impl UtcDateTime {
    fn from_unix_millis(millis: u64) -> Self {
        let total_seconds = millis / 1_000;
        let millis = (millis % 1_000) as u32;
        let days = (total_seconds / 86_400) as i64;
        let seconds_of_day = total_seconds % 86_400;
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (seconds_of_day / 3_600) as u32,
            minute: ((seconds_of_day % 3_600) / 60) as u32,
            second: (seconds_of_day % 60) as u32,
            millis,
        }
    }

    /// `2026-12-25T10:44:16.789Z`
    fn iso8601(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.millis
        )
    }

    /// `20261225-104416-789` (sortable, filename-safe)
    fn compact(&self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.millis
        )
    }
}

/// Convert days since 1970-01-01 to a proleptic Gregorian (year, month, day).
/// Howard Hinnant's `civil_from_days` algorithm; no external time crate.
#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "Howard Hinnant's civil_from_days bounds doe to 0..=146095, month to 1..=12 and day to 1..=31 before the numeric casts."
)]
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

fn now_unix_millis() -> u64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Timestamp source for new backups. Strictly increasing within this process:
/// two backups started in the same millisecond (or after a backwards clock
/// adjustment) still get ordered timestamps, so `list_backups` is deterministic.
fn next_backup_millis() -> u64 {
    static LAST_BACKUP_MILLIS: OnceLock<Mutex<u64>> = OnceLock::new();
    let now = now_unix_millis();
    let mutex = LAST_BACKUP_MILLIS.get_or_init(|| Mutex::new(0));
    let mut last = mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let next = if now <= *last {
        last.saturating_add(1)
    } else {
        now
    };
    *last = next;
    next
}

fn short_random_suffix() -> String {
    let full = uuid::Uuid::new_v4().simple().to_string();
    full[..8].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamp_conversion_matches_known_dates() {
        let cases = [
            (0u64, "1970-01-01T00:00:00.000Z", "19700101-000000-000"),
            (
                1_735_123_456_789,
                "2024-12-25T10:44:16.789Z",
                "20241225-104416-789",
            ),
            (
                1_709_164_800_000,
                "2024-02-29T00:00:00.000Z",
                "20240229-000000-000",
            ),
            (
                951_782_400_000,
                "2000-02-29T00:00:00.000Z",
                "20000229-000000-000",
            ),
            (
                1_735_689_599_999,
                "2024-12-31T23:59:59.999Z",
                "20241231-235959-999",
            ),
            (
                4_102_444_800_000,
                "2100-01-01T00:00:00.000Z",
                "21000101-000000-000",
            ),
        ];
        for (millis, iso, compact) in cases {
            let ts = UtcDateTime::from_unix_millis(millis);
            assert_eq!(ts.iso8601(), iso);
            assert_eq!(ts.compact(), compact);
        }
    }

    #[test]
    fn snapshot_file_names_are_plain_file_names() {
        assert_eq!(
            snapshot_file_name(Path::new("/x/Default/Bookmarks")),
            "Bookmarks"
        );
        assert_eq!(
            snapshot_file_name(Path::new("/x/Default/manifest.json")),
            "Bookmarks"
        );
        assert_eq!(
            snapshot_file_name(Path::new("/x/Default/my bookmarks.backup")),
            "my bookmarks.backup"
        );
        assert!(!is_safe_file_name("../evil"));
        assert!(!is_safe_file_name("a/b"));
        assert!(!is_safe_file_name("a\\b"));
        assert!(!is_safe_file_name(""));
        assert!(!is_safe_file_name(".."));
        assert!(is_safe_file_name("Bookmarks"));
    }
}
