//! Structured context preview: selection, budget, attachments, and loss.
//!
//! This module never starts a command. It renders the selected revision into
//! the text a rebuild would send, reports the mode native resume would use,
//! and lists what the projection cannot carry (attachment payloads, side
//! effects, provider state).

use anyhow::{bail, Result};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    attachments_json, cost_json, estimate_tokens, item_estimate, load_revision, preview_text,
    reference_of, render_item, resolve_runtime, select_items, AttachmentPolicy, LoadedRevision,
    RawAttachment, RuntimeChoice, RuntimeMode, RuntimeResolution, SelectionItem, REBUILD_PREAMBLE,
};
use crate::studio::parse_request;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextRequest {
    #[serde(rename = "op")]
    _op: String,
    source: Option<String>,
    revision: Option<String>,
    runtime: Option<RuntimeChoice>,
    provider: Option<String>,
    model: Option<String>,
    selection: Option<Vec<SelectionItem>>,
    budget_tokens: Option<u64>,
    attachments: Option<AttachmentPolicy>,
}

pub(crate) fn execute(conn: &Connection, request: Value) -> Result<Value> {
    let request: ContextRequest = parse_request(request, "context")?;
    let loaded = load_revision(conn, request.source.as_deref(), request.revision.as_deref())?;
    let resolution = resolve_runtime(
        conn,
        &loaded,
        request.runtime.unwrap_or(RuntimeChoice::Auto),
        request.provider.as_deref(),
        request.selection.as_deref(),
    )?;
    let mut preview = build_preview(
        conn,
        &PreviewInput {
            loaded: &loaded,
            resolution: &resolution,
            selection: request.selection.as_deref(),
            budget_tokens: request.budget_tokens,
            attachments: request.attachments.unwrap_or(AttachmentPolicy::Manifest),
            model: request.model.as_deref(),
            instruction: None,
        },
    )?;
    if let Value::Object(map) = &mut preview {
        map.insert("op".to_string(), json!("context"));
    }
    Ok(preview)
}

pub(crate) struct PreviewInput<'a> {
    pub loaded: &'a LoadedRevision,
    pub resolution: &'a RuntimeResolution,
    pub selection: Option<&'a [SelectionItem]>,
    pub budget_tokens: Option<u64>,
    pub attachments: AttachmentPolicy,
    pub model: Option<&'a str>,
    pub instruction: Option<&'a str>,
}

/// Build the projection shared by `context`, `continue`, `retry`, and
/// `replay`.
///
/// # Errors
///
/// Returns an error when a selected item cannot be rendered, a budget of zero
/// is requested, or the attachment lookup fails.
pub(crate) fn build_preview(conn: &Connection, input: &PreviewInput<'_>) -> Result<Value> {
    if input.budget_tokens == Some(0) {
        bail!("`budget_tokens` must be at least 1");
    }

    let selected = select_items(input.loaded, input.selection)?;
    let refs: Vec<SelectionItem> = selected.iter().map(|item| reference_of(item)).collect();
    let native = input.resolution.mode == RuntimeMode::Native;
    let replay = input.resolution.mode == RuntimeMode::Replay;
    let instruction_tokens = input.instruction.map(estimate_tokens).unwrap_or(0);
    let preamble_tokens = if native || replay {
        0
    } else {
        estimate_tokens(REBUILD_PREAMBLE)
    };
    let limit = input.budget_tokens;
    let mut consumed = preamble_tokens.saturating_add(instruction_tokens);
    let mut rendered: Vec<(SelectionItem, String, Vec<RawAttachment>)> =
        Vec::with_capacity(selected.len());
    let mut dropped: Vec<SelectionItem> = Vec::new();
    let mut truncation = false;

    for (position, item) in selected.iter().enumerate() {
        let rendered_item = render_item(item)?;
        let reference = reference_of(item);
        let estimate = item_estimate(&rendered_item.text);
        if native {
            rendered.push((reference, rendered_item.text, rendered_item.attachments));
            continue;
        }
        if let Some(limit) = limit {
            if consumed.saturating_add(estimate) > limit {
                truncation = true;
                dropped.extend(selected[position..].iter().map(|item| reference_of(item)));
                break;
            }
        }
        consumed = consumed.saturating_add(estimate);
        rendered.push((reference, rendered_item.text, rendered_item.attachments));
    }

    let text = if native {
        None
    } else {
        let body = rendered
            .iter()
            .map(|(_, text, _)| text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if replay {
            Some(body)
        } else {
            let mut prompt = String::from(REBUILD_PREAMBLE);
            if !body.is_empty() {
                prompt.push_str("\n\n");
                prompt.push_str(&body);
            }
            if let Some(instruction) = input.instruction {
                let instruction = instruction.trim();
                if !instruction.is_empty() {
                    prompt.push_str("\n\n");
                    prompt.push_str(instruction);
                }
            }
            Some(prompt)
        }
    };

    let item_total: u64 = rendered
        .iter()
        .map(|(_, text, _)| item_estimate(text))
        .sum();
    let estimated_tokens = if native {
        item_total.saturating_add(instruction_tokens)
    } else {
        consumed
    };

    let mut loss: Vec<String> = Vec::new();
    match input.resolution.mode {
        RuntimeMode::Native => {}
        RuntimeMode::Replay => {
            loss.push("read-only replay: no model is invoked and no command runs".to_string());
            loss.push(
                "tool output is the recorded output; side effects are not performed".to_string(),
            );
            loss.push("unrecorded provider state cannot be reconstructed".to_string());
        }
        RuntimeMode::Rebuild => loss.push(
            "rebuilt context sends archived text only; tool calls are not replayed".to_string(),
        ),
        RuntimeMode::CrossProvider => {
            loss.push(
                "rebuilt context sends archived text only; tool calls are not replayed".to_string(),
            );
            loss.push(format!(
                "target provider `{}` did not author the source session; provider-specific state is unavailable",
                input.resolution.provider.as_deref().unwrap_or("unknown")
            ));
        }
    }

    let raw: Vec<RawAttachment> = rendered
        .iter()
        .flat_map(|(_, _, attachments)| attachments.iter().cloned())
        .collect();
    let mut attachments = Vec::new();
    match input.attachments {
        AttachmentPolicy::Omit => {
            if !raw.is_empty() {
                loss.push("attachment manifest omitted by request".to_string());
            }
        }
        AttachmentPolicy::Manifest => {
            let delivery = if native {
                "provider-native"
            } else {
                "reference-only"
            };
            attachments = attachments_json(conn, &raw, delivery)?;
        }
    }
    let missing = attachments
        .iter()
        .filter(|attachment| attachment.get("blob_present").and_then(Value::as_bool) == Some(false))
        .count();
    if missing > 0 {
        loss.push(format!(
            "{missing} attachment payload(s) are not stored in this archive; only their references are shown"
        ));
    }
    if truncation {
        loss.push(format!(
            "budget dropped {} of {} selected item(s); they are not part of the context",
            dropped.len(),
            refs.len()
        ));
    }

    let notice = if native && input.budget_tokens.is_some() {
        Some(
            "`budget_tokens` is ignored for native resume; provider-side history is not re-sent as archived text"
                .to_string(),
        )
    } else if native {
        Some(
            "native resume loads provider-side history; the archived items are shown for reference only"
                .to_string(),
        )
    } else if truncation {
        Some(format!(
            "context truncated: {} of {} selected item(s) dropped to fit the {} token budget",
            dropped.len(),
            refs.len(),
            limit.unwrap_or_default()
        ))
    } else {
        None
    };

    let items: Vec<Value> = rendered
        .iter()
        .map(|(reference, text, _)| {
            json!({
                "source": reference.source,
                "kind": reference.kind,
                "index": reference.index,
                "estimated_tokens": item_estimate(text),
                "preview": preview_text(text),
            })
        })
        .collect();
    let text_kind = match input.resolution.mode {
        RuntimeMode::Native => None,
        RuntimeMode::Replay => Some("transcript"),
        RuntimeMode::Rebuild | RuntimeMode::CrossProvider => Some("prompt"),
    };

    Ok(json!({
        "source": input.loaded.source.as_str(),
        "revision": input.loaded.revision.as_str(),
        "runtime": {
            "mode": input.resolution.mode.as_str(),
            "provider": input.resolution.provider.as_deref(),
            "reason": input.resolution.reason.as_str(),
        },
        "selection": {
            "item_kind": input.loaded.kind_label(),
            "sources": input.loaded.sources().into_iter().collect::<Vec<_>>(),
            "total": input.loaded.items.len(),
            "selected": refs,
            "included": rendered.len(),
        },
        "budget": {
            "limit_tokens": limit,
            "estimated_tokens": estimated_tokens,
            "truncated": truncation,
            "dropped": dropped,
        },
        "cost": cost_json(estimated_tokens, input.model),
        "attachments": attachments,
        "items": items,
        "text_kind": text_kind,
        "context_text": text,
        "loss": loss,
        "notice": notice,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::{
        execute as run_execute, seed_attachment_session, seed_session, test_connection,
    };
    use super::*;

    #[test]
    fn rebuild_preview_projects_only_the_selection() {
        let conn = test_connection();
        let source = seed_session(
            &conn,
            "claude",
            "preview",
            &["first turn", "second turn", "third turn"],
            true,
        );
        let revision = super::super::store::capture(&conn, &source).expect("valid run fixture");
        let preview = run_execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "runtime": "rebuild",
                "selection": [{ "kind": "event", "index": 2 }],
                "budget_tokens": 1000,
            }),
        )
        .expect("valid run fixture");

        assert_eq!(preview["runtime"]["mode"], "rebuild");
        assert_eq!(preview["revision"], revision);
        assert_eq!(
            preview["selection"]["selected"]
                .as_array()
                .expect("array field")
                .len(),
            1
        );
        assert_eq!(preview["budget"]["truncated"].as_bool(), Some(false));
        let text = preview["context_text"].as_str().expect("text field");
        assert!(text.contains("second turn"));
        assert!(!text.contains("first turn"));
        assert!(
            preview["items"][0]["estimated_tokens"]
                .as_u64()
                .expect("numeric field")
                > 0
        );
    }

    #[test]
    fn budget_truncation_is_reported_with_dropped_positions() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "budget", &["alpha", "beta", "gamma"], true);
        let preview = run_execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "runtime": "rebuild",
                "budget_tokens": 5,
            }),
        )
        .expect("valid run fixture");

        assert_eq!(preview["budget"]["truncated"].as_bool(), Some(true));
        assert_eq!(
            preview["budget"]["dropped"]
                .as_array()
                .expect("array field")
                .len(),
            3
        );
        assert_eq!(preview["selection"]["included"], 0);
        assert!(preview["notice"]
            .as_str()
            .expect("valid run fixture")
            .contains("context truncated"));
        assert!(preview["loss"]
            .as_array()
            .expect("valid run fixture")
            .iter()
            .any(|line| line
                .as_str()
                .expect("text field")
                .contains("budget dropped")));
    }

    #[test]
    fn native_preview_requires_link_and_current_snapshot() {
        let conn = test_connection();
        let linked = seed_session(&conn, "claude", "native-linked", &["hello"], true);
        let preview = run_execute(
            &conn,
            json!({ "op": "context", "source": linked, "runtime": "native" }),
        )
        .expect("valid run fixture");
        assert_eq!(preview["runtime"]["mode"], "native");
        assert!(preview["context_text"].is_null());
        assert_eq!(preview["text_kind"], Value::Null);

        let unlinked = seed_session(&conn, "claude", "native-unlinked", &["hello"], false);
        let error = run_execute(
            &conn,
            json!({ "op": "context", "source": unlinked, "runtime": "native" }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("no native link"));
    }

    #[test]
    fn native_preview_rejects_partial_selection() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "native-partial", &["one", "two"], true);
        let error = run_execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "runtime": "native",
                "selection": [{ "kind": "event", "index": 1 }],
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("complete snapshot"));
    }

    #[test]
    fn auto_reports_why_native_is_unavailable() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "auto-fallback", &["one"], false);
        let preview = run_execute(&conn, json!({ "op": "context", "source": source }))
            .expect("valid run fixture");
        assert_eq!(preview["runtime"]["mode"], "rebuild");
        assert!(preview["runtime"]["reason"]
            .as_str()
            .expect("valid run fixture")
            .contains("native unavailable"));
    }

    #[test]
    fn cross_provider_requires_a_different_target() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "cross-provider", &["one"], true);
        let error = run_execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "runtime": "cross-provider",
                "provider": "claude",
            }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("different from the source provider"));

        let preview = run_execute(
            &conn,
            json!({
                "op": "context",
                "source": source,
                "runtime": "cross-provider",
                "provider": "codex",
            }),
        )
        .expect("valid run fixture");
        assert_eq!(preview["runtime"]["mode"], "cross-provider");
        assert_eq!(preview["runtime"]["provider"], "codex");
        assert!(preview["loss"]
            .as_array()
            .expect("valid run fixture")
            .iter()
            .any(|line| line
                .as_str()
                .expect("text field")
                .contains("did not author")));
    }

    #[test]
    fn attachment_manifest_flags_missing_payloads() {
        let conn = test_connection();
        let source = seed_attachment_session(&conn, "claude", "attachment", "missing-hash");
        let preview = run_execute(
            &conn,
            json!({ "op": "context", "source": source, "runtime": "rebuild" }),
        )
        .expect("valid run fixture");
        let attachment = &preview["attachments"][0];
        assert_eq!(attachment["hash"], "missing-hash");
        assert_eq!(attachment["delivery"], "reference-only");
        assert_eq!(attachment["blob_present"].as_bool(), Some(false));
        assert!(preview["loss"]
            .as_array()
            .expect("valid run fixture")
            .iter()
            .any(|line| line.as_str().expect("text field").contains("not stored")));
    }

    #[test]
    fn zero_budget_is_rejected() {
        let conn = test_connection();
        let source = seed_session(&conn, "claude", "zero-budget", &["one"], true);
        let error = run_execute(
            &conn,
            json!({ "op": "context", "source": source, "budget_tokens": 0 }),
        )
        .expect_err("invalid run request must fail");
        assert!(format!("{error:#}").contains("at least 1"));
    }
}
