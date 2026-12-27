//! Contract tests for `markbay_core::codec`: Chromium `Bookmarks` JSON
//! encode/decode, MD5 + optional SHA-256 checksums, unknown-field preservation,
//! strict validation and useful errors.
//!
//! No real browser profile is read or written. All inputs are synthetic JSON
//! embedded in this test file.
//!
//! # Independent golden vectors
//!
//! The checksums for `SMALL_GOLDEN`, `EMPTY_ROOTS_GOLDEN` and `UTF16_GOLDEN`
//! were computed **outside Rust** with Python 3.14's `hashlib`, and are hard
//! coded below. `CHROMIUM_GOLDEN` is Chromium's own public golden fixture with
//! the digests asserted by Chromium's `BookmarkCodecTest` (see its comment).
//! None of the expected digests were produced by the codec under test.
//!
//! Python script used to cross-check the handwritten golden vectors (save the
//! JSON to `fixture.json` first):
//!
//! ```text
//! import hashlib, json, sys
//! doc = json.load(open(sys.argv[1], encoding="utf-8"))
//! def update(h, n):
//!     h.update(n["id"].encode("ascii"))
//!     h.update(n["name"].encode("utf-16-le"))
//!     if n["type"] == "url":
//!         h.update(b"url"); h.update(n["url"].encode("utf-8"))
//!     else:
//!         h.update(b"folder")
//!         for c in n.get("children", []): update(h, c)
//! md5, sha = hashlib.md5(), hashlib.sha256()
//! for root in ("bookmark_bar", "other", "synced"):
//!     update(md5, doc["roots"][root]); update(sha, doc["roots"][root])
//! print("md5   :", md5.hexdigest())
//! print("sha256:", sha.hexdigest())
//! ```
//!
//! Golden-vector generation: write the JSON with a placeholder checksum, run the
//! script, and paste the printed digests back (SHA-256 is stored only in the
//! fixtures that say so). `computed_checksums()` is always asserted for both
//! algorithms.

#![allow(
    clippy::allow_attributes,
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Integration tests assert setup and fixture invariants by panicking or unwrapping; these allowances are scoped to this test crate only."
)]

use markbay_core::codec::{ChecksumAlgorithm, Checksums, CodecError, MAX_NODE_ID};
use markbay_core::model::{BookmarkNode, BookmarkRoots, BookmarksFile, NodeKind};
use serde_json::{json, Map, Value};

/// Small fixture: MD5 only (deliberately no `checksum_sha256`), nested folders,
/// an empty folder, an empty root, non-ASCII/emoji names and a URL with query.
///
/// Python hashlib golden values:
///   md5    = 381b61ed6a96efda049687f86c03896f
///   sha256 = 40ff37f4b2d94a3f421fd0b403a860510d884068913d467a196a456ed9dc8fbd
const SMALL_GOLDEN: &str = r#"{
  "checksum": "381b61ed6a96efda049687f86c03896f",
  "roots": {
    "bookmark_bar": {
      "children": [
        {
          "date_added": "13390000000000000",
          "guid": "0f0e0d0c-0b0a-4908-8706-050403020100",
          "id": "5",
          "name": "Caf\u00e9 \u2615",
          "type": "url",
          "url": "https://example.com/coffee"
        },
        {
          "children": [
            {
              "children": [],
              "date_added": "13390000000000001",
              "date_modified": "0",
              "guid": "1a2b3c4d-5e6f-4708-9a0b-1c2d3e4f5a6b",
              "id": "7",
              "name": "\u7a7a \ud83d\udcc1",
              "type": "folder"
            }
          ],
          "date_added": "13390000000000002",
          "date_modified": "13390000000000003",
          "guid": "2b3c4d5e-6f70-4819-8a1b-2c3d4e5f6a7b",
          "id": "6",
          "name": "\u5de5\u4f5c / \u5b66\u4e60 \ud83d\ude80",
          "type": "folder"
        }
      ],
      "date_added": "0",
      "date_modified": "0",
      "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
      "id": "1",
      "name": "Bookmarks bar",
      "type": "folder"
    },
    "other": {
      "children": [
        {
          "date_added": "13390000000000010",
          "guid": "3c4d5e6f-7081-492a-9b2c-3d4e5f6a7b8c",
          "id": "8",
          "name": "Example \u2014 \u65e5\u672c\u8a9e",
          "type": "url",
          "url": "https://example.org/docs?q=1&lang=ja"
        }
      ],
      "date_added": "0",
      "date_modified": "0",
      "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
      "id": "2",
      "name": "Other bookmarks",
      "type": "folder"
    },
    "synced": {
      "children": [],
      "date_added": "0",
      "date_modified": "0",
      "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
      "id": "3",
      "name": "Mobile bookmarks",
      "type": "folder"
    }
  },
  "version": 1
}"#;

// Chromium's public bookmark codec golden fixture (synthetic Google test data,
// NOT user data):
//   https://github.com/chromium/chromium/blob/main/components/test/data/bookmarks/model_with_sync_metadata_1.json
// Digests are asserted by Chromium's own
// `BookmarkCodecTest.EncodeChecksumsMatchGoldenFixture` in
//   components/bookmarks/browser/bookmark_codec_unittest.cc
//   MD5     = 6c2a9ad06ac72e4c0858441e5e988553
//   SHA-256 = f85737c3a975cdfe1da661f8f4218c7654088316acab379a5b5c2825c70f2e17
// (Fetched 2026-12-25; the fixture itself stores exactly those two digests.)
const CHROMIUM_GOLDEN: &str = r#"{
   "checksum": "6c2a9ad06ac72e4c0858441e5e988553",
   "checksum_sha256": "f85737c3a975cdfe1da661f8f4218c7654088316acab379a5b5c2825c70f2e17",
   "roots": {
      "bookmark_bar": {
         "children": [ {
            "children": [ {
               "date_added": "12949698950422234",
               "guid": "8976663c-4b6e-4abc-ae57-0d136b88c2f5",
               "id": "5",
               "name": "Bookmark Manager",
               "type": "url",
               "url": "chrome-extension://eemcgdkfndhakfknompkggombfjjjeno/main.html#3"
            } ],
            "date_added": "12949698938004572",
            "date_modified": "12949698958396466",
            "guid": "cc30491d-e0bd-4112-9d09-52bf3b948ab2",
            "id": "3",
            "name": "Folder A1",
            "type": "folder"
         } ],
         "date_added": "0",
         "date_modified": "0",
         "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
         "id": "1",
         "name": "Bookmarks Bar",
         "type": "folder"
      },
      "other": {
         "children": [ {
            "children": [ {
               "date_added": "12949698958396466",
               "guid": "b180b384-16cf-4149-9c43-be70d2adb56e",
               "id": "6",
               "name": "Get started with Google Chrome",
               "type": "url",
               "url": "http://tools.google.com/chrome/intl/en/welcome.html"
            } ],
            "date_added": "12949698944107898",
            "date_modified": "12949698961627573",
            "guid": "da47f36f-050f-4ac9-aa35-ab0d93d39f95",
            "id": "4",
            "name": "Folder B1",
            "type": "folder"
         } ],
         "date_added": "0",
         "date_modified": "0",
         "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
         "id": "2",
         "name": "Other Bookmarks",
         "type": "folder"
      },
      "synced": {
         "children": [ {
            "children": [ {
               "date_added": "12949698958396466",
               "guid": "acd44d5d-2f17-4c6f-b443-fa2721178e52",
               "id": "9",
               "name": "Settings",
               "type": "url",
               "url": "chrome://settings/"
            } ],
            "date_added": "12949698944107898",
            "date_modified": "12949698961627573",
            "guid": "00ae74aa-1149-4abd-bac3-bad9f61d608e",
            "id": "7",
            "name": "Folder C1",
            "type": "folder"
         } ],
         "date_added": "0",
         "date_modified": "0",
         "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
         "id": "10",
         "name": "Mobile bookmarks",
         "type": "folder"
      }
   },
   "sync_metadata": "ZHVtbXktc3luYy1tZXRhZGF0YS0x",
   "version": 1
}"#;

/// Empty roots, both checksums present. Includes no nodes besides the three
/// permanent roots; verifies that root ids/names/type ARE checksummed while
/// their GUIDs/dates are not.
///
/// Python hashlib golden values:
///   md5    = 1e54fbb25d92a354f7aeaf576726429e
///   sha256 = 816957e7f60e49d8be40cb6732a63005d015a112a01631e9070a25005d1f2dc6
const EMPTY_ROOTS_GOLDEN: &str = r#"{
  "checksum": "1e54fbb25d92a354f7aeaf576726429e",
  "checksum_sha256": "816957e7f60e49d8be40cb6732a63005d015a112a01631e9070a25005d1f2dc6",
  "roots": {
    "bookmark_bar": {
      "children": [],
      "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
      "id": "1",
      "name": "Bookmarks bar",
      "type": "folder"
    },
    "other": {
      "children": [],
      "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
      "id": "2",
      "name": "Other bookmarks",
      "type": "folder"
    },
    "synced": {
      "children": [],
      "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
      "id": "3",
      "name": "Mobile bookmarks",
      "type": "folder"
    }
  },
  "version": 1
}"#;

/// UTF-16LE / surrogate-pair checksum fixture: names contain U+1F680 (surrogate
/// pair), a combining acute accent, CJK, an escaped quote, backslash, a literal
/// newline and a tab. MD5 only.
///
/// Python hashlib golden values:
///   md5    = 3b0cad1357b5b4f9f2304fd0c06cac3f
///   sha256 = 9842f529fe3f130b4173585b48be1991c3268d47c00274f5e04b24d32fdcd2b3
const UTF16_GOLDEN: &str = r#"{
  "checksum": "3b0cad1357b5b4f9f2304fd0c06cac3f",
  "roots": {
    "bookmark_bar": {
      "children": [
        {
          "guid": "a1a1a1a1-1111-4111-8111-111111111111",
          "id": "4",
          "name": "\ud83d\ude80 e\u0301 \u65e5\u672c\u8a9e \"q\" \\ \n end",
          "type": "url",
          "url": "https://example.com/%F0%90%8D%88?q=%E2%9C%93"
        }
      ],
      "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
      "id": "1",
      "name": "Bookmarks bar",
      "type": "folder"
    },
    "other": {
      "children": [
        {
          "children": [
            {
              "guid": "b2b2b2b2-2222-4222-8222-222222222222",
              "id": "6",
              "name": "end",
              "type": "url",
              "url": "https://example.org/"
            }
          ],
          "guid": "c3c3c3c3-3333-4333-8333-333333333333",
          "id": "5",
          "name": "tab\there",
          "type": "folder"
        }
      ],
      "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
      "id": "2",
      "name": "Other bookmarks",
      "type": "folder"
    },
    "synced": {
      "children": [],
      "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
      "id": "3",
      "name": "Mobile bookmarks",
      "type": "folder"
    }
  },
  "version": 1
}"#;

// ---------------------------------------------------------------- helpers

fn parse(input: &str) -> BookmarksFile {
    match BookmarksFile::from_json_str(input) {
        Ok(file) => file,
        Err(err) => panic!("expected valid fixture, got {err}"),
    }
}

/// Apply a mutation to a JSON document and re-serialize it compactly. Unknown
/// fields do not affect the checksum, so most negative tests can change one
/// thing and expect structural validation to run before checksum verification.
fn edit(input: &str, change: impl FnOnce(&mut Value)) -> String {
    let mut doc: Value = serde_json::from_str(input).expect("test fixture must be valid JSON");
    change(&mut doc);
    serde_json::to_string(&doc).expect("edited test fixture must serialize")
}

fn rejected(input: &str) -> CodecError {
    match BookmarksFile::from_json_str(input) {
        Ok(file) => panic!(
            "expected the codec to reject this input, but it parsed {} nodes: {}",
            file.node_count(),
            input.chars().take(200).collect::<String>()
        ),
        Err(err) => {
            assert!(
                !err.to_string().is_empty(),
                "every error needs a useful Display message"
            );
            assert!(!format!("{err:?}").is_empty());
            err
        }
    }
}

fn expected_small() -> Checksums {
    Checksums {
        md5: "381b61ed6a96efda049687f86c03896f".to_string(),
        sha256: "40ff37f4b2d94a3f421fd0b403a860510d884068913d467a196a456ed9dc8fbd".to_string(),
    }
}

fn expected_chromium() -> Checksums {
    Checksums {
        md5: "6c2a9ad06ac72e4c0858441e5e988553".to_string(),
        sha256: "f85737c3a975cdfe1da661f8f4218c7654088316acab379a5b5c2825c70f2e17".to_string(),
    }
}

// ---------------------------------------------------------------- golden vectors

#[test]
fn golden_small_fixture_matches_independent_python_hashlib() {
    let file = parse(SMALL_GOLDEN);
    let expected = expected_small();

    // Stored MD5 verified on read; SHA-256 is absent and stays absent.
    assert_eq!(file.checksum, expected.md5);
    assert_eq!(file.checksum_sha256, None);
    assert_eq!(
        file.computed_checksums(),
        expected,
        "MD5 and SHA-256 must cover the same Chromium byte sequence"
    );

    // Structure, UTF-16 decoding and optional date fields.
    assert_eq!(file.version, 1);
    assert_eq!(file.node_count(), 7);
    assert_eq!(file.link_count(), 2);
    let bar = &file.roots.bookmark_bar;
    assert_eq!(bar.name, "Bookmarks bar");
    assert_eq!(bar.children.len(), 2);
    assert_eq!(bar.children[0].kind, NodeKind::Url);
    assert_eq!(bar.children[0].name, "Café ☕");
    assert_eq!(
        bar.children[0].url.as_deref(),
        Some("https://example.com/coffee")
    );
    assert_eq!(
        bar.children[0].date_added.as_deref(),
        Some("13390000000000000")
    );
    assert_eq!(bar.children[0].date_modified, None);
    assert_eq!(bar.children[0].date_last_used, None);
    assert!(bar.children[0].children.is_empty());
    assert_eq!(bar.children[1].kind, NodeKind::Folder);
    assert_eq!(bar.children[1].name, "工作 / 学习 🚀");
    assert_eq!(bar.children[1].children.len(), 1);
    let empty_folder = &bar.children[1].children[0];
    assert_eq!(empty_folder.kind, NodeKind::Folder);
    assert_eq!(empty_folder.name, "空 📁");
    assert!(empty_folder.children.is_empty());
    assert_eq!(
        empty_folder.date_added.as_deref(),
        Some("13390000000000001")
    );
    assert_eq!(empty_folder.date_modified.as_deref(), Some("0"));
    assert_eq!(empty_folder.date_last_used, None);
    assert_eq!(file.roots.other.children[0].name, "Example — 日本語");
    assert_eq!(
        file.roots.other.children[0].url.as_deref(),
        Some("https://example.org/docs?q=1&lang=ja")
    );
    assert!(file.roots.synced.children.is_empty());
    assert!(file.roots.synced.is_folder());
    assert!(bar.extra.is_empty() && file.extra.is_empty() && file.roots.extra.is_empty());

    // Encode -> parse is lossless and keeps SHA-256 absent.
    let encoded = file.encode_pretty().expect("golden fixture must encode");
    assert!(!encoded.contains("checksum_sha256"));
    let reparsed = parse(&encoded);
    assert_eq!(file, reparsed);
    assert_eq!(reparsed.computed_checksums(), expected);
}

#[test]
fn golden_chromium_upstream_fixture_matches_browser_checksums() {
    let file = parse(CHROMIUM_GOLDEN);
    let expected = expected_chromium();

    assert_eq!(file.computed_checksums(), expected);
    assert_eq!(file.checksum, expected.md5);
    assert_eq!(
        file.checksum_sha256.as_deref(),
        Some(expected.sha256.as_str())
    );
    assert_eq!(
        file.sync_metadata.as_deref(),
        Some("ZHVtbXktc3luYy1tZXRhZGF0YS0x")
    );
    assert_eq!(file.node_count(), 9);
    assert_eq!(file.link_count(), 3);

    let root = &file.roots.bookmark_bar;
    assert_eq!(root.name, "Bookmarks Bar");
    assert_eq!(root.children[0].name, "Folder A1");
    assert_eq!(
        root.children[0].children[0].url.as_deref(),
        Some("chrome-extension://eemcgdkfndhakfknompkggombfjjjeno/main.html#3")
    );
    assert_eq!(
        file.roots.other.children[0].children[0].url.as_deref(),
        Some("http://tools.google.com/chrome/intl/en/welcome.html")
    );
    assert_eq!(
        file.roots.synced.children[0].children[0].url.as_deref(),
        Some("chrome://settings/")
    );

    // Re-encoding keeps the same tree, sync metadata and both checksums.
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(doc["version"], json!(1));
    assert_eq!(doc["checksum"].as_str(), Some(expected.md5.as_str()));
    assert_eq!(
        doc["checksum_sha256"].as_str(),
        Some(expected.sha256.as_str())
    );
    assert_eq!(
        doc["sync_metadata"].as_str(),
        Some("ZHVtbXktc3luYy1tZXRhZGF0YS0x")
    );
    let reparsed = parse(&encoded);
    assert_eq!(file, reparsed);
    assert_eq!(reparsed.computed_checksums(), expected);
}

#[test]
fn edge_workspaces_root_is_included_in_the_checksum() {
    // Edge's Bookmarks files have a fourth root, workspaces_v2, and Edge's
    // checksum covers it after Chromium's three standard roots. Real Edge 159
    // files fail with "stored MD5 checksum mismatch" if only the three roots
    // are hashed (even when the workspaces root is empty).
    let mut doc: Value = serde_json::from_str(SMALL_GOLDEN).unwrap();
    doc["roots"]["workspaces_v2"] = json!({
        "children": [{
            "date_added": "13390000000000020",
            "guid": "5d6e7f80-91a2-4b3c-8d4e-5f60718293a4",
            "id": "10",
            "name": "Work link",
            "type": "url",
            "url": "https://workspaces.example/"
        }],
        "date_added": "0",
        "date_modified": "0",
        "guid": "4d5e6f70-81a2-4b3c-9d4e-5f60718293a4",
        "id": "9",
        "name": "Workspaces",
        "type": "folder"
    });
    // Python hashlib golden values for the three standard roots followed by
    // this workspaces_v2 root (same byte sequence as Chromium's encoder).
    doc["checksum"] = json!("dcfb8ebddb1604abdb816abf3f913d20");
    doc["checksum_sha256"] =
        json!("682ccab897aa43790ab13af244c9b0b4f86c4baec21a238993dee92df728fc2f");

    let edge_json = serde_json::to_string(&doc).unwrap();
    let file = BookmarksFile::from_json_str(&edge_json)
        .expect("Edge's workspaces_v2 root must be part of the accepted checksum");
    let checksums = file.computed_checksums();
    assert_eq!(checksums.md5, "dcfb8ebddb1604abdb816abf3f913d20");
    assert_eq!(
        checksums.sha256,
        "682ccab897aa43790ab13af244c9b0b4f86c4baec21a238993dee92df728fc2f"
    );
    assert_eq!(file.roots.extra["workspaces_v2"]["name"], "Workspaces");
    assert_eq!(
        file.node_count(),
        7,
        "workspaces are intentionally not editable"
    );

    // The same file with Chromium's three-root checksum must still be rejected.
    let mut legacy = doc.clone();
    legacy["checksum"] = json!("381b61ed6a96efda049687f86c03896f");
    legacy["checksum_sha256"] =
        json!("40ff37f4b2d94a3f421fd0b403a860510d884068913d467a196a456ed9dc8fbd");
    assert!(matches!(
        BookmarksFile::from_json_str(&legacy.to_string()),
        Err(CodecError::ChecksumMismatch {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        })
    ));

    // An unrelated extra root remains opaque and does not change the digest.
    let mut unrelated = doc.clone();
    unrelated["roots"]["future_root"] = json!({"name": "Ignored by Edge"});
    unrelated["checksum_sha256"] =
        json!("682ccab897aa43790ab13af244c9b0b4f86c4baec21a238993dee92df728fc2f");
    let file = BookmarksFile::from_json_str(&unrelated.to_string()).unwrap();
    assert_eq!(file.computed_checksums(), checksums);

    // Re-encoding an Edge file updates the workspaces checksum for an edit.
    let mut edited = file;
    edited.roots.bookmark_bar.children[0].name = "Changed".to_string();
    let reparsed = parse(&edited.encode_pretty().unwrap());
    assert_eq!(reparsed.computed_checksums(), edited.computed_checksums());
    assert_eq!(
        reparsed.roots.extra["workspaces_v2"]["children"][0]["name"],
        "Work link"
    );
    assert_ne!(reparsed.computed_checksums(), checksums);
}

#[test]
fn empty_roots_are_valid_and_encode_recomputes_from_scratch() {
    let file = parse(EMPTY_ROOTS_GOLDEN);
    let expected = Checksums {
        md5: "1e54fbb25d92a354f7aeaf576726429e".to_string(),
        sha256: "816957e7f60e49d8be40cb6732a63005d015a112a01631e9070a25005d1f2dc6".to_string(),
    };
    assert_eq!(file.computed_checksums(), expected);
    assert_eq!(file.node_count(), 3);
    assert_eq!(file.link_count(), 0);
    for root in file.roots_in_order() {
        assert_eq!(root.kind, NodeKind::Folder);
        assert!(root.children.is_empty());
    }
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(doc["checksum"].as_str(), Some(expected.md5.as_str()));
    assert_eq!(
        doc["checksum_sha256"].as_str(),
        Some(expected.sha256.as_str())
    );
    assert_eq!(parse(&encoded), file);

    // Build the same file in memory without any stored checksums. `encode_pretty`
    // must recompute; a stale placeholder SHA-256 only signals presence.
    let built = BookmarksFile {
        version: 1,
        roots: BookmarkRoots {
            bookmark_bar: BookmarkNode::folder(
                "1",
                "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
                "Bookmarks bar",
                vec![],
            ),
            other: BookmarkNode::folder(
                "2",
                "82b081ec-3dd3-529c-8475-ab6c344590dd",
                "Other bookmarks",
                vec![],
            ),
            synced: BookmarkNode::folder(
                "3",
                "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
                "Mobile bookmarks",
                vec![],
            ),
            extra: Map::new(),
        },
        checksum: String::new(),
        checksum_sha256: Some("stale placeholder".to_string()),
        sync_metadata: None,
        extra: Map::new(),
    };
    let encoded = built.encode_pretty().expect("hand-built model must encode");
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(doc["checksum"].as_str(), Some(expected.md5.as_str()));
    assert_eq!(
        doc["checksum_sha256"].as_str(),
        Some(expected.sha256.as_str())
    );
    let reparsed = parse(&encoded);
    assert_eq!(reparsed.computed_checksums(), expected);
    assert_eq!(
        reparsed.checksum_sha256.as_deref(),
        Some(expected.sha256.as_str())
    );
    assert_eq!(reparsed, parse(EMPTY_ROOTS_GOLDEN));
}

#[test]
fn unicode_surrogate_pairs_use_utf16le_and_long_titles_roundtrip() {
    let file = parse(UTF16_GOLDEN);
    let expected = Checksums {
        md5: "3b0cad1357b5b4f9f2304fd0c06cac3f".to_string(),
        sha256: "9842f529fe3f130b4173585b48be1991c3268d47c00274f5e04b24d32fdcd2b3".to_string(),
    };
    assert_eq!(file.computed_checksums(), expected);

    let name = &file.roots.bookmark_bar.children[0].name;
    assert_eq!(name, "🚀 e\u{301} 日本語 \"q\" \\ \n end");
    assert!(
        name.contains('\u{301}'),
        "combining acute accent must stay a separate code point"
    );
    assert_eq!(file.roots.other.children[0].name, "tab\there");
    let encoded = file.encode_pretty().unwrap();
    let reparsed = parse(&encoded);
    assert_eq!(reparsed, file);
    assert_eq!(reparsed.roots.bookmark_bar.children[0].name, *name);

    // A very long title with astral chars, combining marks, CJK, NUL, quotes,
    // newlines and tabs must not be truncated or mangled.
    let mut long = parse(SMALL_GOLDEN);
    let mut long_name = String::new();
    for i in 0..300u32 {
        long_name.push_str("长标题🚀e\u{301}");
        long_name.push(char::from_u32(0x1F600 + (i % 50)).expect("valid emoji scalar"));
    }
    long_name.push_str("\u{0}\"\\\n\t end");
    long.roots.other.children[0].name = long_name.clone();
    // The tree changed, so bring the model's stored checksums along before
    // comparing the re-read model (encode itself always recomputes).
    long.refresh_checksums();
    let expected_long = long.computed_checksums();
    let encoded = long.encode_pretty().unwrap();
    let reparsed = parse(&encoded);
    assert_eq!(reparsed.roots.other.children[0].name, long_name);
    assert_eq!(reparsed.computed_checksums(), expected_long);
    assert_eq!(reparsed, long);
}

// ---------------------------------------------------------------- preservation / roundtrip

#[test]
fn unknown_fields_and_edge_extras_roundtrip_losslessly() {
    let with_extras = edit(CHROMIUM_GOLDEN, |doc| {
        let top = doc.as_object_mut().unwrap();
        top.insert(
            "edge_sync_metadata".to_string(),
            json!({"version": 2, "items": [1, 2.5, true, null, "x"]}),
        );
        top.insert("future_flag".to_string(), json!(true));
        top.insert("last_import".to_string(), json!("2026-01-02T03:04:05Z"));

        let roots = doc["roots"].as_object_mut().unwrap();
        roots.insert(
            "trash".to_string(),
            json!({"children": [], "guid": "dddddddd-dddd-4ddd-8ddd-dddddddddddd", "id": "99", "name": "Trash", "type": "folder"}),
        );
        roots.insert("experimental".to_string(), json!([1, 2, 3]));

        let folder = doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap();
        folder.insert("source".to_string(), json!("edge://favorites"));
        folder.insert("show_icon".to_string(), json!(true));
        folder.insert("visit_count".to_string(), json!(7));
        folder.insert(
            "meta_info".to_string(),
            json!({"power_bookmark_meta": "", "nested": {"a": [1, "two"]}}),
        );
        folder.insert("some_future_field".to_string(), Value::Null);

        let link = doc["roots"]["bookmark_bar"]["children"][0]["children"][0]
            .as_object_mut()
            .unwrap();
        link.insert("source".to_string(), json!("user"));
        link.insert("show_icon".to_string(), json!(false));
        link.insert("visit_count".to_string(), json!(0));
        link.insert("meta_info".to_string(), json!({"power_bookmark_meta": ""}));
    });

    // Adding unknown fields must NOT invalidate the original checksums.
    let file = BookmarksFile::from_json_str(&with_extras)
        .expect("unknown fields must not affect the checksum");
    let expected = expected_chromium();
    assert_eq!(
        file.computed_checksums(),
        expected,
        "extras are excluded from Chromium's checksum"
    );

    // Top-level extras.
    assert_eq!(
        file.extra["edge_sync_metadata"],
        json!({"version": 2, "items": [1, 2.5, true, null, "x"]})
    );
    assert_eq!(file.extra["future_flag"], json!(true));
    assert_eq!(file.extra["last_import"], json!("2026-01-02T03:04:05Z"));
    assert!(!file.extra.contains_key("roots"));
    assert!(!file.extra.contains_key("version"));

    // Unknown roots live in roots.extra.
    assert_eq!(file.roots.extra["trash"]["name"], json!("Trash"));
    assert_eq!(file.roots.extra["experimental"], json!([1, 2, 3]));
    assert!(!file.roots.extra.contains_key("other"));

    // Edge node extras, with original JSON types (bool/number/object/null).
    let folder = &file.roots.bookmark_bar.children[0];
    assert_eq!(folder.extra["source"], json!("edge://favorites"));
    assert_eq!(folder.extra["show_icon"], json!(true));
    assert_eq!(folder.extra["visit_count"], json!(7));
    assert_eq!(
        folder.extra["meta_info"],
        json!({"power_bookmark_meta": "", "nested": {"a": [1, "two"]}})
    );
    assert_eq!(folder.extra["some_future_field"], Value::Null);
    assert!(!folder.extra.contains_key("children"));
    assert!(!folder.extra.contains_key("name"));
    assert!(!folder.extra.contains_key("id"));
    let link = &folder.children[0];
    assert_eq!(link.extra["source"], json!("user"));
    assert_eq!(link.extra["show_icon"], json!(false));
    assert_eq!(link.extra["visit_count"], json!(0));
    assert_eq!(link.extra["meta_info"], json!({"power_bookmark_meta": ""}));
    assert!(!link.extra.contains_key("url"));
    assert!(!link.extra.contains_key("type"));

    // Encode writes all extras back with unchanged values/types...
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        doc["edge_sync_metadata"],
        json!({"version": 2, "items": [1, 2.5, true, null, "x"]})
    );
    assert_eq!(doc["roots"]["trash"]["name"], json!("Trash"));
    assert_eq!(doc["roots"]["experimental"], json!([1, 2, 3]));
    let doc_folder = &doc["roots"]["bookmark_bar"]["children"][0];
    assert_eq!(doc_folder["source"], json!("edge://favorites"));
    assert_eq!(doc_folder["show_icon"], json!(true));
    assert_eq!(doc_folder["visit_count"], json!(7));
    assert_eq!(doc_folder["meta_info"]["nested"]["a"][1], json!("two"));
    assert_eq!(doc_folder["some_future_field"], Value::Null);
    assert!(
        doc_folder.get("extra").is_none(),
        "extras must be flattened, not wrapped in an `extra` key"
    );
    assert!(doc_folder.get("all_children").is_none());
    assert_eq!(doc_folder["children"][0]["source"], json!("user"));
    assert_eq!(doc_folder["children"][0]["visit_count"], json!(0));
    assert!(doc.get("extra").is_none());

    // ...and the result parses again to the same lossless model.
    let reparsed = parse(&encoded);
    assert_eq!(file, reparsed);
    assert_eq!(
        reparsed.encode_pretty().unwrap(),
        encoded,
        "encoding must be idempotent"
    );

    // Edit the tree, keep the extras, recompute both checksums.
    let mut edited = file.clone();
    edited.roots.bookmark_bar.children[0].children[0].name =
        "Bookmark Manager (renamed)".to_string();
    let mut added = BookmarkNode::link(
        "100",
        "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
        "New link",
        "https://example.net/new",
    );
    added.extra.insert("visit_count".to_string(), json!(3));
    edited.roots.other.children.push(added);

    let encoded2 = edited.encode_pretty().unwrap();
    let after = parse(&encoded2);
    let after_checksums = after.computed_checksums();
    assert_ne!(after_checksums.md5, expected.md5);
    assert_ne!(after_checksums.sha256, expected.sha256);
    assert_eq!(after.checksum, after_checksums.md5);
    assert_eq!(
        after.checksum_sha256.as_deref(),
        Some(after_checksums.sha256.as_str())
    );
    assert_eq!(
        after.roots.bookmark_bar.children[0].children[0].name,
        "Bookmark Manager (renamed)"
    );
    assert_eq!(
        after.roots.bookmark_bar.children[0].children[0].extra["source"],
        json!("user")
    );
    assert_eq!(
        after.roots.bookmark_bar.children[0].extra["source"],
        json!("edge://favorites")
    );
    assert_eq!(after.roots.other.children[1].extra["visit_count"], json!(3));
    assert_eq!(after.extra["future_flag"], json!(true));
    assert_eq!(after.roots.extra["trash"]["name"], json!("Trash"));
}

#[test]
fn sync_metadata_is_opaque_preserved_and_not_checksummed() {
    let golden = expected_chromium();

    // Changing sync_metadata does not change either digest; it is preserved as
    // an opaque string (even non-Base64 text) and re-emitted verbatim.
    let replaced = edit(CHROMIUM_GOLDEN, |doc| {
        doc["sync_metadata"] = json!("opaque!! not base64 ?? 中文");
    });
    let file = parse(&replaced);
    assert_eq!(
        file.sync_metadata.as_deref(),
        Some("opaque!! not base64 ?? 中文")
    );
    assert_eq!(file.computed_checksums(), golden);
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        doc["sync_metadata"].as_str(),
        Some("opaque!! not base64 ?? 中文")
    );
    assert_eq!(parse(&encoded), file);

    // Absent sync_metadata stays absent and is not checksummed either.
    let removed = edit(CHROMIUM_GOLDEN, |doc| {
        doc.as_object_mut().unwrap().remove("sync_metadata");
    });
    let file = parse(&removed);
    assert_eq!(file.sync_metadata, None);
    assert_eq!(file.computed_checksums(), golden);
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert!(doc.get("sync_metadata").is_none());
    assert_eq!(parse(&encoded).sync_metadata, None);
}

#[test]
fn guid_case_is_preserved_but_duplicates_are_case_insensitive() {
    let upper = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["guid"] =
            json!("0F0E0D0C-0B0A-4908-8706-050403020100");
    });
    let file = parse(&upper);
    assert_eq!(
        file.roots.bookmark_bar.children[0].guid,
        "0F0E0D0C-0B0A-4908-8706-050403020100"
    );
    assert_eq!(
        file.computed_checksums(),
        expected_small(),
        "GUIDs are not part of the checksum"
    );
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        doc["roots"]["bookmark_bar"]["children"][0]["guid"].as_str(),
        Some("0F0E0D0C-0B0A-4908-8706-050403020100")
    );
    assert_eq!(parse(&encoded), file);
}

#[test]
fn url_forms_are_accepted_and_preserved_verbatim() {
    let urls = [
        "https://example.com/a?b=1&c=two#frag",
        "http://example.com:8080/path",
        "chrome://settings/",
        "edge://favorites/",
        "chrome-extension://eemcgdkfndhakfknompkggombfjjjeno/main.html#3",
        "file:///C:/Users/Test/Bookmarks.html",
        "javascript:void(0)",
        "javascript:(function(){ alert('hi there'); })()",
        "mailto:someone@example.com",
        "data:text/html,<h1>Hi there</h1>",
        "view-source:https://example.com/",
        "https://例子.测试/路径",
    ];
    for url in urls {
        let mut file = parse(SMALL_GOLDEN);
        file.roots.bookmark_bar.children[0].url = Some(url.to_string());
        file.refresh_checksums();
        let encoded = file
            .encode_pretty()
            .unwrap_or_else(|err| panic!("URL {url:?} was rejected on encode: {err}"));
        let reparsed = BookmarksFile::from_json_str(&encoded)
            .unwrap_or_else(|err| panic!("URL {url:?} was rejected on re-read: {err}"));
        assert_eq!(
            reparsed.roots.bookmark_bar.children[0].url.as_deref(),
            Some(url),
            "URLs must not be canonicalized or rewritten"
        );
        assert_eq!(reparsed, file);
    }
}

#[test]
fn max_node_id_is_the_documented_upper_bound() {
    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].id = MAX_NODE_ID.to_string();
    file.refresh_checksums();
    let reparsed = parse(&file.encode_pretty().unwrap());
    assert_eq!(
        reparsed.roots.bookmark_bar.children[0].id,
        MAX_NODE_ID.to_string()
    );

    let too_big = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["id"] = json!((MAX_NODE_ID + 1).to_string());
    });
    match rejected(&too_big) {
        CodecError::InvalidId { detail, .. } => {
            assert!(detail.contains("exceeds the maximum"), "{detail}")
        }
        other => panic!("unexpected {other:?}"),
    }
}

// ---------------------------------------------------------------- checksum failures

#[test]
fn rejects_md5_mismatch_and_tampered_trees() {
    let golden = expected_small();

    // Stored checksum tampered; the tree is intact.
    let bad_checksum = edit(SMALL_GOLDEN, |doc| {
        doc["checksum"] = json!("00000000000000000000000000000000");
    });
    match rejected(&bad_checksum) {
        CodecError::ChecksumMismatch {
            algorithm,
            stored,
            computed,
        } => {
            assert_eq!(algorithm, ChecksumAlgorithm::Md5);
            assert_eq!(stored, "00000000000000000000000000000000");
            assert_eq!(computed, golden.md5);
        }
        other => panic!("unexpected {other:?}"),
    }

    // Tree tampered without updating the stored MD5.
    let bad_tree = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["name"] = json!("Café ☕!");
    });
    let err = rejected(&bad_tree);
    let mut tampered = parse(SMALL_GOLDEN);
    tampered.roots.bookmark_bar.children[0].name = "Café ☕!".to_string();
    let tampered_md5 = tampered.computed_checksums().md5;
    match &err {
        CodecError::ChecksumMismatch {
            algorithm,
            stored,
            computed,
        } => {
            assert_eq!(*algorithm, ChecksumAlgorithm::Md5);
            assert_eq!(stored, &golden.md5);
            assert_ne!(computed, &golden.md5);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(err.to_string(), format!(
        "stored MD5 checksum mismatch: file has {}, computed {}; the file is corrupted or was modified outside MarkBay",
        golden.md5,
        tampered_md5
    ));
    assert!(err.to_string().contains("MD5 checksum mismatch"));

    // Root names are checksummed too.
    let bad_root_name = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["other"]["name"] = json!("Other bookmarks!");
    });
    assert!(matches!(
        rejected(&bad_root_name),
        CodecError::ChecksumMismatch {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        }
    ));

    // Dates and GUIDs are NOT checksummed.
    let non_hashed = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["date_added"] = json!("0");
        doc["roots"]["bookmark_bar"]["children"][0]["guid"] =
            json!("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
    });
    assert_eq!(parse(&non_hashed).computed_checksums(), golden);
}

#[test]
fn rejects_sha256_mismatch_even_when_md5_matches() {
    let golden = expected_chromium();
    let wrong_sha = "f".repeat(64);
    let bad_sha = edit(CHROMIUM_GOLDEN, |doc| {
        doc["checksum_sha256"] = json!(wrong_sha.clone());
    });
    match rejected(&bad_sha) {
        CodecError::ChecksumMismatch {
            algorithm,
            stored,
            computed,
        } => {
            assert_eq!(algorithm, ChecksumAlgorithm::Sha256);
            assert_eq!(stored, wrong_sha);
            assert_eq!(computed, golden.sha256);
        }
        other => panic!("unexpected {other:?}"),
    }

    // When the tree is tampered both digests mismatch; MD5 is reported first.
    let bad_tree = edit(CHROMIUM_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["children"][0]["name"] = json!("changed");
    });
    assert!(matches!(
        rejected(&bad_tree),
        CodecError::ChecksumMismatch {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        }
    ));
}

#[test]
fn rejects_malformed_checksum_spellings() {
    let bad_md5 = [
        String::new(),
        "0".repeat(31),
        "0".repeat(33),
        "g".repeat(32),
        "0123456789ABCDEF0123456789ABCDEF".to_string(),
        " 0123456789abcdef0123456789abcdef".to_string(),
        "0123456789abcdef0123456789abcde ".to_string(),
    ];
    for bad in bad_md5 {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["checksum"] = json!(bad.clone());
        });
        let err = rejected(&input);
        match &err {
            CodecError::InvalidChecksum { algorithm, .. } => {
                assert_eq!(*algorithm, ChecksumAlgorithm::Md5)
            }
            other => panic!("checksum {bad:?}: unexpected {other:?}"),
        }
        assert!(err.to_string().contains("MD5"), "{err}");
    }

    for bad in [
        String::new(),
        "0".repeat(63),
        "0".repeat(65),
        "Z".repeat(64),
        "A".repeat(64),
        " 0".repeat(32),
    ] {
        let input = edit(CHROMIUM_GOLDEN, |doc| {
            doc["checksum_sha256"] = json!(bad.clone());
        });
        let err = rejected(&input);
        match &err {
            CodecError::InvalidChecksum { algorithm, .. } => {
                assert_eq!(*algorithm, ChecksumAlgorithm::Sha256)
            }
            other => panic!("sha {bad:?}: unexpected {other:?}"),
        }
        assert!(err.to_string().contains("SHA-256"), "{err}");
    }

    let missing = edit(SMALL_GOLDEN, |doc| {
        doc.as_object_mut().unwrap().remove("checksum");
    });
    match rejected(&missing) {
        CodecError::MissingField { path, field } => {
            assert_eq!(path, "$");
            assert_eq!(field, "checksum");
        }
        other => panic!("unexpected {other:?}"),
    }

    for bad in [json!(null), json!(42), json!([]), json!({})] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["checksum"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField {
                    field: "checksum",
                    ..
                }
            ),
            "checksum {bad}: {input}"
        );
        let input = edit(CHROMIUM_GOLDEN, |doc| {
            doc["checksum_sha256"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField {
                    field: "checksum_sha256",
                    ..
                }
            ),
            "checksum_sha256 {bad}: {input}"
        );
    }
}

// ---------------------------------------------------------------- identity / shape validation

#[test]
fn rejects_duplicate_ids_across_and_within_roots() {
    // Within one root's children.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][1]["id"] = json!("5");
    });
    match rejected(&dup) {
        CodecError::DuplicateId { id, path, first } => {
            assert_eq!(id, "5");
            assert_eq!(path, "$.roots.bookmark_bar.children[1]");
            assert_eq!(first, "$.roots.bookmark_bar.children[0]");
        }
        other => panic!("unexpected {other:?}"),
    }

    // A root id reused by a descendant in another root.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["other"]["children"][0]["id"] = json!("1");
    });
    match rejected(&dup) {
        CodecError::DuplicateId { id, path, first } => {
            assert_eq!(id, "1");
            assert_eq!(path, "$.roots.other.children[0]");
            assert_eq!(first, "$.roots.bookmark_bar");
        }
        other => panic!("unexpected {other:?}"),
    }

    // Nested duplicate: pre-order makes the parent the first occurrence.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][1]["children"][0]["id"] = json!("6");
    });
    match rejected(&dup) {
        CodecError::DuplicateId { id, path, first } => {
            assert_eq!(id, "6");
            assert_eq!(path, "$.roots.bookmark_bar.children[1].children[0]");
            assert_eq!(first, "$.roots.bookmark_bar.children[1]");
        }
        other => panic!("unexpected {other:?}"),
    }

    // "05" is not a canonical decimal spelling, so it is rejected as an id
    // before uniqueness is considered.
    let leading_zero = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][1]["id"] = json!("05");
    });
    assert!(matches!(
        rejected(&leading_zero),
        CodecError::InvalidId { .. }
    ));
}

#[test]
fn rejects_duplicate_guids_case_insensitively() {
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["other"]["children"][0]["guid"] =
            json!("0f0e0d0c-0b0a-4908-8706-050403020100");
    });
    match rejected(&dup) {
        CodecError::DuplicateGuid { guid, path, first } => {
            assert_eq!(guid, "0f0e0d0c-0b0a-4908-8706-050403020100");
            assert_eq!(path, "$.roots.other.children[0]");
            assert_eq!(first, "$.roots.bookmark_bar.children[0]");
        }
        other => panic!("unexpected {other:?}"),
    }

    // Uppercase spelling of the same UUID is still a duplicate: Chromium
    // compares GUIDs by value, case-insensitively.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["other"]["children"][0]["guid"] =
            json!("0F0E0D0C-0B0A-4908-8706-050403020100");
    });
    let err = rejected(&dup);
    assert!(matches!(err, CodecError::DuplicateGuid { .. }), "{err:?}");

    // A root GUID reused by a node in another root is caught during the
    // pre-order walk: bookmark_bar, other (root + its child), synced.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["other"]["children"][0]["guid"] =
            json!("4cf2e351-0e85-532b-bb37-df045d8f8d0f");
    });
    match rejected(&dup) {
        CodecError::DuplicateGuid { guid, path, first } => {
            assert_eq!(guid, "4cf2e351-0e85-532b-bb37-df045d8f8d0f");
            assert_eq!(path, "$.roots.synced");
            assert_eq!(first, "$.roots.other.children[0]");
        }
        other => panic!("unexpected {other:?}"),
    }

    // Duplicate root GUIDs are rejected as well.
    let dup = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["synced"]["guid"] = json!("82b081ec-3dd3-529c-8475-ab6c344590dd");
    });
    match rejected(&dup) {
        CodecError::DuplicateGuid { path, first, .. } => {
            assert_eq!(path, "$.roots.synced");
            assert_eq!(first, "$.roots.other");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rejects_invalid_or_non_string_ids() {
    for bad in [
        json!(5),
        json!(5.0),
        json!(null),
        json!(true),
        json!([]),
        json!({}),
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["id"] = bad.clone();
        });
        match rejected(&input) {
            CodecError::InvalidId { path, detail } => {
                assert_eq!(path, "$.roots.bookmark_bar.children[0]");
                assert!(detail.contains("expected a decimal string id"), "{detail}");
                assert!(
                    detail.contains("Chromium stores ids as strings"),
                    "{detail}"
                );
            }
            other => panic!("id {bad}: unexpected {other:?}"),
        }
    }

    for bad in [
        "",
        "0",
        "-1",
        "+1",
        " 1",
        "1 ",
        "01",
        "00",
        "1.0",
        "1e3",
        "abc",
        "0x10",
        "1_000",
        "١",
        "１",
        "99999999999999999999999999999999",
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["id"] = json!(bad);
        });
        let err = rejected(&input);
        assert!(
            matches!(err, CodecError::InvalidId { ref path, .. } if path == "$.roots.bookmark_bar.children[0]"),
            "id {bad:?}: {err:?}"
        );
    }

    // Missing id, on a link and on a root.
    let missing = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap()
            .remove("id");
    });
    match rejected(&missing) {
        CodecError::MissingField { path, field } => {
            assert_eq!(field, "id");
            assert_eq!(path, "$.roots.bookmark_bar.children[0]");
        }
        other => panic!("unexpected {other:?}"),
    }
    let missing_root_id = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["synced"].as_object_mut().unwrap().remove("id");
    });
    match rejected(&missing_root_id) {
        CodecError::MissingField { path, field } => {
            assert_eq!(field, "id");
            assert_eq!(path, "$.roots.synced");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rejects_invalid_or_non_string_guids() {
    for bad in [json!(5), json!(null), json!(true), json!({})] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["guid"] = bad.clone();
        });
        match rejected(&input) {
            CodecError::InvalidGuid { path, detail } => {
                assert_eq!(path, "$.roots.bookmark_bar.children[0]");
                assert!(detail.contains("expected a string"), "{detail}");
            }
            other => panic!("guid {bad}: unexpected {other:?}"),
        }
    }

    for bad in [
        "",
        "not-a-uuid",
        "0f0e0d0c0b0a49088706050403020100", // simple form (no hyphens)
        "{0f0e0d0c-0b0a-4908-8706-050403020100}", // braced
        "urn:uuid:0f0e0d0c-0b0a-4908-8706-050403020100", // URN
        "0f0e0d0c-0b0a-4908-8706-05040302010", // too short
        "0f0e0d0c-0b0a-4908-8706-0504030201000", // too long
        "0f0e0d0c-0b0a-4908-8706-05040302010g", // non-hex
        "0f0e0d0c_0b0a_4908_8706_050403020100", // underscores
        "0f0e0d0c-0b0a-4908-8706-0504030201 0", // space
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["guid"] = json!(bad);
        });
        let err = rejected(&input);
        assert!(
            matches!(err, CodecError::InvalidGuid { ref path, .. } if path == "$.roots.bookmark_bar.children[0]"),
            "guid {bad:?}: {err:?}"
        );
    }

    let missing = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap()
            .remove("guid");
    });
    match rejected(&missing) {
        CodecError::MissingField { path, field } => {
            assert_eq!(field, "guid");
            assert_eq!(path, "$.roots.bookmark_bar.children[0]");
        }
        other => panic!("unexpected {other:?}"),
    }

    let bad_root = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["synced"]["guid"] = json!("bad");
    });
    match rejected(&bad_root) {
        CodecError::InvalidGuid { path, .. } => assert_eq!(path, "$.roots.synced"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rejects_inconsistent_node_shapes() {
    // name must be a string and is required (may be empty).
    for bad in [
        json!(42),
        json!(null),
        json!(true),
        json!(["name"]),
        json!({}),
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["name"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField { field: "name", .. }
            ),
            "name {bad}: {input}"
        );
    }
    let input = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
    });
    assert!(matches!(
        rejected(&input),
        CodecError::MissingField { field: "name", .. }
    ));

    let mut empty_name = parse(SMALL_GOLDEN);
    empty_name.roots.other.children[0].name.clear();
    empty_name.refresh_checksums();
    let reparsed = parse(&empty_name.encode_pretty().unwrap());
    assert_eq!(reparsed.roots.other.children[0].name, "");

    // type must be exactly "url" or "folder".
    for bad in [
        json!("separator"),
        json!("URL"),
        json!(""),
        json!(0),
        json!(null),
        json!(["url"]),
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["type"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField { field: "type", .. }
            ),
            "type {bad}: {input}"
        );
    }
    let input = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap()
            .remove("type");
    });
    assert!(matches!(
        rejected(&input),
        CodecError::MissingField { field: "type", .. }
    ));

    // URL nodes: url required and a string; children forbidden (even empty).
    let input = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]
            .as_object_mut()
            .unwrap()
            .remove("url");
    });
    assert!(matches!(
        rejected(&input),
        CodecError::MissingField { field: "url", .. }
    ));
    for bad in [json!(42), json!(null), json!(true), json!({})] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["url"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField { field: "url", .. }
            ),
            "url {bad}: {input}"
        );
    }
    for bad in [
        json!([]),
        json!([{"id": "99"}]),
        json!(null),
        json!("x"),
        json!({}),
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["children"] = bad.clone();
        });
        assert!(
            matches!(rejected(&input), CodecError::InvalidNode { .. }),
            "url children {bad}: {input}"
        );
    }

    // Folders: url forbidden (even null/empty), children required as an array.
    for bad in [json!("https://example.com/"), json!(null), json!("")] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][1]["url"] = bad.clone();
        });
        assert!(
            matches!(rejected(&input), CodecError::InvalidNode { .. }),
            "folder url {bad}: {input}"
        );
    }
    let input = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][1]
            .as_object_mut()
            .unwrap()
            .remove("children");
    });
    assert!(matches!(
        rejected(&input),
        CodecError::MissingField {
            field: "children",
            ..
        }
    ));
    for bad in [json!(null), json!({}), json!("children"), json!(1)] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][1]["children"] = bad.clone();
        });
        assert!(
            matches!(
                rejected(&input),
                CodecError::InvalidField {
                    field: "children",
                    ..
                }
            ),
            "folder children {bad}: {input}"
        );
    }
    for bad in [json!("not a node"), json!(42), json!(null), json!([])] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][1]["children"] = json!([bad.clone()]);
        });
        match rejected(&input) {
            CodecError::InvalidNode { path, .. } => {
                assert_eq!(path, "$.roots.bookmark_bar.children[1].children[0]");
            }
            other => panic!("child {bad}: unexpected {other:?}"),
        }
    }

    // A malformed nested child reports the full path.
    let input = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][1]["children"][0]["id"] = json!(7);
    });
    match rejected(&input) {
        CodecError::InvalidId { path, .. } => {
            assert_eq!(path, "$.roots.bookmark_bar.children[1].children[0]")
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rejects_urls_chromium_would_not_accept() {
    for bad in [
        "",
        "www.example.com",
        "not a url",
        "http://",
        "https://example.com:99999/",
        "https://example.com/\nnewline",
        " https://example.com/",
        "https://example.com/ ",
    ] {
        let input = edit(SMALL_GOLDEN, |doc| {
            doc["roots"]["bookmark_bar"]["children"][0]["url"] = json!(bad);
        });
        let err = rejected(&input);
        assert!(
            matches!(err, CodecError::InvalidNode { ref path, .. } if path == "$.roots.bookmark_bar.children[0]"),
            "url {bad:?}: {err:?}"
        );
        assert!(err.to_string().contains("invalid url"), "{err}");
    }
}

#[test]
fn rejects_wrong_types_for_optional_fields() {
    for field in ["date_added", "date_modified", "date_last_used"] {
        for bad in [json!(123), json!(null), json!(true), json!({}), json!([])] {
            let input = edit(SMALL_GOLDEN, |doc| {
                doc["roots"]["bookmark_bar"]["children"][0][field] = bad.clone();
            });
            let err = rejected(&input);
            assert!(
                matches!(err, CodecError::InvalidField { field: f, .. } if f == field),
                "{field}={bad}: {err:?}"
            );
        }
    }

    for bad in [json!(123), json!(null), json!(true), json!({}), json!([])] {
        let input = edit(CHROMIUM_GOLDEN, |doc| {
            doc["sync_metadata"] = bad.clone();
        });
        let err = rejected(&input);
        assert!(
            matches!(
                err,
                CodecError::InvalidField {
                    field: "sync_metadata",
                    ..
                }
            ),
            "sync_metadata={bad}: {err:?}"
        );
    }

    // Date strings are opaque: anything string-shaped round-trips verbatim and
    // dates are not part of the checksum.
    let odd_dates = edit(SMALL_GOLDEN, |doc| {
        doc["roots"]["bookmark_bar"]["children"][0]["date_added"] =
            json!("not-a-number-but-a-string");
        doc["roots"]["bookmark_bar"]["children"][0]["date_last_used"] = json!("0");
    });
    let file = parse(&odd_dates);
    assert_eq!(
        file.roots.bookmark_bar.children[0].date_added.as_deref(),
        Some("not-a-number-but-a-string")
    );
    assert_eq!(
        file.roots.bookmark_bar.children[0]
            .date_last_used
            .as_deref(),
        Some("0")
    );
    assert_eq!(parse(&file.encode_pretty().unwrap()), file);
}

#[test]
fn rejects_unknown_versions_and_missing_or_invalid_roots() {
    let v2 = edit(SMALL_GOLDEN, |doc| {
        doc["version"] = json!(2);
    });
    assert_eq!(
        rejected(&v2),
        CodecError::UnsupportedVersion {
            found: "2".to_string()
        }
    );

    for version in [json!(0), json!(-1), json!(1_000)] {
        let bad = edit(SMALL_GOLDEN, |doc| {
            doc["version"] = version.clone();
        });
        match rejected(&bad) {
            CodecError::UnsupportedVersion { found } => assert_eq!(found, version.to_string()),
            other => panic!("version {version}: unexpected {other:?}"),
        }
    }

    for version in [json!("1"), json!(1.0), json!(true), json!(null), json!([1])] {
        let bad = edit(SMALL_GOLDEN, |doc| {
            doc["version"] = version.clone();
        });
        let err = rejected(&bad);
        assert!(
            matches!(
                err,
                CodecError::InvalidField {
                    field: "version",
                    ..
                }
            ),
            "version {version}: {err:?}"
        );
    }

    let missing = edit(SMALL_GOLDEN, |doc| {
        doc.as_object_mut().unwrap().remove("version");
    });
    assert!(matches!(
        rejected(&missing),
        CodecError::MissingField {
            field: "version",
            ..
        }
    ));

    let missing_roots = edit(SMALL_GOLDEN, |doc| {
        doc.as_object_mut().unwrap().remove("roots");
    });
    assert!(matches!(
        rejected(&missing_roots),
        CodecError::MissingField { field: "roots", .. }
    ));

    for bad_roots in [json!([]), json!("roots"), json!(null), json!(1)] {
        let bad = edit(SMALL_GOLDEN, |doc| {
            doc["roots"] = bad_roots.clone();
        });
        assert!(
            matches!(
                rejected(&bad),
                CodecError::InvalidField { field: "roots", .. }
            ),
            "roots {bad_roots}: {bad}"
        );
    }

    for root in ["bookmark_bar", "other", "synced"] {
        let missing = edit(SMALL_GOLDEN, |doc| {
            doc["roots"].as_object_mut().unwrap().remove(root);
        });
        match rejected(&missing) {
            CodecError::MissingRoot { root: r } => assert_eq!(r, root),
            other => panic!("root {root} missing: unexpected {other:?}"),
        }
        let bad = edit(SMALL_GOLDEN, |doc| {
            doc["roots"][root] = json!([]);
        });
        let err = rejected(&bad);
        assert!(
            matches!(err, CodecError::InvalidField { field, .. } if field == root),
            "root {root}: {err:?}"
        );
    }

    // A root must be a folder, not a URL node (even a well-formed one).
    let bad_root = edit(SMALL_GOLDEN, |doc| {
        let synced = doc["roots"]["synced"].as_object_mut().unwrap();
        synced.remove("children");
        synced.insert("type".to_string(), json!("url"));
        synced.insert("url".to_string(), json!("https://example.com/"));
    });
    let err = rejected(&bad_root);
    assert!(
        matches!(err, CodecError::InvalidNode { ref path, .. } if path == "$.roots.synced"),
        "{err:?}"
    );
    assert!(err.to_string().contains("must be a folder"), "{err}");
}

#[test]
fn rejects_encrypted_payloads_but_preserves_harmless_unknown_fields() {
    let encrypted = edit(SMALL_GOLDEN, |doc| {
        doc["encrypted"] = json!(true);
    });
    let err = rejected(&encrypted);
    assert!(matches!(err, CodecError::Unsupported(_)), "{err:?}");
    assert!(err.to_string().contains("encrypted"), "{err}");

    let encryption = edit(SMALL_GOLDEN, |doc| {
        doc["encryption"] = json!("AES-256-GCM");
    });
    assert!(matches!(rejected(&encryption), CodecError::Unsupported(_)));

    let ciphertext = r#"{"version": 1, "ciphertext": "AAAA", "kdf": "scrypt"}"#;
    let err = rejected(ciphertext);
    assert!(matches!(err, CodecError::Unsupported(_)), "{err:?}");
    assert!(err.to_string().contains("ciphertext"), "{err}");

    // An untruthy marker is harmless and preserved as an unknown field.
    let marker_false = edit(SMALL_GOLDEN, |doc| {
        doc["encrypted"] = json!(false);
    });
    let file = parse(&marker_false);
    assert_eq!(file.extra["encrypted"], json!(false));
    assert_eq!(parse(&file.encode_pretty().unwrap()), file);

    // Unrelated JSON is rejected structurally, never mistaken for bookmarks.
    let unrelated = r#"{"version": 1, "bookmarks": []}"#;
    assert!(matches!(
        rejected(unrelated),
        CodecError::MissingField { field: "roots", .. }
    ));
    let firefoxish = r#"{"guid": "root________", "title": "", "children": []}"#;
    assert!(matches!(
        rejected(firefoxish),
        CodecError::MissingField {
            field: "version",
            ..
        }
    ));
}

// ---------------------------------------------------------------- model validation / encode

#[test]
fn validate_rejects_reserved_keys_hidden_in_extra_maps() {
    let mut file = parse(SMALL_GOLDEN);
    file.extra.insert("version".to_string(), json!(1));
    let err = file.validate().expect_err("reserved top-level extra");
    assert_eq!(
        err,
        CodecError::ReservedExtra {
            path: "$.extra".to_string(),
            key: "version".to_string(),
        }
    );
    assert!(
        err.to_string().contains("reserved field `version`"),
        "{err}"
    );
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::ReservedExtra { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    file.extra.insert("roots".to_string(), json!({}));
    assert_eq!(
        file.validate().unwrap_err(),
        CodecError::ReservedExtra {
            path: "$.extra".to_string(),
            key: "roots".to_string(),
        }
    );

    let mut file = parse(SMALL_GOLDEN);
    file.extra.insert("checksum_sha256".to_string(), json!("x"));
    assert_eq!(
        file.validate().unwrap_err(),
        CodecError::ReservedExtra {
            path: "$.extra".to_string(),
            key: "checksum_sha256".to_string(),
        }
    );

    let mut file = parse(SMALL_GOLDEN);
    file.roots.extra.insert("other".to_string(), json!({}));
    assert_eq!(
        file.validate().unwrap_err(),
        CodecError::ReservedExtra {
            path: "$.roots.extra".to_string(),
            key: "other".to_string(),
        }
    );

    let mut file = parse(SMALL_GOLDEN);
    file.roots
        .bookmark_bar
        .extra
        .insert("guid".to_string(), json!("x"));
    assert_eq!(
        file.validate().unwrap_err(),
        CodecError::ReservedExtra {
            path: "$.roots.bookmark_bar.extra".to_string(),
            key: "guid".to_string(),
        }
    );

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[1]
        .extra
        .insert("children".to_string(), json!([]));
    assert_eq!(
        file.validate().unwrap_err(),
        CodecError::ReservedExtra {
            path: "$.roots.bookmark_bar.children[1].extra".to_string(),
            key: "children".to_string(),
        }
    );

    // Non-reserved extras in a hand-built model are fine and encoded flattened.
    let mut file = parse(SMALL_GOLDEN);
    file.roots.other.children[0]
        .extra
        .insert("source".to_string(), json!("edge://favorites"));
    file.roots
        .bookmark_bar
        .extra
        .insert("future_root_field".to_string(), json!({"a": 1}));
    let reparsed = parse(&file.encode_pretty().unwrap());
    assert_eq!(
        reparsed.roots.other.children[0].extra["source"],
        json!("edge://favorites")
    );
    assert_eq!(
        reparsed.roots.bookmark_bar.extra["future_root_field"],
        json!({"a": 1})
    );
}

#[test]
fn encode_validates_the_model_before_writing() {
    let mut file = parse(SMALL_GOLDEN);
    file.version = 2;
    assert_eq!(
        file.encode_pretty().unwrap_err(),
        CodecError::UnsupportedVersion {
            found: "2".to_string()
        }
    );

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].id = "01".to_string();
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::InvalidId { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    file.roots.other.children[0].id = "5".to_string();
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::DuplicateId { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].guid = "nope".to_string();
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::InvalidGuid { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    let guid = file.roots.bookmark_bar.children[0].guid.clone();
    file.roots.other.children[0].guid = guid;
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::DuplicateGuid { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].url = None;
    let err = file.encode_pretty().unwrap_err();
    assert!(matches!(err, CodecError::InvalidNode { .. }), "{err:?}");
    assert!(err.to_string().contains("missing its `url`"), "{err}");

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].url = Some("not a url".to_string());
    assert!(matches!(
        file.encode_pretty(),
        Err(CodecError::InvalidNode { .. })
    ));

    let mut file = parse(SMALL_GOLDEN);
    let extra_child = file.roots.bookmark_bar.children[0].clone();
    file.roots.bookmark_bar.children[0]
        .children
        .push(extra_child);
    let err = file.encode_pretty().unwrap_err();
    assert!(matches!(err, CodecError::InvalidNode { .. }));
    assert!(err.to_string().contains("must not have children"), "{err}");

    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[1].url = Some("https://example.com/".to_string());
    let err = file.encode_pretty().unwrap_err();
    assert!(matches!(err, CodecError::InvalidNode { .. }));
    assert!(
        err.to_string()
            .contains("folder node must not have a `url`"),
        "{err}"
    );

    let mut file = parse(SMALL_GOLDEN);
    file.roots.other.kind = NodeKind::Url;
    file.roots.other.url = Some("https://example.com/".to_string());
    file.roots.other.children.clear();
    let err = file.encode_pretty().unwrap_err();
    assert!(matches!(err, CodecError::InvalidNode { .. }));
    assert!(err.to_string().contains("must be a folder"), "{err}");
}

#[test]
fn verify_and_refresh_helpers_track_edits() {
    let mut file = parse(CHROMIUM_GOLDEN);
    file.validate().unwrap();
    file.verify_checksums().unwrap();
    let original = file.computed_checksums();
    assert_eq!(original, expected_chromium());

    // Editing a name keeps the structure valid but invalidates both stored digests.
    file.roots.bookmark_bar.name = "Bookmarks Bar (edited)".to_string();
    file.validate()
        .expect("structure is still valid after an edit");
    match file.verify_checksums() {
        Err(CodecError::ChecksumMismatch {
            algorithm,
            stored,
            computed,
        }) => {
            assert_eq!(algorithm, ChecksumAlgorithm::Md5);
            assert_eq!(stored, original.md5);
            assert_eq!(computed, file.computed_checksums().md5);
            assert_ne!(computed, original.md5);
        }
        other => panic!("unexpected {other:?}"),
    }

    let refreshed = file.refresh_checksums();
    assert_eq!(refreshed, file.computed_checksums());
    assert_eq!(file.checksum, refreshed.md5);
    assert_eq!(
        file.checksum_sha256.as_deref(),
        Some(refreshed.sha256.as_str())
    );
    assert_ne!(refreshed.md5, original.md5);
    assert_ne!(refreshed.sha256, original.sha256);
    file.verify_checksums().expect("refreshed model verifies");
    let reparsed = parse(&file.encode_pretty().unwrap());
    assert_eq!(reparsed, file);

    // `verify_checksums` surfaces malformed spellings and wrong values; plain
    // `validate` deliberately does not look at stored checksums.
    let mut file = parse(SMALL_GOLDEN);
    file.checksum = "not-hex".to_string();
    assert!(matches!(
        file.verify_checksums(),
        Err(CodecError::InvalidChecksum {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        })
    ));
    file.validate()
        .expect("a malformed stored checksum is not a structural problem");
    file.checksum = "0".repeat(32);
    assert!(matches!(
        file.verify_checksums(),
        Err(CodecError::ChecksumMismatch {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        })
    ));
    file.refresh_checksums();
    file.verify_checksums().unwrap();

    // Refreshing an MD5-only model must not add the optional SHA-256.
    let mut file = parse(SMALL_GOLDEN);
    file.refresh_checksums();
    assert_eq!(file.checksum_sha256, None);
}

#[test]
fn encode_ignores_stale_md5_and_recomputes_it() {
    let mut file = parse(SMALL_GOLDEN);
    let before = file.computed_checksums();
    let original_json = file.encode_pretty().unwrap();

    file.roots.bookmark_bar.children[0].name = "Café ☕ (edited)".to_string();
    // Stale but well-formed stored checksum: encode must not copy it.
    file.checksum = "0123456789abcdef0123456789abcdef".to_string();
    assert!(matches!(
        file.verify_checksums(),
        Err(CodecError::ChecksumMismatch {
            algorithm: ChecksumAlgorithm::Md5,
            ..
        })
    ));

    let encoded = file
        .encode_pretty()
        .expect("encode must ignore stale checksums");
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    let current = file.computed_checksums();
    assert_eq!(doc["checksum"].as_str(), Some(current.md5.as_str()));
    assert_ne!(doc["checksum"].as_str(), Some(before.md5.as_str()));
    assert_ne!(
        doc["checksum"].as_str(),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert!(
        doc.get("checksum_sha256").is_none(),
        "optional SHA presence must be preserved (absent here)"
    );
    let reparsed = parse(&encoded);
    assert_eq!(
        reparsed.roots.bookmark_bar.children[0].name,
        "Café ☕ (edited)"
    );
    assert_eq!(reparsed.computed_checksums(), current);
    assert_eq!(reparsed.checksum, current.md5);
    assert_ne!(encoded, original_json);

    // Encoding does not mutate the model; its stored checksum is still stale.
    assert_eq!(file.checksum, "0123456789abcdef0123456789abcdef");
    assert!(matches!(
        file.verify_checksums(),
        Err(CodecError::ChecksumMismatch { .. })
    ));
    let refreshed = file.refresh_checksums();
    assert_eq!(refreshed, current);
    assert_eq!(file.checksum, current.md5);
    file.verify_checksums()
        .expect("refresh_checksums restores verify_checksums");
}

#[test]
fn sha256_is_written_iff_present_and_always_recomputed() {
    // Present: mutate the tree and poison the stored SHA. Both digests are
    // rewritten from the current tree.
    let mut file = parse(CHROMIUM_GOLDEN);
    let old = file.computed_checksums();
    file.roots.bookmark_bar.children[0].children[0].name = "Bookmark Manager v2".to_string();
    file.checksum_sha256 = Some("0".repeat(64));
    let new_expected = file.computed_checksums();
    assert_ne!(new_expected.md5, old.md5);
    assert_ne!(new_expected.sha256, old.sha256);
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(doc["checksum"].as_str(), Some(new_expected.md5.as_str()));
    assert_eq!(
        doc["checksum_sha256"].as_str(),
        Some(new_expected.sha256.as_str())
    );
    let reparsed = parse(&encoded);
    assert_eq!(
        reparsed.checksum_sha256.as_deref(),
        Some(new_expected.sha256.as_str())
    );
    assert_eq!(reparsed.computed_checksums(), new_expected);

    // Absent: changing the tree still does not invent checksum_sha256.
    let mut file = parse(SMALL_GOLDEN);
    file.roots.bookmark_bar.children[0].name = "changed".to_string();
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert!(doc.get("checksum_sha256").is_none());
    assert_eq!(parse(&encoded).checksum_sha256, None);

    // Some("") only signals presence; encode replaces it with the real digest.
    let mut file = parse(SMALL_GOLDEN);
    file.checksum_sha256 = Some(String::new());
    let expected = file.computed_checksums();
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        doc["checksum_sha256"].as_str(),
        Some(expected.sha256.as_str())
    );
    assert_eq!(
        parse(&encoded).checksum_sha256.as_deref(),
        Some(expected.sha256.as_str())
    );

    // Explicitly clearing the field removes it from output, even on a file that
    // arrived with SHA-256.
    let mut file = parse(CHROMIUM_GOLDEN);
    file.checksum_sha256 = None;
    let encoded = file.encode_pretty().unwrap();
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert!(doc.get("checksum_sha256").is_none());
    let reparsed = parse(&encoded);
    assert_eq!(reparsed.checksum_sha256, None);
    assert_eq!(reparsed.computed_checksums(), expected_chromium());
}

#[test]
fn encode_pretty_is_deterministic_utf8_without_bom() {
    let file = parse(CHROMIUM_GOLDEN);
    let encoded = file.encode_pretty().unwrap();

    assert!(!encoded.starts_with('\u{feff}'));
    assert!(!encoded.as_bytes().starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(!encoded.ends_with('\n'));
    assert!(encoded.ends_with('}'));
    assert!(
        encoded.starts_with("{\n  \"checksum\": \""),
        "unexpected prefix: {:?}",
        encoded.chars().take(60).collect::<String>()
    );
    assert!(encoded.contains("\n  \"roots\": {"));
    assert!(encoded.contains("\n    \"bookmark_bar\": {"));
    assert!(encoded.contains("\n      \"children\": ["));
    assert!(encoded.lines().count() > 20);
    let doc: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        doc.as_object().unwrap().len(),
        5,
        "only the five Chromium top-level keys"
    );

    // Deterministic and idempotent.
    assert_eq!(encoded, file.encode_pretty().unwrap());
    let reparsed = parse(&encoded);
    assert_eq!(reparsed.encode_pretty().unwrap(), encoded);

    // Pretty output keeps non-ASCII text as UTF-8 (not ASCII \\u escapes).
    let small = parse(SMALL_GOLDEN).encode_pretty().unwrap();
    assert!(small.contains("Café ☕"));
    assert!(small.contains("工作 / 学习 🚀"));
    assert!(small.contains('\n'));
}

#[test]
fn replace_tree_roundtrips_with_target_roots_metadata_and_checksum_format() {
    use markbay_core::ops::{self, TreeCopy};
    for (from, to) in [
        (SMALL_GOLDEN, CHROMIUM_GOLDEN),
        (CHROMIUM_GOLDEN, SMALL_GOLDEN),
    ] {
        let source = parse(from);
        let mut target = parse(to);
        target
            .roots
            .other
            .extra
            .insert("custom".into(), json!(true));
        target.roots.extra.insert("edge".into(), json!(123));
        target.extra.insert("target".into(), json!(42));
        if to == SMALL_GOLDEN {
            target.checksum_sha256 = Some(target.computed_checksums().sha256);
        }
        let original = target.clone();
        let max = ops::max_node_id(&original);
        let expected = TreeCopy::Replace.preview(&target, &source);
        let changes = TreeCopy::Replace.apply(&mut target, &source).unwrap();
        assert_eq!(expected, changes);
        let saved = parse(&target.encode_pretty().unwrap());
        assert_eq!(ops::semantic_roots(&saved), ops::semantic_roots(&source));
        assert_eq!(saved.sync_metadata, original.sync_metadata);
        assert_eq!(
            saved.checksum_sha256.is_some(),
            original.checksum_sha256.is_some()
        );
        assert_eq!(saved.extra, original.extra);
        assert_eq!(saved.roots.extra, original.roots.extra);
        for (new, old) in saved
            .roots_in_order()
            .into_iter()
            .zip(original.roots_in_order())
        {
            assert_eq!(
                (&new.name, &new.guid, &new.id, &new.extra),
                (&old.name, &old.guid, &old.id, &old.extra)
            );
        }
        ops::walk_nodes(&saved, |n| {
            if !ops::is_root_id(&saved, &n.id) {
                assert!(n.id.parse::<u64>().unwrap() > max);
                ops::walk_nodes(&source, |src| assert_ne!(src.guid, n.guid));
            }
        });
        let mut again = saved.clone();
        assert_eq!(
            TreeCopy::Replace.apply(&mut again, &source).unwrap(),
            ops::TreeChanges::default()
        );
        assert_eq!(again, saved);
    }
}
