//! Opt-in field hiding and field encryption for frozen revisions.
//!
//! Requests (the key is supplied by the trusted local caller and is never
//! persisted, logged, or returned):
//!
//! ```json
//! {"op":"field_hide","revision":"<hash>","fields":[{"index":1,"path":"/text"}]}
//! {"op":"field_encrypt","revision":"<hash>","fields":[{"index":1,"path":"/text"}],"key":"<64 hex chars>"}
//! {"op":"field_decrypt","revision":"<hash>","fields":[{"index":1,"path":"/text"}],"key":"<64 hex chars>"}
//! ```
//!
//! `index` is the 1-based position in the revision and `path` is a strict
//! RFC 6901 JSON Pointer into that item's value. Every operation saves a new
//! revision; earlier revisions keep the original plaintext. Hiding writes
//! `[hidden]`; encryption writes a `sivtr-field-v1:<hex>` string envelope
//! produced by the existing AES-256-GCM cloud crypto. The envelope stays a
//! JSON string so `SessionEvent` and `WorkRecord` values still deserialize.
//!
//! The AAD binds the item's source, origin revision, original index, kind,
//! record reference, and pointer, so an envelope copied to another item,
//! part selection, or field no longer decrypts with the same key. Identity,
//! discriminators, attachment
//! addresses, enums, and timestamps are rejected. This is not whole-database
//! encryption: older revisions, source session logs, and the archive still
//! hold the plaintext, and no key material is stored here.

use super::{
    decode_hex,
    edit::{self, Item},
    parse_hex_key, store,
};
use anyhow::{bail, ensure, Context, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Placeholder written by `field_hide`.
pub(super) const HIDDEN: &str = "[hidden]";

/// Prefix that marks a string as an encrypted field envelope.
pub(super) const ENVELOPE_PREFIX: &str = "sivtr-field-v1:";

/// Upper bound shared with the edit envelope.
const MAX_FIELDS: usize = 1024;

/// Event roots that carry user content and may be hidden or encrypted.
const EVENT_CONTENT: &[&str] = &[
    "text", "name", "input", "output", "items", "request", "model", "payload",
];

/// Event roots that keep their original value for identity and reindexing.
const EVENT_METADATA: &[&str] = &[
    "kind",
    "event_kind",
    "hash",
    "call_id",
    "role",
    "status",
    "decision",
    "media_type",
    "bytes",
    "at",
];

/// Record roots that keep their original value for identity and timing.
const RECORD_METADATA: &[&str] = &["schema_version", "work_ref", "session", "time", "status"];

/// Part roots that carry user content.
const PART_CONTENT: &[&str] = &["content", "input", "output", "label", "title"];

/// Part roots that keep their original value for identity and structure.
const PART_METADATA: &[&str] = &[
    "seq",
    "occurred_at",
    "kind",
    "role",
    "actor",
    "target",
    "status",
    "exit_code",
    "id",
];

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    #[serde(rename = "field_hide")]
    Hide {
        revision: String,
        fields: Vec<Target>,
    },
    #[serde(rename = "field_encrypt")]
    Encrypt {
        revision: String,
        fields: Vec<Target>,
        key: String,
    },
    #[serde(rename = "field_decrypt")]
    Decrypt {
        revision: String,
        fields: Vec<Target>,
        key: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    index: u64,
    path: String,
}

#[derive(Clone, Copy)]
enum Mode {
    Hide,
    Encrypt,
    Decrypt,
}

/// Execute one field hiding or encryption request.
///
/// # Errors
/// Rejects unknown request fields, protected metadata targets, non-string
/// values, malformed keys, and envelopes bound to another location.
pub fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let action: Action = serde_json::from_value(request).context("invalid field operation")?;
    let (mode, revision, fields, key) = match action {
        Action::Hide { revision, fields } => (Mode::Hide, revision, fields, None),
        Action::Encrypt {
            revision,
            fields,
            key,
        } => (Mode::Encrypt, revision, fields, Some(key)),
        Action::Decrypt {
            revision,
            fields,
            key,
        } => (Mode::Decrypt, revision, fields, Some(key)),
    };
    ensure!(
        !fields.is_empty() && fields.len() <= MAX_FIELDS,
        "field operation requires 1..={MAX_FIELDS} fields"
    );
    let mut seen = BTreeSet::new();
    for target in &fields {
        ensure!(target.index > 0, "field index is 1-based");
        ensure!(
            seen.insert((target.index, target.path.as_str())),
            "duplicate field target at index {} path `{}`",
            target.index,
            target.path
        );
    }
    let key = key
        .as_deref()
        .map(|key| parse_hex_key(key, "field key"))
        .transpose()?;
    let mut items = store::items(conn, &revision)?;
    for target in &fields {
        let position = position(target.index, items.len())?;
        validate_target(&items[position], &target.path)?;
        let aad = field_aad(&items[position], &target.path);
        let current = edit::pointer::resolve_mut(&mut items[position].value, &target.path)?;
        let text = current.as_str().with_context(|| {
            format!(
                "field `{}` at index {} is not a JSON string; only string fields can be hidden or encrypted",
                target.path, target.index
            )
        })?;
        let replacement = match mode {
            Mode::Hide => HIDDEN.to_owned(),
            Mode::Encrypt => {
                let key = key.as_ref().context("field key is required")?;
                encrypt_field(text, key, &aad)?
            }
            Mode::Decrypt => {
                let key = key.as_ref().context("field key is required")?;
                decrypt_field(text, key, &aad)?
            }
        };
        *current = Value::String(replacement);
    }
    for item in &items {
        super::validate_typed_item(item)?;
    }
    let revision = store::save(conn, &items)?;
    Ok(json!({"revision": revision, "items": items}))
}

fn position(index: u64, len: usize) -> Result<usize> {
    let position = usize::try_from(index)
        .ok()
        .and_then(|value| value.checked_sub(1))
        .filter(|position| *position < len);
    position.with_context(|| {
        format!("field index {index} is out of range for a revision of {len} item(s)")
    })
}

/// Reject targets that are identity, attachment addressing, discriminators,
/// enums, or timestamps, and unknown fields.
pub(super) fn validate_target(item: &Item, path: &str) -> Result<()> {
    edit::pointer::validate(path, false)?;
    let tokens = path
        .split('/')
        .skip(1)
        .map(edit::pointer::unescape)
        .collect::<Result<Vec<_>>>()?;
    let root = tokens.first().context("field path must address a field")?;
    match item.kind.as_str() {
        "event" => {
            ensure!(
                !EVENT_METADATA.contains(&root.as_str()),
                "event field `{root}` is protected metadata and cannot be modified"
            );
            ensure!(
                EVENT_CONTENT.contains(&root.as_str()),
                "unknown event field `{root}` does not resolve"
            );
            Ok(())
        }
        "record" => {
            ensure!(
                !RECORD_METADATA.contains(&root.as_str()),
                "record field `{root}` is protected metadata and cannot be modified"
            );
            match root.as_str() {
                "title" | "cwd" => ensure!(
                    tokens.len() == 1,
                    "`{root}` is a leaf field; deeper JSON Pointers are not allowed"
                ),
                "parts" => {
                    ensure!(
                        tokens.len() >= 3,
                        "`parts` targets must address one part field"
                    );
                    let field = &tokens[2];
                    ensure!(
                        !PART_METADATA.contains(&field.as_str()),
                        "part field `{field}` is protected metadata and cannot be modified"
                    );
                    ensure!(
                        PART_CONTENT.contains(&field.as_str()),
                        "unknown part field `{field}`"
                    );
                }
                other => bail!("unknown record field `{other}`"),
            }
            Ok(())
        }
        other => bail!("unknown item kind `{other}`"),
    }
}

fn field_aad(item: &Item, path: &str) -> String {
    format!(
        "sivtr-field-v1:{}",
        json!([
            &item.source,
            &item.revision,
            item.index,
            &item.kind,
            item.record_ref.as_deref(),
            path
        ])
    )
}

fn is_encrypted_envelope(value: &str) -> bool {
    let Some(encoded) = value.strip_prefix(ENVELOPE_PREFIX) else {
        return false;
    };
    let Ok(bytes) = decode_hex(encoded) else {
        return false;
    };
    bytes.len() >= crate::cloud::ENVELOPE_HEADER_BYTES + crate::cloud::TAG_BYTES
        && bytes.starts_with(crate::cloud::ENVELOPE_MAGIC)
        && bytes[8] == crate::cloud::SCHEMA_VERSION as u8
}

fn encrypt_field(plaintext: &str, key: &[u8; 32], aad: &str) -> Result<String> {
    ensure!(
        !is_encrypted_envelope(plaintext),
        "field is already encrypted"
    );
    let envelope =
        crate::cloud::encrypt(plaintext.as_bytes(), key, aad).context("field encryption failed")?;
    Ok(format!(
        "{ENVELOPE_PREFIX}{}",
        crate::cloud::hex_digest(&envelope)
    ))
}

fn decrypt_field(envelope: &str, key: &[u8; 32], aad: &str) -> Result<String> {
    let encoded = envelope
        .strip_prefix(ENVELOPE_PREFIX)
        .context("field does not hold an encrypted envelope")?;
    let bytes = decode_hex(encoded).context("encrypted field envelope is malformed")?;
    let plaintext = crate::cloud::decrypt(&bytes, key, aad).context("field decryption failed")?;
    String::from_utf8(plaintext).context("encrypted field is not valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::{execute, ENVELOPE_PREFIX, HIDDEN};
    use crate::archive::{schema, session_store, SessionOrigin};
    use crate::record::MessageRole;
    use crate::session::{Session, SessionId};
    use crate::studio::{
        edit::{apply, Edit, Item},
        store,
    };
    use rusqlite::Connection;
    use serde_json::{json, Value};

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

    fn fixture() -> (Connection, String) {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        store::init(&conn).expect("studio tables");
        let items = vec![
            Item {
                source: "demo".into(),
                revision: "origin-demo".into(),
                index: 1,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "user", "text": "question", "at": null}),
            },
            Item {
                source: "demo".into(),
                revision: "origin-demo".into(),
                index: 2,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "message", "role": "assistant", "text": "answer", "at": null}),
            },
            Item {
                source: "demo".into(),
                revision: "origin-demo".into(),
                index: 3,
                kind: "event".into(),
                record_ref: None,
                value: json!({"kind": "attachment", "media_type": "image/png", "name": "shot.png", "hash": "deadbeef", "bytes": 4}),
            },
            Item {
                source: "records".into(),
                revision: "origin-records".into(),
                index: 1,
                kind: "record".into(),
                record_ref: Some("session/demo/1".into()),
                value: json!({
                    "schema_version": 1,
                    "work_ref": "session/demo/1",
                    "session": {"canonical_id": "demo", "path": "demo.jsonl"},
                    "cwd": "/tmp/project",
                    "time": {"started_at": "2026-01-01T00:00:00Z"},
                    "title": "Record",
                    "parts": [{"seq": 1, "kind": "message", "role": "user", "content": {"Text": {"content": "hello body"}}}]
                }),
            },
        ];
        let revision = store::save(&conn, &items).expect("seed revision");
        (conn, revision)
    }

    fn request(op: &str, revision: &str, fields: Value, key: Option<&str>) -> Value {
        let mut request = json!({"op": op, "revision": revision, "fields": fields});
        if let Some(key) = key {
            request["key"] = json!(key);
        }
        request
    }

    #[test]
    fn hide_writes_a_new_revision_without_touching_history() {
        let (conn, base) = fixture();
        let hidden = execute(
            &conn,
            request(
                "field_hide",
                &base,
                json!([{"index": 1, "path": "/text"}]),
                None,
            ),
        )
        .expect("hide");
        assert_eq!(hidden["items"][0]["value"]["text"], HIDDEN);
        assert_ne!(hidden["revision"].as_str(), Some(base.as_str()));
        let old = store::items(&conn, &base).expect("old revision");
        assert_eq!(old[0].value["text"], "question");
        assert_eq!(old[0].value["role"], "user");
    }

    #[test]
    fn encrypted_text_round_trips_without_persisting_the_key() {
        let (conn, base) = fixture();
        let encrypted = execute(
            &conn,
            request(
                "field_encrypt",
                &base,
                json!([{"index": 2, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .expect("encrypt");
        let envelope = encrypted["items"][1]["value"]["text"]
            .as_str()
            .expect("envelope")
            .to_owned();
        assert!(envelope.starts_with(ENVELOPE_PREFIX));
        assert!(!envelope.contains(KEY));
        assert!(!encrypted.to_string().contains(KEY));

        let mut stmt = conn
            .prepare("SELECT payload FROM studio.cells")
            .expect("cells");
        let payloads = stmt
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .expect("query")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("payloads");
        assert!(payloads.iter().all(|payload| !payload
            .windows(KEY.len())
            .any(|window| window == KEY.as_bytes())));

        let revision = encrypted["revision"].as_str().expect("revision");
        let decrypted = execute(
            &conn,
            request(
                "field_decrypt",
                revision,
                json!([{"index": 2, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .expect("decrypt");
        assert_eq!(decrypted["items"][1]["value"]["text"], "answer");
        // Restoring the original content reproduces the original revision.
        assert_eq!(decrypted["revision"].as_str(), Some(base.as_str()));
        assert!(execute(
            &conn,
            request(
                "field_decrypt",
                &base,
                json!([{"index": 1, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .is_err());
    }

    #[test]
    fn envelope_does_not_decrypt_from_another_location() {
        let (conn, base) = fixture();
        let encrypted = execute(
            &conn,
            request(
                "field_encrypt",
                &base,
                json!([{"index": 2, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .expect("encrypt");
        let revision = encrypted["revision"].as_str().expect("revision");
        let mut items = store::items(&conn, revision).expect("items");
        let envelope = items[1].value["text"].clone();
        apply(
            &mut items,
            Edit::Replace {
                index: 1,
                path: "/text".into(),
                value: envelope,
            },
        )
        .expect("move envelope");
        let moved = store::save(&conn, &items).expect("save moved envelope");
        let error = execute(
            &conn,
            request(
                "field_decrypt",
                &moved,
                json!([{"index": 1, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .expect_err("AAD must bind the original index");
        assert!(error.to_string().contains("decryption"), "{error}");
    }

    #[test]
    fn wrong_key_fails_without_echoing_it() {
        let (conn, base) = fixture();
        let encrypted = execute(
            &conn,
            request(
                "field_encrypt",
                &base,
                json!([{"index": 1, "path": "/text"}]),
                Some(KEY),
            ),
        )
        .expect("encrypt");
        let wrong = "ff".repeat(32);
        let error = execute(
            &conn,
            request(
                "field_decrypt",
                encrypted["revision"].as_str().expect("revision"),
                json!([{"index": 1, "path": "/text"}]),
                Some(wrong.as_str()),
            ),
        )
        .expect_err("wrong key");
        assert!(error.to_string().contains("decryption"), "{error}");
        assert!(!error.to_string().contains(wrong.as_str()));
        assert!(!error.to_string().contains(KEY));
    }

    #[test]
    fn identity_metadata_and_unknown_fields_are_rejected() {
        let (conn, base) = fixture();
        for (index, path) in [
            (1, "/role"),
            (3, "/hash"),
            (3, "/media_type"),
            (4, "/work_ref"),
            (4, "/session/path"),
            (4, "/parts/0/role"),
            (4, "/parts/0/seq"),
        ] {
            let error = execute(
                &conn,
                request(
                    "field_hide",
                    &base,
                    json!([{"index": index, "path": path}]),
                    None,
                ),
            )
            .expect_err(path);
            assert!(
                error.to_string().contains("protected metadata"),
                "{path}: {error}"
            );
        }

        let error = execute(
            &conn,
            json!({"op": "field_hide", "revision": base, "fields": [{"index": 1, "path": "/text"}], "key": KEY}),
        )
        .expect_err("hide takes no key");
        assert!(error.to_string().contains("invalid field operation"));

        let error = execute(
            &conn,
            json!({"op": "field_hide", "revision": base, "fields": [{"index": 1, "path": "/text"}], "extra": true}),
        )
        .expect_err("unknown request field");
        assert!(error.to_string().contains("invalid field operation"));

        let error = execute(&conn, request("field_hide", &base, json!([]), None))
            .expect_err("empty fields");
        assert!(error.to_string().contains("1..=1024"), "{error}");

        let error = execute(
            &conn,
            request(
                "field_hide",
                &base,
                json!([{"index": 1, "path": "/missing"}]),
                None,
            ),
        )
        .expect_err("missing path");
        assert!(error.to_string().contains("does not resolve"), "{error}");
    }

    #[test]
    fn record_text_fields_stay_selectable_and_deserializable() {
        let (conn, base) = fixture();
        let hidden = execute(
            &conn,
            request(
                "field_hide",
                &base,
                json!([
                    {"index": 4, "path": "/title"},
                    {"index": 4, "path": "/cwd"},
                    {"index": 4, "path": "/parts/0/content/Text/content"}
                ]),
                None,
            ),
        )
        .expect("hide record content");
        assert_eq!(hidden["items"][3]["value"]["title"], HIDDEN);
        assert_eq!(hidden["items"][3]["value"]["cwd"], HIDDEN);
        assert_eq!(
            hidden["items"][3]["value"]["parts"][0]["content"]["Text"]["content"],
            HIDDEN
        );

        let encrypted = execute(
            &conn,
            request(
                "field_encrypt",
                hidden["revision"].as_str().expect("revision"),
                json!([
                    {"index": 4, "path": "/title"},
                    {"index": 4, "path": "/parts/0/content/Text/content"}
                ]),
                Some(KEY),
            ),
        )
        .expect("encrypt record content");
        let record: crate::record::WorkRecord =
            serde_json::from_value(encrypted["items"][3]["value"].clone())
                .expect("encrypted record still deserializes");
        assert!(record.title.starts_with(ENVELOPE_PREFIX));
    }

    #[test]
    fn encrypted_record_fields_bind_part_selection_and_survive_value_edits() {
        let conn = Connection::open_in_memory().expect("in-memory archive");
        schema::init_schema(&conn).expect("schema");
        let mut record = crate::test_fixtures::terminal_record("parts", 1, "parts", "unused");
        record.parts = vec![
            crate::test_fixtures::message_part(1, MessageRole::User, "first secret"),
            crate::test_fixtures::message_part(2, MessageRole::Assistant, "second secret"),
        ];
        let session = Session::from_records(
            SessionId::new("parts").expect("session id"),
            "claude",
            vec![record],
        );
        let canonical = session_store::ingest(&conn, &session, None, SessionOrigin::Import)
            .expect("seed captured")
            .to_string();
        let select = |part: &str| {
            crate::studio::execute(
                &conn,
                json!({"op": "selection", "refs": [format!("session/{canonical}/1/{part}")]}),
            )
            .expect("selection")
        };
        let path = "/parts/0/content/Text/content";
        let first = select("p1");
        assert_eq!(
            first["items"][0]["record_ref"],
            format!("session/{canonical}/1/p1")
        );
        let first_revision = first["revision"]
            .as_str()
            .expect("first revision")
            .to_owned();
        let encrypted = execute(
            &conn,
            request(
                "field_encrypt",
                &first_revision,
                json!([{"index": 1, "path": path}]),
                Some(KEY),
            ),
        )
        .expect("encrypt part 1");
        let envelope =
            encrypted["items"][0]["value"]["parts"][0]["content"]["Text"]["content"].clone();
        assert!(envelope
            .as_str()
            .is_some_and(|value| value.starts_with(ENVELOPE_PREFIX)));
        let encrypted_revision = encrypted["revision"]
            .as_str()
            .expect("encrypted revision")
            .to_owned();

        // Changing another value on the same record keeps the AAD stable.
        let edited = crate::studio::execute(
            &conn,
            json!({
                "op": "edit",
                "revision": encrypted_revision,
                "edits": [{"action": "replace", "index": 1, "path": "/title", "value": "changed"}]
            }),
        )
        .expect("edit another value");
        let decrypted = execute(
            &conn,
            request(
                "field_decrypt",
                edited["revision"].as_str().expect("edited revision"),
                json!([{"index": 1, "path": path}]),
                Some(KEY),
            ),
        )
        .expect("value changes keep the envelope decryptable");
        assert_eq!(
            decrypted["items"][0]["value"]["parts"][0]["content"]["Text"]["content"],
            "first secret"
        );

        // The same record selected as p2 has the same origin source, revision,
        // index, kind, and pointer, but a different immutable record_ref.
        let second = select("p2");
        assert_eq!(
            second["items"][0]["record_ref"],
            format!("session/{canonical}/1/p2")
        );
        let second_revision = second["revision"].as_str().expect("p2 revision");
        let mut items = store::items(&conn, second_revision).expect("p2 items");
        assert_eq!(items[0].revision, first["items"][0]["revision"]);
        apply(
            &mut items,
            Edit::Replace {
                index: 1,
                path: path.into(),
                value: envelope,
            },
        )
        .expect("move envelope into p2 selection");
        let moved = store::save(&conn, &items).expect("save moved envelope");
        let error = execute(
            &conn,
            request(
                "field_decrypt",
                &moved,
                json!([{"index": 1, "path": path}]),
                Some(KEY),
            ),
        )
        .expect_err("AAD must bind the part selection record_ref");
        assert!(error.to_string().contains("decryption"), "{error}");
    }

    #[test]
    fn plaintext_with_the_envelope_prefix_can_be_encrypted() {
        let (conn, base) = fixture();
        for literal in ["sivtr-field-v1: example", "sivtr-field-v1: deadbeef"] {
            let mut items = store::items(&conn, &base).expect("items");
            apply(
                &mut items,
                Edit::Replace {
                    index: 1,
                    path: "/text".into(),
                    value: json!(literal),
                },
            )
            .expect("seed literal");
            let seeded = store::save(&conn, &items).expect("save literal");
            let encrypted = execute(
                &conn,
                request(
                    "field_encrypt",
                    &seeded,
                    json!([{"index": 1, "path": "/text"}]),
                    Some(KEY),
                ),
            )
            .expect("literal text with the prefix is not an envelope");
            let envelope = encrypted["items"][0]["value"]["text"]
                .as_str()
                .expect("envelope");
            assert!(envelope.starts_with(ENVELOPE_PREFIX));
            assert_ne!(envelope, literal);
            let decrypted = execute(
                &conn,
                request(
                    "field_decrypt",
                    encrypted["revision"].as_str().expect("revision"),
                    json!([{"index": 1, "path": "/text"}]),
                    Some(KEY),
                ),
            )
            .expect("decrypt literal");
            assert_eq!(decrypted["items"][0]["value"]["text"], literal);

            let error = execute(
                &conn,
                request(
                    "field_encrypt",
                    encrypted["revision"].as_str().expect("revision"),
                    json!([{"index": 1, "path": "/text"}]),
                    Some(KEY),
                ),
            )
            .expect_err("existing envelope must be rejected");
            assert!(error.to_string().contains("already encrypted"), "{error}");
        }
    }
}
