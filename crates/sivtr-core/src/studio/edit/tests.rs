//! Edit kernel tests: parsing, selection semantics, JSON Pointer edits, and
//! the E04 failure cases (duplicates, empty sets, shifted positions, missing
//! paths, cross-source indices, atomic failure).

use serde_json::{json, Value};

use super::*;

fn item(source: &str, revision: &str, index: u64, kind: &str, value: Value) -> Item {
    Item {
        source: source.to_string(),
        revision: revision.to_string(),
        index,
        kind: kind.to_string(),
        record_ref: None,
        value,
    }
}

fn event(source: &str, revision: &str, index: u64, role: &str, text: &str) -> Item {
    item(
        source,
        revision,
        index,
        "event",
        json!({"kind": "message", "role": role, "text": text}),
    )
}

fn selection(count: u64) -> Vec<Item> {
    (1..=count)
        .map(|index| {
            event(
                "claude/s1",
                "rev-1",
                index,
                "assistant",
                &format!("text-{index}"),
            )
        })
        .collect()
}

fn record(source: &str, index: u64, parts: Value) -> Item {
    item(
        source,
        "rev-1",
        index,
        "record",
        json!({
            "schema_version": 7,
            "time": {},
            "title": "record",
            "parts": parts,
        }),
    )
}

fn indices(items: &[Item]) -> Vec<u64> {
    items.iter().map(|item| item.index).collect()
}

fn provenance(items: &[Item]) -> Vec<(String, String, u64, String)> {
    items
        .iter()
        .map(|item| {
            (
                item.source.clone(),
                item.revision.clone(),
                item.index,
                item.kind.clone(),
            )
        })
        .collect()
}

fn value_bytes(item: &Item) -> u64 {
    item.value.to_string().len() as u64
}

fn filtered(items: &[Item], rule: Rule) -> Vec<Item> {
    let mut selected = items.to_vec();
    apply(&mut selected, Edit::Filter { rule }).expect("filter edit");
    selected
}

#[test]
fn edit_parses_keep_exclude_order() {
    assert_eq!(
        Edit::from_json(json!({"action": "keep", "indices": [1, 3]})).expect("keep"),
        Edit::Keep {
            indices: vec![1, 3]
        }
    );
    assert_eq!(
        Edit::from_json(json!({"action": "exclude", "indices": [2]})).expect("exclude"),
        Edit::Exclude { indices: vec![2] }
    );
    assert_eq!(
        Edit::from_json(json!({"action": "order", "indices": [3, 1, 2]})).expect("order"),
        Edit::Order {
            indices: vec![3, 1, 2]
        }
    );
}

#[test]
fn edit_parses_mask_replace_insert_trim_filter() {
    assert_eq!(
        Edit::from_json(json!({"action": "mask", "index": 1, "path": "/text"})).expect("mask"),
        Edit::Mask {
            index: 1,
            path: "/text".to_string()
        }
    );
    assert_eq!(
        Edit::from_json(
            json!({"action": "replace", "index": 2, "path": "/text", "value": "[redacted]"})
        )
        .expect("replace"),
        Edit::Replace {
            index: 2,
            path: "/text".to_string(),
            value: json!("[redacted]"),
        }
    );

    let inserted = event("claude/s2", "rev-9", 1, "user", "hi");
    assert_eq!(
        Edit::from_json(json!({
            "action": "insert",
            "at": 2,
            "items": [inserted.clone()],
        }))
        .expect("insert"),
        Edit::Insert {
            at: 2,
            items: vec![inserted],
        }
    );

    assert_eq!(
        Edit::from_json(json!({"action": "trim", "head": 2})).expect("trim"),
        Edit::Trim {
            from: None,
            to: None,
            head: Some(2),
            tail: None,
        }
    );
    assert_eq!(
        Edit::from_json(json!({
            "action": "filter",
            "rule": {"role": "user", "max_bytes": 64},
        }))
        .expect("filter"),
        Edit::Filter {
            rule: Rule {
                role: Some("user".to_string()),
                max_bytes: Some(64),
                ..Rule::default()
            },
        }
    );
}

#[test]
fn edit_deserializes_through_serde() {
    let edit: Edit =
        serde_json::from_value(json!({"action": "exclude", "indices": [2]})).expect("deserialize");
    assert_eq!(edit, Edit::Exclude { indices: vec![2] });
}

#[test]
fn edit_rejects_unknown_action_and_fields() {
    let error = Edit::from_json(json!({"action": "frobnicate"})).expect_err("unknown action");
    assert!(error.to_string().contains("unknown edit action"));

    let error = Edit::from_json(json!({"action": "keep", "indices": [1], "extra": true}))
        .expect_err("unknown field");
    assert!(error.to_string().contains("unknown field `extra`"));

    let error = Edit::from_json(json!({"indices": [1]})).expect_err("missing action");
    assert!(error.to_string().contains("missing the `action` field"));
}

#[test]
fn edit_rejects_invalid_positions_and_paths() {
    assert!(Edit::from_json(json!({"action": "keep", "indices": [0]})).is_err());
    assert!(Edit::from_json(json!({"action": "keep", "indices": "1"})).is_err());
    assert!(Edit::from_json(json!({"action": "mask", "index": 0, "path": "/text"})).is_err());
    assert!(Edit::from_json(json!({"action": "mask", "index": 1, "path": ""})).is_err());
    assert!(Edit::from_json(json!({"action": "mask", "index": 1, "path": "text"})).is_err());
    assert!(Edit::from_json(json!({"action": "mask", "index": 1, "path": "/a~2"})).is_err());
    assert!(Edit::from_json(json!({"action": "replace", "index": 1, "path": "/text"})).is_err());
    assert!(Edit::from_json(json!({"action": "trim", "from": 2})).is_err());
    assert!(Edit::from_json(json!({"action": "trim", "from": 3, "to": 2})).is_err());
    assert!(Edit::from_json(json!({"action": "trim", "head": 1, "tail": 1})).is_err());
    assert!(Edit::from_json(json!({"action": "insert", "at": 1, "items": "nope"})).is_err());
    assert!(Edit::from_json(json!({
        "action": "insert",
        "at": 1,
        "items": [{
            "source": "claude/s1",
            "revision": "rev-1",
            "index": 1,
            "kind": "event",
            "value": {},
            "extra": true,
        }],
    }))
    .is_err());
}

#[test]
fn replace_accepts_the_root_pointer() {
    assert_eq!(
        Edit::from_json(json!({"action": "replace", "index": 1, "path": "", "value": {}}))
            .expect("root replace"),
        Edit::Replace {
            index: 1,
            path: String::new(),
            value: json!({}),
        }
    );
}

#[test]
fn item_json_round_trip() {
    let original = event("claude/s1", "rev-1", 3, "user", "hello");
    let encoded = serde_json::to_string(&original).expect("serialize item");
    let decoded: Item = serde_json::from_str(&encoded).expect("deserialize item");
    assert_eq!(decoded, original);
}

#[test]
fn keep_retains_named_positions_in_selection_order() {
    let mut items = selection(4);
    apply(
        &mut items,
        Edit::from_json(json!({"action": "keep", "indices": [3, 1]})).expect("edit"),
    )
    .expect("keep");
    assert_eq!(indices(&items), vec![1, 3]);
}

#[test]
fn keep_empty_selection_is_allowed() {
    let mut items = selection(2);
    apply(&mut items, Edit::Keep { indices: vec![] }).expect("keep nothing");
    assert!(items.is_empty());
}

#[test]
fn keep_out_of_range_is_atomic() {
    let mut items = selection(2);
    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Keep {
            indices: vec![1, 3]
        }
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn exclude_drops_positions_and_ignores_repeats() {
    let mut items = selection(4);
    apply(
        &mut items,
        Edit::Exclude {
            indices: vec![2, 2],
        },
    )
    .expect("exclude");
    assert_eq!(indices(&items), vec![1, 3, 4]);
}

#[test]
fn edit_positions_address_the_current_selection() {
    // E04: after a cut, positions shift. The next edit addresses the new
    // selection, never a stale upstream index.
    let mut items = selection(3);
    apply(&mut items, Edit::Exclude { indices: vec![2] }).expect("exclude");
    apply(
        &mut items,
        Edit::Mask {
            index: 2,
            path: "/text".to_string(),
        },
    )
    .expect("mask");
    assert_eq!(items[0].value["text"], json!("text-1"));
    assert_eq!(items[1].value["text"], json!(MASK));
    assert_eq!(items[1].index, 3);
}

#[test]
fn order_permutes_the_selection() {
    let mut items = selection(3);
    apply(
        &mut items,
        Edit::Order {
            indices: vec![3, 1, 2],
        },
    )
    .expect("order");
    assert_eq!(indices(&items), vec![3, 1, 2]);
}

#[test]
fn order_rejects_incomplete_or_repeated_permutations() {
    let mut items = selection(3);
    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Order {
            indices: vec![1, 2]
        }
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Order {
            indices: vec![1, 1, 2]
        }
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Order {
            indices: vec![1, 2, 4]
        }
    )
    .is_err());
    assert_eq!(items, before);

    let mut empty: Vec<Item> = Vec::new();
    apply(&mut empty, Edit::Order { indices: vec![] }).expect("empty order");
}

#[test]
fn mask_replaces_only_its_pointer_target() {
    let mut items = vec![item(
        "codex/s1",
        "rev-1",
        1,
        "event",
        json!({
            "kind": "message",
            "role": "user",
            "text": "secret",
            "meta": {"path": "/home/me", "note": "keep"},
        }),
    )];
    let before = items[0].clone();
    apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/text".to_string(),
        },
    )
    .expect("mask");
    assert_eq!(items[0].value["text"], json!(MASK));
    assert_eq!(items[0].value["meta"]["note"], json!("keep"));
    assert_eq!(
        provenance(&items),
        provenance(std::slice::from_ref(&before))
    );
}

#[test]
fn mask_honors_pointer_escapes() {
    let mut items = vec![item(
        "codex/s1",
        "rev-1",
        1,
        "event",
        json!({"paths": {"a/b": "one", "c~d": "two"}}),
    )];
    apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/paths/a~1b".to_string(),
        },
    )
    .expect("mask slash");
    apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/paths/c~0d".to_string(),
        },
    )
    .expect("mask tilde");
    assert_eq!(items[0].value["paths"], json!({"a/b": MASK, "c~d": MASK}));
}

#[test]
fn mask_addresses_array_elements() {
    let mut items = vec![record(
        "codex/s1",
        1,
        json!([
            {"seq": 1, "kind": "message", "role": "assistant", "content": {"Text": {"content": "done"}}},
            {"seq": 2, "kind": "action", "id": "a1", "actor": "user", "target": "Shell", "output": [], "status": "completed"},
        ]),
    )];
    apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/parts/0/role".to_string(),
        },
    )
    .expect("mask array element");
    assert_eq!(items[0].value["parts"][0]["role"], json!(MASK));

    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/parts/00/role".to_string(),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/parts/-".to_string(),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: String::new(),
        },
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn mask_and_replace_fail_atomically_on_missing_paths() {
    let mut items = selection(2);
    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/missing".to_string(),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Replace {
            index: 2,
            path: "/missing".to_string(),
            value: json!("x"),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/text/0".to_string(),
        },
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn replace_sets_nested_values_and_the_root() {
    let mut items = vec![item(
        "codex/s1",
        "rev-1",
        1,
        "event",
        json!({"kind": "message", "role": "user", "text": "secret"}),
    )];
    let before = items[0].clone();
    apply(
        &mut items,
        Edit::Replace {
            index: 1,
            path: "/text".to_string(),
            value: json!("[redacted]"),
        },
    )
    .expect("replace nested");
    assert_eq!(items[0].value["text"], json!("[redacted]"));

    apply(
        &mut items,
        Edit::Replace {
            index: 1,
            path: String::new(),
            value: json!({"kind": "message", "role": "user", "text": "derived"}),
        },
    )
    .expect("replace root");
    assert_eq!(
        items[0].value,
        json!({"kind": "message", "role": "user", "text": "derived"})
    );
    assert_eq!(
        provenance(&items),
        provenance(std::slice::from_ref(&before))
    );
}

#[test]
fn insert_splices_items_with_provenance() {
    let mut items = selection(2);
    let inserted = event("claude/s2", "rev-9", 9, "user", "injected");
    apply(
        &mut items,
        Edit::Insert {
            at: 2,
            items: vec![inserted.clone()],
        },
    )
    .expect("insert");
    assert_eq!(indices(&items), vec![1, 9, 2]);
    assert_eq!(
        provenance(&items)[1],
        provenance(std::slice::from_ref(&inserted))[0]
    );
}

#[test]
fn insert_appends_after_the_last_position() {
    let mut items = selection(2);
    let inserted = event("claude/s2", "rev-9", 9, "user", "tail");
    apply(
        &mut items,
        Edit::Insert {
            at: 3,
            items: vec![inserted],
        },
    )
    .expect("append");
    assert_eq!(indices(&items), vec![1, 2, 9]);
}

#[test]
fn insert_rejects_invalid_items_and_positions_atomically() {
    let mut items = selection(2);
    let before = items.clone();
    let invalid = item("claude/s2", "rev-9", 1, "turn", json!({}));
    assert!(apply(
        &mut items,
        Edit::Insert {
            at: 1,
            items: vec![invalid]
        }
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Insert {
            at: 4,
            items: vec![]
        }
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Insert {
            at: 0,
            items: vec![event("claude/s2", "rev-9", 1, "user", "x")],
        },
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn trim_keeps_range_head_or_tail() {
    let mut head = selection(4);
    apply(
        &mut head,
        Edit::Trim {
            from: None,
            to: None,
            head: Some(2),
            tail: None,
        },
    )
    .expect("head");
    assert_eq!(indices(&head), vec![1, 2]);

    let mut tail = selection(4);
    apply(
        &mut tail,
        Edit::Trim {
            from: None,
            to: None,
            head: None,
            tail: Some(2),
        },
    )
    .expect("tail");
    assert_eq!(indices(&tail), vec![3, 4]);

    let mut range = selection(4);
    apply(
        &mut range,
        Edit::Trim {
            from: Some(2),
            to: Some(3),
            head: None,
            tail: None,
        },
    )
    .expect("range");
    assert_eq!(indices(&range), vec![2, 3]);
}

#[test]
fn trim_zero_head_or_tail_empties_the_selection() {
    for trim in [
        Edit::Trim {
            from: None,
            to: None,
            head: Some(0),
            tail: None,
        },
        Edit::Trim {
            from: None,
            to: None,
            head: None,
            tail: Some(0),
        },
    ] {
        let mut items = selection(3);
        apply(&mut items, trim).expect("zero trim");
        assert!(items.is_empty());
    }
}

#[test]
fn trim_rejects_out_of_range_and_mixed_modes() {
    let mut items = selection(2);
    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Trim {
            from: None,
            to: None,
            head: Some(3),
            tail: None,
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Trim {
            from: None,
            to: None,
            head: None,
            tail: Some(3),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Trim {
            from: Some(1),
            to: Some(3),
            head: None,
            tail: None,
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Trim {
            from: Some(1),
            to: Some(2),
            head: Some(1),
            tail: None,
        },
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn filter_matches_structural_fields() {
    let items = vec![
        event("claude/s1", "rev-1", 1, "user", "hello"),
        event("claude/s1", "rev-1", 2, "assistant", "answer"),
        item(
            "claude/s1",
            "rev-1",
            3,
            "event",
            json!({"kind": "tool_call", "call_id": "c1", "name": "shell", "input": {}, "status": "completed"}),
        ),
        record(
            "codex/s2",
            1,
            json!([
                {"seq": 1, "kind": "message", "role": "assistant", "content": {"Text": {"content": "done"}}},
                {"seq": 2, "kind": "action", "id": "a1", "actor": "user", "target": "Shell", "output": [], "status": "failed"},
            ]),
        ),
    ];

    let users = filtered(
        &items,
        Rule {
            role: Some("user".to_string()),
            ..Rule::default()
        },
    );
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].value["text"], json!("hello"));

    let tool_calls = filtered(
        &items,
        Rule {
            part_kind: Some("tool_call".to_string()),
            ..Rule::default()
        },
    );
    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0].index, 3);

    let failed = filtered(
        &items,
        Rule {
            status: Some("failed".to_string()),
            ..Rule::default()
        },
    );
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].source, "codex/s2");
    assert_eq!(failed[0].kind, "record");

    let records = filtered(
        &items,
        Rule {
            kind: Some("record".to_string()),
            ..Rule::default()
        },
    );
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].source, "codex/s2");

    let assistant_events = filtered(
        &items,
        Rule {
            kind: Some("event".to_string()),
            role: Some("assistant".to_string()),
            ..Rule::default()
        },
    );
    assert_eq!(assistant_events.len(), 1);
    assert_eq!(assistant_events[0].index, 2);
}

#[test]
fn filter_size_and_empty_rules() {
    let short = event("claude/s1", "rev-1", 1, "user", "x");
    let long_text = "y".repeat(200);
    let long = event("claude/s1", "rev-1", 2, "user", &long_text);
    let short_bytes = value_bytes(&short);
    let long_bytes = value_bytes(&long);
    assert!(short_bytes < long_bytes);

    let only_long = filtered(
        &[short.clone(), long.clone()],
        Rule {
            min_bytes: Some(long_bytes),
            ..Rule::default()
        },
    );
    assert_eq!(indices(&only_long), vec![2]);

    let only_short = filtered(
        &[short.clone(), long.clone()],
        Rule {
            max_bytes: Some(short_bytes),
            ..Rule::default()
        },
    );
    assert_eq!(indices(&only_short), vec![1]);

    let all = filtered(&[short, long], Rule::default());
    assert_eq!(all.len(), 2);

    let empty: Vec<Item> = Vec::new();
    assert!(filtered(&empty, Rule::default()).is_empty());
}

#[test]
fn filter_rejects_invalid_rules() {
    assert!(Edit::from_json(json!({"action": "filter", "rule": {"kind": "turn"}})).is_err());
    assert!(Edit::from_json(json!({"action": "filter", "rule": {"bogus": 1}})).is_err());
    assert!(Edit::from_json(
        json!({"action": "filter", "rule": {"min_bytes": 10, "max_bytes": 5}})
    )
    .is_err());
    assert!(Edit::from_json(json!({"action": "filter", "rule": {"role": ""}})).is_err());

    let mut items = selection(1);
    let before = items.clone();
    assert!(apply(
        &mut items,
        Edit::Filter {
            rule: Rule {
                kind: Some("turn".to_string()),
                ..Rule::default()
            },
        },
    )
    .is_err());
    assert_eq!(items, before);
}

#[test]
fn edits_never_rewrite_provenance() {
    let original = selection(3);
    let known = provenance(&original);
    let edits = [
        Edit::Keep {
            indices: vec![3, 1],
        },
        Edit::Exclude { indices: vec![2] },
        Edit::Order {
            indices: vec![3, 2, 1],
        },
        Edit::Mask {
            index: 2,
            path: "/text".to_string(),
        },
        Edit::Replace {
            index: 3,
            path: "/text".to_string(),
            value: json!("rewritten"),
        },
    ];
    for edit in edits {
        let mut items = original.clone();
        apply(&mut items, edit).expect("edit");
        assert!(!items.is_empty());
        for item in &items {
            let position = (
                item.source.clone(),
                item.revision.clone(),
                item.index,
                item.kind.clone(),
            );
            assert!(
                known.contains(&position),
                "edit rewrote provenance: {position:?}"
            );
        }
    }
}

#[test]
fn validate_items_rejects_broken_provenance() {
    let mut items = vec![event("claude/s1", "rev-1", 1, "user", "x")];
    items[0].index = 0;
    assert!(apply(&mut items, Edit::Keep { indices: vec![] }).is_err());

    items[0].index = 1;
    items[0].kind = "turn".to_string();
    assert!(apply(&mut items, Edit::Keep { indices: vec![] }).is_err());

    items[0].kind = "event".to_string();
    items[0].source.clear();
    assert!(apply(&mut items, Edit::Keep { indices: vec![] }).is_err());

    items[0].source = "claude/s1".to_string();
    items[0].revision.clear();
    assert!(apply(&mut items, Edit::Keep { indices: vec![] }).is_err());
}

#[test]
fn select_all_and_range_use_one_based_positions() {
    let items = selection(4);
    assert_eq!(select_all(&items).len(), 4);
    assert_eq!(
        indices(&select_range(&items, 2, 3).expect("range")),
        vec![2, 3]
    );
}

#[test]
fn select_range_rejects_bad_bounds() {
    let items = selection(3);
    assert!(select_range(&items, 3, 2).is_err());
    assert!(select_range(&items, 0, 1).is_err());
    assert!(select_range(&items, 1, 4).is_err());
}

#[test]
fn select_indices_preserves_order_and_dedupes_repeats() {
    let items = selection(3);
    let selected = select_indices(&items, &[3, 1, 3]).expect("indices");
    assert_eq!(indices(&selected), vec![3, 1]);
    assert!(select_indices(&items, &[4]).is_err());
}

#[test]
fn select_invert_complements_positions() {
    let items = selection(4);
    let selected = select_invert(&items, &[2, 4]).expect("invert");
    assert_eq!(indices(&selected), vec![1, 3]);
    assert!(select_invert(&items, &[5]).is_err());
}

#[test]
fn split_cuts_at_one_based_boundaries() {
    let items = selection(4);
    let (left, right) = split(&items, 3).expect("split");
    assert_eq!(indices(&left), vec![1, 2]);
    assert_eq!(indices(&right), vec![3, 4]);

    let (left, right) = split(&items, 1).expect("split at start");
    assert!(left.is_empty());
    assert_eq!(indices(&right), vec![1, 2, 3, 4]);

    let (left, right) = split(&items, 5).expect("split at end");
    assert_eq!(indices(&left), vec![1, 2, 3, 4]);
    assert!(right.is_empty());

    assert!(split(&items, 0).is_err());
    assert!(split(&items, 6).is_err());
}

#[test]
fn set_operations_dedup_by_stable_position() {
    let a = event("claude/a", "rev-1", 1, "user", "x");
    let a_again = event("claude/a", "rev-1", 1, "user", "x");
    let a_next = event("claude/a", "rev-2", 1, "user", "x");
    let a_second = event("claude/a", "rev-1", 2, "user", "y");
    let b = event("claude/b", "rev-1", 1, "user", "z");

    let merged = union(&[a.clone(), a_second.clone()], &[a_again, a_next.clone()]);
    assert_eq!(merged.len(), 3);
    assert_eq!(indices(&merged), vec![1, 2, 1]);
    assert_eq!(merged[2].revision, "rev-2");

    // Same original index in another source is a different position.
    assert_eq!(
        union(std::slice::from_ref(&a), std::slice::from_ref(&b)).len(),
        2
    );

    let shared = intersect(&[a.clone(), b.clone()], &[b.clone(), a_next]);
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].source, "claude/b");

    let only_left = difference(&[a, b.clone()], &[b]);
    assert_eq!(only_left.len(), 1);
    assert_eq!(only_left[0].source, "claude/a");
}

#[test]
fn set_operations_keep_left_order() {
    let one = event("claude/a", "rev-1", 1, "user", "1");
    let two = event("claude/a", "rev-1", 2, "user", "2");
    let three = event("claude/a", "rev-1", 3, "user", "3");
    let left = vec![three.clone(), one.clone()];
    let right = vec![two.clone(), one.clone()];

    assert_eq!(indices(&union(&left, &right)), vec![3, 1, 2]);
    assert_eq!(indices(&intersect(&left, &right)), vec![1]);
    assert_eq!(indices(&difference(&left, &right)), vec![3]);
}

#[test]
fn concat_preserves_order_and_duplicates() {
    let a = event("claude/a", "rev-1", 1, "user", "a");
    let b = event("claude/a", "rev-1", 2, "user", "b");
    let merged = concat(&[vec![a.clone(), b], vec![a.clone()]]);
    assert_eq!(merged.len(), 3);
    assert_eq!(indices(&merged), vec![1, 2, 1]);
    assert_eq!(merged[2], a);

    // A duplicate entry is still addressed by selection position.
    let mut items = merged;
    apply(&mut items, Edit::Exclude { indices: vec![1] }).expect("exclude first copy");
    assert_eq!(items.len(), 2);
    assert_eq!(indices(&items), vec![2, 1]);
    assert_eq!(items[1], a);
}

#[test]
fn apply_all_is_atomic_across_edits() {
    let mut items = selection(3);
    let before = items.clone();
    assert!(apply_all(
        &mut items,
        vec![
            Edit::Exclude { indices: vec![1] },
            Edit::Mask {
                index: 5,
                path: "/text".to_string(),
            },
        ],
    )
    .is_err());
    assert_eq!(items, before);

    apply_all(
        &mut items,
        vec![
            Edit::Exclude { indices: vec![1] },
            Edit::Mask {
                index: 2,
                path: "/text".to_string(),
            },
        ],
    )
    .expect("batch");
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].value["text"], json!(MASK));
}

#[test]
fn empty_selection_operations_are_explicit() {
    let mut items: Vec<Item> = Vec::new();
    apply(&mut items, Edit::Keep { indices: vec![] }).expect("keep empty");
    apply(&mut items, Edit::Exclude { indices: vec![] }).expect("exclude empty");
    apply(&mut items, Edit::Order { indices: vec![] }).expect("order empty");
    apply(
        &mut items,
        Edit::Filter {
            rule: Rule::default(),
        },
    )
    .expect("filter empty");
    apply(
        &mut items,
        Edit::Insert {
            at: 1,
            items: vec![],
        },
    )
    .expect("insert empty");
    apply(
        &mut items,
        Edit::Trim {
            from: None,
            to: None,
            head: Some(0),
            tail: None,
        },
    )
    .expect("trim head zero");
    apply(
        &mut items,
        Edit::Trim {
            from: None,
            to: None,
            head: None,
            tail: Some(0),
        },
    )
    .expect("trim tail zero");

    assert!(apply(
        &mut items,
        Edit::Mask {
            index: 1,
            path: "/text".to_string(),
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Replace {
            index: 1,
            path: "/text".to_string(),
            value: Value::Null,
        },
    )
    .is_err());
    assert!(apply(
        &mut items,
        Edit::Trim {
            from: Some(1),
            to: Some(1),
            head: None,
            tail: None,
        },
    )
    .is_err());
    assert!(select_range(&items, 1, 1).is_err());

    let (left, right) = split(&items, 1).expect("split empty");
    assert!(left.is_empty());
    assert!(right.is_empty());
    assert!(items.is_empty());
}

#[test]
fn record_ref_provenance_survives_edits_and_keeps_part_identity() {
    let mut first = item(
        "claude/s1",
        "rev-1",
        1,
        "record",
        json!({
            "schema_version": 7,
            "work_ref": "session/claude-s1/1/p1",
            "time": {},
            "title": "record",
            "parts": [],
        }),
    );
    first.record_ref = Some("session/claude-s1/1/p1".into());
    let mut second = first.clone();
    second.record_ref = Some("session/claude-s1/1/p2".into());
    second.value["work_ref"] = json!("session/claude-s1/1/p2");
    assert_ne!(first.position(), second.position());
    assert_eq!(
        union(std::slice::from_ref(&first), std::slice::from_ref(&second)).len(),
        2,
        "different part selections keep separate identities"
    );

    let mut edited = vec![first.clone()];
    apply(
        &mut edited,
        Edit::Mask {
            index: 1,
            path: "/work_ref".into(),
        },
    )
    .expect("mask work_ref");
    let edited = &edited[0];
    assert_eq!(edited.record_ref, first.record_ref);
    assert_eq!(edited.position(), first.position());
    assert_eq!(
        intersect(&[first.clone()], std::slice::from_ref(edited)).len(),
        1
    );
    assert_eq!(
        union(&[first.clone()], std::slice::from_ref(edited)).len(),
        1
    );

    let mut replaced = vec![first.clone()];
    apply(
        &mut replaced,
        Edit::Replace {
            index: 1,
            path: String::new(),
            value: json!({"schema_version": 7, "time": {}, "title": "root"}),
        },
    )
    .expect("replace root");
    let replaced = &replaced[0];
    assert_eq!(replaced.position(), first.position());
    assert_eq!(
        intersect(&[first.clone()], std::slice::from_ref(replaced)).len(),
        1
    );
}

#[test]
fn apply_in_place_matches_apply_and_stays_atomic() {
    let original = selection(2);
    let mut in_place = original.clone();
    apply_in_place(
        &mut in_place,
        Edit::Mask {
            index: 1,
            path: "/text".into(),
        },
    )
    .expect("mask in place");
    let mut atomic = original.clone();
    apply(
        &mut atomic,
        Edit::Mask {
            index: 1,
            path: "/text".into(),
        },
    )
    .expect("mask atomic");
    assert_eq!(in_place, atomic);

    let mut unchanged = in_place.clone();
    assert!(apply_in_place(
        &mut unchanged,
        Edit::Replace {
            index: 2,
            path: "/missing".into(),
            value: json!("x"),
        },
    )
    .is_err());
    assert_eq!(unchanged, in_place);
}
