//! Strict, lossless Chromium `Bookmarks` JSON codec and checksum.
//!
//! # What this module guarantees
//!
//! * **Lossless round trip.** Every known Chromium/Edge field round-trips, and
//!   every unknown field is kept verbatim in the model's `extra` maps:
//!   top-level keys (`BookmarksFile::extra`), unknown keys inside `roots`
//!   (`BookmarkRoots::extra`), and unknown/Edge node fields such as `source`,
//!   `show_icon`, `visit_count`, `meta_info` or future additions
//!   (`BookmarkNode::extra`). Unknown values are arbitrary JSON and are never
//!   inspected. (JSON object key order and number spelling are not preserved:
//!   `serde_json::Map` is a sorted `BTreeMap`; values are preserved.)
//! * **Checksum recomputation.** [`BookmarksFile::encode_pretty`] always writes
//!   freshly computed checksums; stored checksums on the in-memory model are
//!   treated as diagnostics and are never copied into output. `checksum_sha256`
//!   is written **if and only if** the model carries `Some(_)` (i.e. the
//!   original file had that field).
//! * **Strict read.** [`BookmarksFile::from_json_str`] rejects unknown versions,
//!   missing roots, malformed node shapes, duplicate/invalid ids or GUIDs, and
//!   mismatching or malformed stored checksums. A rejected file is never
//!   repaired or rewritten; the caller can show it read-only.
//!
//! # Chromium checksum algorithm
//!
//! Both MD5 and SHA-256 are fed the **same** byte sequence (this is what
//! Chromium's `BookmarkCodec` does; the upstream golden fixture in
//! `tests/codec.rs` pins both digests):
//!
//! 1. Walk roots in the fixed order `bookmark_bar`, `other`, `synced`, each in
//!    pre-order (a folder is hashed before its children; children in order).
//!    Edge additionally checksums its `workspaces_v2` root after those three.
//! 2. For each node append, in order:
//!    * the node id as its canonical decimal ASCII string (`"42"` -> `b"42"`),
//!    * the node name encoded as UTF-16 **little-endian** (no BOM, no length
//!      prefix; astral characters become their surrogate pair, 4 bytes),
//!    * the ASCII bytes `url` or `folder`,
//!    * for URL nodes only: the URL string's UTF-8 bytes.
//! 3. Hex-encode the digests in lowercase.
//!
//! Root wrapper fields (root names are included as node names), dates, GUIDs,
//! `meta_info`, `source`, `show_icon`, `visit_count`, `sync_metadata`, unknown
//! fields and the checksums themselves are **not** part of the checksum.
//! Edge's `workspaces_v2` root is the exception: Edge includes that root's
//! `id`, `name`, `type`, URL/children in its stored checksum (an Edge `Bookmarks`
//! file with a non-empty workspaces root otherwise looks corrupted). Other
//! unknown roots stay opaque and do not affect the checksum. `sync_metadata` is
//! treated as an opaque persisted string (Chromium stores it Base64-encoded
//! inside the JSON string); it is preserved, not decoded or re-encoded.
//!
//! # Strictness rules
//!
//! * Top level must be a JSON object; `version` must be the integer `1`.
//! * `roots` must be an object with `bookmark_bar`, `other` and `synced`. Extra
//!   keys inside `roots` are preserved.
//! * `checksum` is required: exactly 32 lowercase hex characters, and it must
//!   match the tree. If `checksum_sha256` is present it must be exactly 64
//!   lowercase hex characters and must match too; if absent it stays absent.
//! * Every node (roots included) needs `id`, `guid`, `name`, `type`; folders
//!   need a `children` array and no `url`; URL nodes need a non-empty `url`
//!   accepted by the WHATWG URL parser and no `children`. The stored URL string
//!   is preserved verbatim and never canonicalized.
//! * `id` must be a JSON **string** containing a canonical positive decimal
//!   integer (`1` ..= [`MAX_NODE_ID`]); JSON numbers, `"0"`, signs, whitespace
//!   and leading zeros are rejected. This keeps the checksum input identical to
//!   what Chromium would re-encode (`base::NumberToString(node->id())`).
//!   Chromium writes ids as strings, so strict string-only parsing is safe.
//!   Ids are unique across all nodes of all roots.
//! * `guid` must be a canonical hyphenated UUID (`8-4-4-4-12`, case-insensitive,
//!   any UUID version), preserved verbatim, and unique across all nodes
//!   (compared case-insensitively, as Chromium does). Missing GUIDs are
//!   rejected (Chromium would silently reassign them).
//! * `name` must be a string (may be empty). Date fields (`date_added`,
//!   `date_modified`, `date_last_used`) are optional strings preserved
//!   verbatim; their numeric contents are not interpreted. Missing dates stay
//!   missing on encode.
//! * `extra` maps must not contain a known/reserved field name (that would be
//!   ambiguous or corrupt output); `validate`/`encode_pretty` reject this.
//!
//! # Encoding
//!
//! [`BookmarksFile::encode_pretty`] validates the in-memory tree first, then
//! emits pretty-printed UTF-8 JSON (2-space indent, no BOM, no trailing
//! newline), with Chromium field names and sorted keys. It uses the model's
//! `checksum`/`checksum_sha256` only to decide *whether* to write SHA-256; the
//! values written are always recomputed. The output is accepted by
//! [`BookmarksFile::from_json_str`] (the service's read-back self-check).
//!
//! # Limits / non-goals
//!
//! * JSON object duplicate keys are resolved by `serde_json` (last value wins)
//!   and are not reported separately.
//! * Unknown values are preserved semantically; object key order and number
//!   spelling are normalized by the JSON round trip.
//! * URL nodes are checked for WHATWG parseability but are not canonicalized:
//!   the stored string is hashed and written verbatim, exactly as Chromium's
//!   encoder hashes `possibly_invalid_spec()`. URLs written by Chromium and by
//!   `ops::normalize_http_url` are already canonical.
//! * `serde_json`'s default nesting limit (128) applies to the document.

use std::collections::HashMap;
use std::fmt;

use md5::Md5;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::model::{BookmarkNode, BookmarkRoots, BookmarksFile, NodeKind};

/// Largest node id accepted by the strict reader.
///
/// Current Chromium treats ids above `i64::MAX / 2` as needing reassignment
/// (`kMaxValidNodeId`), so a file containing one is not clean and MarkBay
/// refuses it instead of silently changing ids/checksums.
pub const MAX_NODE_ID: u64 = (i64::MAX as u64) / 2;

/// Lowercase hex digests of the current tree, as Chromium computes them.
///
/// Both digests cover the same byte sequence; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checksums {
    /// MD5, lowercase hex (32 characters).
    pub md5: String,
    /// SHA-256, lowercase hex (64 characters).
    pub sha256: String,
}

/// Which of the two stored checksums an error refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChecksumAlgorithm {
    Md5,
    Sha256,
}

impl ChecksumAlgorithm {
    /// Human-readable name used in messages: `MD5` or `SHA-256`.
    pub fn label(self) -> &'static str {
        match self {
            ChecksumAlgorithm::Md5 => "MD5",
            ChecksumAlgorithm::Sha256 => "SHA-256",
        }
    }
}

impl fmt::Display for ChecksumAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Typed codec error with a message suitable for showing in the UI.
///
/// Structural errors carry a JSON-path-like location (`$.roots.bookmark_bar.children[2]`)
/// and a field name where applicable. Paths are diagnostic only; downstream
/// code should not parse them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    /// The text is not valid UTF-8 JSON, starts with a BOM, or is not a JSON
    /// object at the top level.
    #[error("invalid Bookmarks JSON: {0}")]
    InvalidJson(String),

    /// The file is recognisably not a plaintext Chromium `Bookmarks` document
    /// (for example an encrypted/account payload).
    #[error("unsupported Bookmarks file: {0}")]
    Unsupported(String),

    /// `version` is an integer other than 1. Unknown versions are read-only.
    #[error("unsupported Bookmarks version {found}; expected version 1")]
    UnsupportedVersion { found: String },

    /// A required field is absent at `path`.
    #[error("missing required field `{field}` at {path}")]
    MissingField { path: String, field: &'static str },

    /// A known field has the wrong JSON type or an unacceptable value.
    #[error("invalid `{field}` at {path}: {detail}")]
    InvalidField {
        path: String,
        field: &'static str,
        detail: String,
    },

    /// One of `bookmark_bar`, `other`, `synced` is absent from `roots`.
    #[error("missing required bookmark root `{root}` in $.roots")]
    MissingRoot { root: &'static str },

    /// A node id is not a canonical positive decimal string in range.
    #[error("invalid bookmark id at {path}: {detail}")]
    InvalidId { path: String, detail: String },

    /// A node GUID is missing or is not a canonical hyphenated UUID.
    #[error("invalid bookmark guid at {path}: {detail}")]
    InvalidGuid { path: String, detail: String },

    /// The same id is used by two nodes.
    #[error("duplicate bookmark id {id} at {path}; first used at {first}")]
    DuplicateId {
        id: String,
        path: String,
        first: String,
    },

    /// The same GUID (case-insensitive) is used by two nodes.
    #[error("duplicate bookmark guid {guid} at {path}; first used at {first}")]
    DuplicateGuid {
        guid: String,
        path: String,
        first: String,
    },

    /// Node structure/type inconsistency or invalid URL; `detail` explains.
    #[error("invalid bookmark node at {path}: {detail}")]
    InvalidNode { path: String, detail: String },

    /// A reserved Chromium field name was found in an `extra` map.
    #[error("reserved field `{key}` must not be stored in `extra` at {path}")]
    ReservedExtra { path: String, key: String },

    /// A stored checksum is malformed (wrong length, uppercase, non-hex, ...).
    #[error("malformed {algorithm} checksum: {detail}")]
    InvalidChecksum {
        algorithm: ChecksumAlgorithm,
        detail: String,
    },

    /// The stored digest does not match the current tree.
    #[error(
        "stored {algorithm} checksum mismatch: file has {stored}, computed {computed}; \
         the file is corrupted or was modified outside MarkBay"
    )]
    ChecksumMismatch {
        algorithm: ChecksumAlgorithm,
        stored: String,
        computed: String,
    },

    /// Serialization failed while encoding (should not happen for `Value`).
    #[error("could not encode Bookmarks JSON: {0}")]
    Encode(String),
}

/// All fields that the codec maps explicitly. Anything else on a node lives in
/// `BookmarkNode::extra`.
const NODE_FIELDS: [&str; 9] = [
    "children",
    "date_added",
    "date_last_used",
    "date_modified",
    "guid",
    "id",
    "name",
    "type",
    "url",
];

/// Fields mapped to `BookmarkRoots`; anything else inside `roots` lives in
/// `BookmarkRoots::extra`.
const ROOT_FIELDS: [&str; 3] = ["bookmark_bar", "other", "synced"];

/// Microsoft Edge's fourth permanent bookmark root. Edge's checksum includes
/// it; Chromium only hashes the three roots in [`ROOT_FIELDS`].
const EDGE_WORKSPACES_ROOT: &str = "workspaces_v2";

/// Fields mapped to `BookmarksFile`; anything else at the top level lives in
/// `BookmarksFile::extra`.
const TOP_LEVEL_FIELDS: [&str; 5] = [
    "checksum",
    "checksum_sha256",
    "roots",
    "sync_metadata",
    "version",
];

impl BookmarksFile {
    /// Strict read: parse `input`, validate structure, verify stored checksums
    /// and preserve unknown fields.
    ///
    /// The stored `checksum` (MD5) is always required and checked. If the file
    /// has `checksum_sha256`, it is required to be well-formed and is checked
    /// as well. Both digests are computed from the parsed tree, so whitespace,
    /// key order and pretty-printing do not matter.
    ///
    /// Returns a [`CodecError`] (never panics, never repairs) on any problem.
    pub fn from_json_str(input: &str) -> Result<Self, CodecError> {
        if input.starts_with('\u{feff}') {
            return Err(CodecError::InvalidJson(
                "input starts with a UTF-8 byte-order mark (BOM); expected plain UTF-8 JSON without BOM"
                    .to_string(),
            ));
        }

        let value: Value =
            serde_json::from_str(input).map_err(|err| CodecError::InvalidJson(err.to_string()))?;
        let object = match value {
            Value::Object(object) => object,
            other => {
                return Err(CodecError::InvalidJson(format!(
                    "expected a JSON object at the top level, got {}",
                    json_type(&other)
                )));
            }
        };

        if let Some(marker) = encryption_marker(&object) {
            return Err(CodecError::Unsupported(format!(
                "file looks encrypted (`{marker}` is set); MarkBay only reads plaintext Chromium Bookmarks JSON"
            )));
        }

        let version = match object.get("version") {
            None => {
                return Err(CodecError::MissingField {
                    path: "$".to_string(),
                    field: "version",
                });
            }
            Some(Value::Number(number)) => match number.as_i64() {
                Some(version) => version,
                None => {
                    return Err(CodecError::InvalidField {
                        path: "$".to_string(),
                        field: "version",
                        detail: format!("expected the integer 1, got number {number}"),
                    });
                }
            },
            Some(other) => {
                return Err(CodecError::InvalidField {
                    path: "$".to_string(),
                    field: "version",
                    detail: format!("expected the integer 1, got {}", json_type(other)),
                });
            }
        };
        if version != 1 {
            return Err(CodecError::UnsupportedVersion {
                found: version.to_string(),
            });
        }

        let roots_value = match object.get("roots") {
            None => {
                return Err(CodecError::MissingField {
                    path: "$".to_string(),
                    field: "roots",
                });
            }
            Some(Value::Object(roots)) => roots,
            Some(other) => {
                return Err(CodecError::InvalidField {
                    path: "$".to_string(),
                    field: "roots",
                    detail: format!("expected object, got {}", json_type(other)),
                });
            }
        };

        let bookmark_bar = parse_root(roots_value, "bookmark_bar")?;
        let other = parse_root(roots_value, "other")?;
        let synced = parse_root(roots_value, "synced")?;

        let mut roots_extra = Map::new();
        for (key, value) in roots_value {
            if !ROOT_FIELDS.contains(&key.as_str()) {
                roots_extra.insert(key.clone(), value.clone());
            }
        }

        let checksum = match object.get("checksum") {
            None => {
                return Err(CodecError::MissingField {
                    path: "$".to_string(),
                    field: "checksum",
                });
            }
            Some(Value::String(value)) => value.clone(),
            Some(other) => {
                return Err(CodecError::InvalidField {
                    path: "$".to_string(),
                    field: "checksum",
                    detail: format!("expected string, got {}", json_type(other)),
                });
            }
        };

        // `checksum_sha256` is optional. Its *presence* is preserved: absent
        // stays absent, present is verified and re-emitted on encode.
        let checksum_sha256 = match object.get("checksum_sha256") {
            None => None,
            Some(Value::String(value)) => Some(value.clone()),
            Some(other) => {
                return Err(CodecError::InvalidField {
                    path: "$".to_string(),
                    field: "checksum_sha256",
                    detail: format!("expected string, got {}", json_type(other)),
                });
            }
        };

        // Chromium persists sync metadata as an opaque Base64 string inside this
        // JSON string. Keep it verbatim (do not decode/re-encode).
        let sync_metadata = match object.get("sync_metadata") {
            None => None,
            Some(Value::String(value)) => Some(value.clone()),
            Some(other) => {
                return Err(CodecError::InvalidField {
                    path: "$".to_string(),
                    field: "sync_metadata",
                    detail: format!("expected string, got {}", json_type(other)),
                });
            }
        };

        let mut extra = Map::new();
        for (key, value) in &object {
            if !TOP_LEVEL_FIELDS.contains(&key.as_str()) {
                extra.insert(key.clone(), value.clone());
            }
        }

        let file = BookmarksFile {
            version,
            roots: BookmarkRoots {
                bookmark_bar,
                other,
                synced,
                extra: roots_extra,
            },
            checksum,
            checksum_sha256,
            sync_metadata,
            extra,
        };

        // Validate structure first, then verify the stored checksums.
        file.verify_checksums()?;
        Ok(file)
    }

    /// Encode pretty UTF-8 JSON (2-space indent, no BOM, no trailing newline),
    /// recomputing both digests and writing `checksum_sha256` iff this model has
    /// `checksum_sha256: Some(_)`.
    ///
    /// The model is validated first (same rules as the strict reader), so
    /// output is always accepted by [`BookmarksFile::from_json_str`]. Stored
    /// checksum values are ignored; unknown fields, `sync_metadata`, dates and
    /// empty roots are preserved.
    pub fn encode_pretty(&self) -> Result<String, CodecError> {
        self.validate()?;
        let checksums = self.computed_checksums();

        let mut root = Map::new();

        // Unknown top-level fields first; known fields below always win if a
        // caller somehow bypassed validation.
        for (key, value) in &self.extra {
            root.insert(key.clone(), value.clone());
        }
        root.insert("version".to_string(), Value::from(self.version));
        root.insert("roots".to_string(), encode_roots(&self.roots));
        root.insert("checksum".to_string(), Value::String(checksums.md5));
        if self.checksum_sha256.is_some() {
            root.insert(
                "checksum_sha256".to_string(),
                Value::String(checksums.sha256),
            );
        }
        if let Some(sync_metadata) = &self.sync_metadata {
            root.insert(
                "sync_metadata".to_string(),
                Value::String(sync_metadata.clone()),
            );
        }

        serde_json::to_string_pretty(&Value::Object(root))
            .map_err(|err| CodecError::Encode(err.to_string()))
    }

    /// Compute both checksums for the current in-memory tree.
    ///
    /// This is a pure function of the three roots in Chromium's order, plus
    /// Edge's `workspaces_v2` root when present. It does not look at stored
    /// checksums and does not validate the model (use
    /// [`BookmarksFile::validate`] or [`BookmarksFile::encode_pretty`] before
    /// writing); a URL node without a URL hashes as if its URL were empty, and
    /// children of a URL node are ignored, mirroring Chromium's encoder.
    pub fn computed_checksums(&self) -> Checksums {
        let mut md5 = Md5::new();
        let mut sha256 = Sha256::new();
        for root in self.roots_in_order() {
            update_checksum(&mut md5, root);
            update_checksum(&mut sha256, root);
        }
        if let Some(workspaces) = self.roots.extra.get(EDGE_WORKSPACES_ROOT) {
            update_checksum_json(&mut md5, workspaces);
            update_checksum_json(&mut sha256, workspaces);
        }
        Checksums {
            md5: hex::encode(md5.finalize()),
            sha256: hex::encode(sha256.finalize()),
        }
    }

    /// Validate the in-memory tree without checking the stored checksum values.
    ///
    /// Checks: `version == 1`; no reserved keys in `extra`; all three roots are
    /// folders; every id is canonical decimal in range and unique; every GUID is
    /// a canonical hyphenated UUID and unique case-insensitively; folders have no
    /// URL; URL nodes have a non-empty absolute URL and no children.
    pub fn validate(&self) -> Result<(), CodecError> {
        if self.version != 1 {
            return Err(CodecError::UnsupportedVersion {
                found: self.version.to_string(),
            });
        }
        check_reserved_extra("$", &self.extra, &TOP_LEVEL_FIELDS)?;
        check_reserved_extra("$.roots", &self.roots.extra, &ROOT_FIELDS)?;

        let mut seen_ids: HashMap<String, String> = HashMap::new();
        let mut seen_guids: HashMap<Uuid, String> = HashMap::new();

        for (name, root) in [
            ("bookmark_bar", &self.roots.bookmark_bar),
            ("other", &self.roots.other),
            ("synced", &self.roots.synced),
        ] {
            let path = format!("$.roots.{name}");
            if root.kind != NodeKind::Folder {
                return Err(CodecError::InvalidNode {
                    path,
                    detail: format!("bookmark root `{name}` must be a folder"),
                });
            }
            validate_node(root, &path, &mut seen_ids, &mut seen_guids)?;
        }
        Ok(())
    }

    /// Validate the tree and verify the stored checksum fields against it.
    ///
    /// Requires a well-formed 32-char lowercase hex `checksum` that matches;
    /// if `checksum_sha256` is `Some`, requires a well-formed 64-char lowercase
    /// hex digest that matches too. Call this after loading or before trusting
    /// a hand-built model's stored checksum. [`BookmarksFile::from_json_str`]
    /// always performs this check.
    pub fn verify_checksums(&self) -> Result<(), CodecError> {
        self.validate()?;
        let computed = self.computed_checksums();

        validate_checksum_hex(&self.checksum, 32).map_err(|detail| {
            CodecError::InvalidChecksum {
                algorithm: ChecksumAlgorithm::Md5,
                detail: format!("`checksum` {detail}"),
            }
        })?;
        if self.checksum != computed.md5 {
            return Err(CodecError::ChecksumMismatch {
                algorithm: ChecksumAlgorithm::Md5,
                stored: self.checksum.clone(),
                computed: computed.md5,
            });
        }

        if let Some(stored) = &self.checksum_sha256 {
            validate_checksum_hex(stored, 64).map_err(|detail| CodecError::InvalidChecksum {
                algorithm: ChecksumAlgorithm::Sha256,
                detail: format!("`checksum_sha256` {detail}"),
            })?;
            if *stored != computed.sha256 {
                return Err(CodecError::ChecksumMismatch {
                    algorithm: ChecksumAlgorithm::Sha256,
                    stored: stored.clone(),
                    computed: computed.sha256,
                });
            }
        }
        Ok(())
    }

    /// Recompute and store the checksum fields on this model for the current
    /// tree.
    ///
    /// `checksum` is always updated. `checksum_sha256` is updated **only when it
    /// was already `Some`**; this helper does not turn the optional field on.
    /// Returns the freshly computed digests. The structure is not validated.
    ///
    /// `encode_pretty` does not need this (it recomputes anyway); use it when
    /// you want the in-memory model's diagnostics to stay in sync after edits.
    pub fn refresh_checksums(&mut self) -> Checksums {
        let checksums = self.computed_checksums();
        self.checksum.clone_from(&checksums.md5);
        if self.checksum_sha256.is_some() {
            self.checksum_sha256 = Some(checksums.sha256.clone());
        }
        checksums
    }
}

/// Feed one node (pre-order) into a digest. `D` is `Md5` or `Sha256`; the exact
/// same bytes are passed to both.
fn update_checksum<D: Digest>(hasher: &mut D, node: &BookmarkNode) {
    // id: canonical decimal ASCII. The strict reader rejects any non-canonical
    // id, so the stored string is exactly what Chromium's NumberToString yields.
    hasher.update(node.id.as_bytes());

    // name: UTF-16 little-endian, without BOM or length prefix. Rust `encode_utf16`
    // yields the same code units as Chromium's UTF-16 `std::u16string`; astral
    // characters become a surrogate pair (4 bytes).
    for unit in node.name.encode_utf16() {
        hasher.update(unit.to_le_bytes());
    }

    match node.kind {
        NodeKind::Url => {
            hasher.update(b"url");
            // Stored URL string bytes, exactly as persisted (UTF-8 for valid JSON).
            hasher.update(node.url.as_deref().unwrap_or("").as_bytes());
        }
        NodeKind::Folder => {
            hasher.update(b"folder");
            for child in &node.children {
                update_checksum(hasher, child);
            }
        }
    }
}

/// Hash Edge's opaque `workspaces_v2` root using the same byte sequence as a
/// parsed [`BookmarkNode`]. The root stays a raw JSON value in the model so its
/// Edge-specific fields survive untouched, but Edge checksums its `id`, UTF-16
/// `name`, `type`, URL and folder children just like the three core roots.
/// Missing or malformed fields hash what is present; the resulting checksum
/// will then differ from the stored one and validation still fails closed.
fn update_checksum_json<D: Digest>(hasher: &mut D, value: &Value) {
    let Some(node) = value.as_object() else {
        return;
    };
    if let Some(id) = node.get("id").and_then(Value::as_str) {
        hasher.update(id.as_bytes());
    }
    if let Some(name) = node.get("name").and_then(Value::as_str) {
        for unit in name.encode_utf16() {
            hasher.update(unit.to_le_bytes());
        }
    }
    match node.get("type").and_then(Value::as_str) {
        Some("url") => {
            hasher.update(b"url");
            if let Some(url) = node.get("url").and_then(Value::as_str) {
                hasher.update(url.as_bytes());
            }
        }
        Some("folder") => {
            hasher.update(b"folder");
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for child in children {
                    update_checksum_json(hasher, child);
                }
            }
        }
        _ => {}
    }
}

fn encode_roots(roots: &BookmarkRoots) -> Value {
    let mut object = Map::new();
    for (key, value) in &roots.extra {
        object.insert(key.clone(), value.clone());
    }
    object.insert("bookmark_bar".to_string(), encode_node(&roots.bookmark_bar));
    object.insert("other".to_string(), encode_node(&roots.other));
    object.insert("synced".to_string(), encode_node(&roots.synced));
    Value::Object(object)
}

fn encode_node(node: &BookmarkNode) -> Value {
    let mut object = Map::new();
    // Preserve unknowns/Edge extras first; known fields below take precedence
    // (validation rejects collisions, so this is only defensive).
    for (key, value) in &node.extra {
        object.insert(key.clone(), value.clone());
    }
    object.insert("id".to_string(), Value::String(node.id.clone()));
    object.insert("guid".to_string(), Value::String(node.guid.clone()));
    object.insert("name".to_string(), Value::String(node.name.clone()));
    object.insert(
        "type".to_string(),
        Value::String(node.kind.as_str().to_string()),
    );
    if let Some(date_added) = &node.date_added {
        object.insert("date_added".to_string(), Value::String(date_added.clone()));
    }
    if let Some(date_modified) = &node.date_modified {
        object.insert(
            "date_modified".to_string(),
            Value::String(date_modified.clone()),
        );
    }
    if let Some(date_last_used) = &node.date_last_used {
        object.insert(
            "date_last_used".to_string(),
            Value::String(date_last_used.clone()),
        );
    }
    match node.kind {
        NodeKind::Url => {
            object.insert(
                "url".to_string(),
                Value::String(node.url.clone().unwrap_or_default()),
            );
        }
        NodeKind::Folder => {
            let children = node.children.iter().map(encode_node).collect();
            object.insert("children".to_string(), Value::Array(children));
        }
    }
    Value::Object(object)
}

fn parse_root(roots: &Map<String, Value>, name: &'static str) -> Result<BookmarkNode, CodecError> {
    match roots.get(name) {
        None => Err(CodecError::MissingRoot { root: name }),
        Some(Value::Object(object)) => parse_node(object, &format!("$.roots.{name}")),
        Some(other) => Err(CodecError::InvalidField {
            path: "$.roots".to_string(),
            field: name,
            detail: format!("expected object, got {}", json_type(other)),
        }),
    }
}

/// Parse one node. Semantic rules shared with `validate` (id/guid format,
/// duplicates, URL validity) are checked by `BookmarksFile::validate` after the
/// full tree is built; this function checks JSON shape and type/children
/// consistency.
fn parse_node(object: &Map<String, Value>, path: &str) -> Result<BookmarkNode, CodecError> {
    let id = match object.get("id") {
        None => {
            return Err(CodecError::MissingField {
                path: path.to_string(),
                field: "id",
            });
        }
        Some(Value::String(id)) => id.clone(),
        Some(other) => {
            return Err(CodecError::InvalidId {
                path: path.to_string(),
                detail: format!(
                    "expected a decimal string id, got {} (Chromium stores ids as strings)",
                    json_type(other)
                ),
            });
        }
    };

    let guid = match object.get("guid") {
        None => {
            return Err(CodecError::MissingField {
                path: path.to_string(),
                field: "guid",
            });
        }
        Some(Value::String(guid)) => guid.clone(),
        Some(other) => {
            return Err(CodecError::InvalidGuid {
                path: path.to_string(),
                detail: format!("expected a string, got {}", json_type(other)),
            });
        }
    };

    let name = match object.get("name") {
        None => {
            return Err(CodecError::MissingField {
                path: path.to_string(),
                field: "name",
            });
        }
        Some(Value::String(name)) => name.clone(),
        Some(other) => {
            return Err(CodecError::InvalidField {
                path: path.to_string(),
                field: "name",
                detail: format!("expected string, got {}", json_type(other)),
            });
        }
    };

    let kind = match object.get("type") {
        None => {
            return Err(CodecError::MissingField {
                path: path.to_string(),
                field: "type",
            });
        }
        Some(Value::String(kind)) if kind == "url" => NodeKind::Url,
        Some(Value::String(kind)) if kind == "folder" => NodeKind::Folder,
        Some(Value::String(kind)) => {
            return Err(CodecError::InvalidField {
                path: path.to_string(),
                field: "type",
                detail: format!("expected \"url\" or \"folder\", got {kind:?}"),
            });
        }
        Some(other) => {
            return Err(CodecError::InvalidField {
                path: path.to_string(),
                field: "type",
                detail: format!("expected \"url\" or \"folder\", got {}", json_type(other)),
            });
        }
    };

    let url = match object.get("url") {
        None => None,
        Some(Value::String(url)) => Some(url.clone()),
        Some(other) => {
            // On a folder the mere presence of `url` (even null or a number) is
            // the inconsistency, so report the node-shape error first.
            if kind == NodeKind::Folder {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a folder node must not have a `url` field".to_string(),
                });
            }
            return Err(CodecError::InvalidField {
                path: path.to_string(),
                field: "url",
                detail: format!("expected string, got {}", json_type(other)),
            });
        }
    };

    let children_value = object.get("children");
    let mut children = Vec::new();
    match kind {
        NodeKind::Url => {
            if children_value.is_some() {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a url node must not have a `children` field".to_string(),
                });
            }
            if url.is_none() {
                return Err(CodecError::MissingField {
                    path: path.to_string(),
                    field: "url",
                });
            }
        }
        NodeKind::Folder => {
            // Presence matters: `"url": null` is just as inconsistent as a
            // string URL on a folder, and would be dropped by a lossless encode.
            if object.contains_key("url") {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a folder node must not have a `url` field".to_string(),
                });
            }
            let list = match children_value {
                None => {
                    return Err(CodecError::MissingField {
                        path: path.to_string(),
                        field: "children",
                    });
                }
                Some(Value::Array(list)) => list,
                Some(other) => {
                    return Err(CodecError::InvalidField {
                        path: path.to_string(),
                        field: "children",
                        detail: format!("expected array, got {}", json_type(other)),
                    });
                }
            };
            children.reserve(list.len());
            for (index, child) in list.iter().enumerate() {
                let child_path = format!("{path}.children[{index}]");
                match child {
                    Value::Object(child_object) => {
                        children.push(parse_node(child_object, &child_path)?)
                    }
                    other => {
                        return Err(CodecError::InvalidNode {
                            path: child_path,
                            detail: format!("expected a bookmark object, got {}", json_type(other)),
                        });
                    }
                }
            }
        }
    }

    let date_added = read_optional_string(object, "date_added", path)?;
    let date_modified = read_optional_string(object, "date_modified", path)?;
    let date_last_used = read_optional_string(object, "date_last_used", path)?;

    let mut extra = Map::new();
    for (key, value) in object {
        if !NODE_FIELDS.contains(&key.as_str()) {
            extra.insert(key.clone(), value.clone());
        }
    }

    Ok(BookmarkNode {
        id,
        guid,
        name,
        kind,
        url,
        children,
        date_added,
        date_modified,
        date_last_used,
        extra,
    })
}

/// Optional date fields are opaque strings: kept byte-for-byte, never parsed as
/// numbers. `null` or any non-string type is rejected (Chromium only writes
/// decimal strings).
fn read_optional_string(
    object: &Map<String, Value>,
    field: &'static str,
    path: &str,
) -> Result<Option<String>, CodecError> {
    match object.get(field) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(other) => Err(CodecError::InvalidField {
            path: path.to_string(),
            field,
            detail: format!("expected string, got {}", json_type(other)),
        }),
    }
}

fn validate_node(
    node: &BookmarkNode,
    path: &str,
    seen_ids: &mut HashMap<String, String>,
    seen_guids: &mut HashMap<Uuid, String>,
) -> Result<(), CodecError> {
    check_reserved_extra(path, &node.extra, &NODE_FIELDS)?;

    validate_id_string(&node.id, path)?;
    if let Some(first) = seen_ids.get(&node.id) {
        return Err(CodecError::DuplicateId {
            id: node.id.clone(),
            path: path.to_string(),
            first: first.clone(),
        });
    }
    seen_ids.insert(node.id.clone(), path.to_string());

    let Some(uuid) = parse_canonical_uuid(&node.guid) else {
        return Err(CodecError::InvalidGuid {
            path: path.to_string(),
            detail: format!(
                "expected a canonical hyphenated UUID (8-4-4-4-12 hex digits), got {:?}",
                snippet(&node.guid, 80)
            ),
        });
    };
    if let Some(first) = seen_guids.get(&uuid) {
        return Err(CodecError::DuplicateGuid {
            guid: node.guid.clone(),
            path: path.to_string(),
            first: first.clone(),
        });
    }
    seen_guids.insert(uuid, path.to_string());

    match node.kind {
        NodeKind::Url => {
            if !node.children.is_empty() {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a url node must not have children".to_string(),
                });
            }
            let Some(url) = node.url.as_deref() else {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a url node is missing its `url`".to_string(),
                });
            };
            validate_url(url, path)?;
        }
        NodeKind::Folder => {
            if node.url.is_some() {
                return Err(CodecError::InvalidNode {
                    path: path.to_string(),
                    detail: "a folder node must not have a `url`".to_string(),
                });
            }
            for (index, child) in node.children.iter().enumerate() {
                let child_path = format!("{path}.children[{index}]");
                validate_node(child, &child_path, seen_ids, seen_guids)?;
            }
        }
    }
    Ok(())
}

/// Validate an id string: canonical positive decimal, no leading zeros, at most
/// `MAX_NODE_ID`. Returns the numeric value on success.
fn validate_id_string(id: &str, path: &str) -> Result<u64, CodecError> {
    let err = |detail: String| CodecError::InvalidId {
        path: path.to_string(),
        detail,
    };
    if id.is_empty() {
        return Err(err(
            "bookmark id must be a positive decimal integer string, got an empty string"
                .to_string(),
        ));
    }
    if !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(err(format!(
            "bookmark id must contain only ASCII digits 0-9, got {:?}",
            snippet(id, 48)
        )));
    }
    if id.len() > 1 && id.starts_with('0') {
        return Err(err(format!(
            "bookmark id must be canonical decimal without leading zeros, got {:?}",
            snippet(id, 48)
        )));
    }
    let value: u64 = id.parse().map_err(|_| {
        err(format!(
            "bookmark id {:?} does not fit in a 64-bit unsigned integer",
            snippet(id, 48)
        ))
    })?;
    if value == 0 {
        return Err(err("bookmark id must be greater than 0".to_string()));
    }
    if value > MAX_NODE_ID {
        return Err(err(format!(
            "bookmark id {value} exceeds the maximum valid Chromium node id {MAX_NODE_ID}"
        )));
    }
    Ok(value)
}

/// Parse a canonical hyphenated UUID, case-insensitively. Rejects simple,
/// braced, URN and otherwise non-canonical spellings.
fn parse_canonical_uuid(raw: &str) -> Option<Uuid> {
    if raw.len() != 36 {
        return None;
    }
    let uuid = Uuid::parse_str(raw).ok()?;
    if uuid.hyphenated().to_string().eq_ignore_ascii_case(raw) {
        Some(uuid)
    } else {
        None
    }
}

/// A URL node needs a non-empty absolute URL that the WHATWG parser accepts.
/// The string is stored verbatim; no canonicalization is applied. Requiring a
/// parseable URL prevents MarkBay from loading/writing nodes Chromium would
/// silently drop as invalid (GURL).
fn validate_url(url: &str, path: &str) -> Result<(), CodecError> {
    let invalid = |reason: String| CodecError::InvalidNode {
        path: path.to_string(),
        detail: format!("invalid url {:?}: {reason}", snippet(url, 120)),
    };
    if url.is_empty() {
        return Err(invalid("must not be empty".to_string()));
    }
    if url.chars().any(char::is_control) {
        return Err(invalid("must not contain control characters".to_string()));
    }
    if url.trim() != url {
        return Err(invalid(
            "must not have leading or trailing whitespace".to_string(),
        ));
    }
    match url::Url::parse(url) {
        Ok(parsed) => {
            if parsed.scheme().is_empty() {
                return Err(invalid("must be an absolute URL with a scheme".to_string()));
            }
            Ok(())
        }
        Err(err) => Err(invalid(format!("not an absolute URL ({err})"))),
    }
}

fn check_reserved_extra(
    path: &str,
    extra: &Map<String, Value>,
    reserved: &[&str],
) -> Result<(), CodecError> {
    for key in extra.keys() {
        if reserved.contains(&key.as_str()) {
            return Err(CodecError::ReservedExtra {
                path: format!("{path}.extra"),
                key: key.clone(),
            });
        }
    }
    Ok(())
}

/// Validate a stored checksum's spelling: exact length, lowercase hex only.
fn validate_checksum_hex(value: &str, expected_len: usize) -> Result<(), String> {
    if value.len() != expected_len {
        return Err(format!(
            "must be exactly {expected_len} lowercase hexadecimal characters (0-9, a-f), got {} characters: {:?}",
            value.len(),
            snippet(value, 80)
        ));
    }
    if !value
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(format!(
            "must contain only lowercase hexadecimal characters (0-9, a-f), got {:?}",
            snippet(value, 80)
        ));
    }
    Ok(())
}

/// Detect an obviously encrypted/unrelated payload so the UI can say so, while
/// still allowing harmless unknown fields to round-trip. Only truthy markers
/// on the top-level object trigger this.
fn encryption_marker(object: &Map<String, Value>) -> Option<&'static str> {
    if let Some(value) = object.get("encrypted") {
        let truthy = match value {
            Value::Bool(flag) => *flag,
            Value::String(text) => !text.is_empty(),
            Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
            Value::Array(items) => !items.is_empty(),
            Value::Object(entries) => !entries.is_empty(),
            Value::Null => false,
        };
        if truthy {
            return Some("encrypted");
        }
    }
    ["encryption", "ciphertext"]
        .into_iter()
        .find(|marker| object.get(*marker).is_some_and(|value| !value.is_null()))
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Truncate diagnostic text (ids, GUIDs, URLs, checksums) for readable errors.
fn snippet(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
}
