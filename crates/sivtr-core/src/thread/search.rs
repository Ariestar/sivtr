//! Offline search over Thread head Turns with Thread/Version/Turn refs and
//! provenance facets.

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

use crate::record::{WorkRecord, WorkRef};
use crate::session::SessionEvent;

use super::ops::{optional_str, optional_u32};
use super::store;

fn event_text(event: &SessionEvent) -> String {
    match event {
        SessionEvent::Message { text, .. } => text.clone(),
        SessionEvent::ToolCall { name, input, .. } => format!("{name} {input}"),
        SessionEvent::ToolUpdate { output, .. } => output.clone().unwrap_or_default(),
        SessionEvent::Plan { items } => items.join("\n"),
        SessionEvent::Permission { request, .. } => request.clone(),
        SessionEvent::Unknown { payload, .. } => payload.to_string(),
        _ => String::new(),
    }
}

/// Extract searchable text for one stored Turn, verifying every chunk hash.
pub fn turn_text(conn: &Connection, turn_id: &str) -> Result<String> {
    let items = store::read_turn_items(conn, turn_id)?;
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        match item.reference.kind.as_str() {
            "record" => {
                let record: WorkRecord =
                    serde_json::from_value(item.value).context("decode turn record for search")?;
                parts.push(record.combined_text());
            }
            "event" => {
                let event: SessionEvent =
                    serde_json::from_value(item.value).context("decode turn event for search")?;
                let text = event_text(&event);
                if !text.trim().is_empty() {
                    parts.push(text);
                }
            }
            _ => parts.push(item.value.to_string()),
        }
    }
    Ok(parts.join("\n"))
}

fn turn_title(conn: &Connection, turn_id: &str) -> Result<String> {
    let items = store::read_turn_items(conn, turn_id)?;
    for item in items {
        if item.reference.kind == "record" {
            if let Ok(record) = serde_json::from_value::<WorkRecord>(item.value) {
                if !record.title.trim().is_empty() {
                    return Ok(record.title);
                }
            }
        } else if item.reference.kind == "event" {
            if let Ok(SessionEvent::Message {
                role: crate::record::MessageRole::User,
                text,
                ..
            }) = serde_json::from_value::<SessionEvent>(item.value)
            {
                if !text.trim().is_empty() {
                    return Ok(text.chars().take(80).collect());
                }
            }
        }
    }
    Ok(String::new())
}

fn snippet(text: &str, query: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = query.to_ascii_lowercase();
    let position = if needle.is_empty() {
        None
    } else {
        lower.find(&needle)
    };
    let start = position.unwrap_or(0);
    let start = start.saturating_sub(60);
    let mut snippet: String = text
        .chars()
        .skip(text[..start].chars().count())
        .take(180)
        .collect();
    if snippet.trim().is_empty() {
        snippet = text.chars().take(180).collect();
    }
    snippet.replace('\n', " ")
}

fn terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|term| term.to_ascii_lowercase())
        .filter(|term| !term.is_empty())
        .collect()
}

/// Search Thread head Turns. Returns typed hits and provenance facet counts.
pub fn search(conn: &Connection, fields: &Map<String, Value>) -> Result<Value> {
    let query = optional_str(fields, "query")?
        .or(optional_str(fields, "text")?)
        .or(optional_str(fields, "q")?)
        .unwrap_or_default();
    let thread_filter = optional_str(fields, "thread")?;
    let provider_filter = optional_str(fields, "provider")?;
    let source_kind_filter = optional_str(fields, "source_kind")?;
    let include_archived = super::ops::optional_bool(fields, "include_archived", true)?;
    let limit = optional_u32(fields, "limit")?.unwrap_or(20) as usize;
    let offset = optional_u32(fields, "offset")?.unwrap_or(0) as usize;
    let query_terms = terms(&query);
    let (_, threads) =
        store::list_threads_query(conn, include_archived, false, None, 0, 0, None, None, None)?;
    let mut hits = Vec::new();
    let mut providers: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut models: BTreeMap<String, usize> = BTreeMap::new();
    for thread in threads {
        if let Some(filter) = &thread_filter {
            if &thread.id != filter {
                continue;
            }
        }
        let version = store::read_version(conn, &thread.head_version)?;
        let mut position = 0usize;
        for turn_id in &version.turns {
            position += 1;
            let turn = store::read_turn(conn, turn_id)?;
            if let Some(provider) = &provider_filter {
                if turn.provenance.provider.as_deref() != Some(provider.as_str()) {
                    continue;
                }
            }
            if let Some(kind) = &source_kind_filter {
                if &turn.provenance.source_kind != kind {
                    continue;
                }
            }
            let text = turn_text(conn, turn_id)?;
            let haystack = format!("{} {}", thread.title, text.to_ascii_lowercase());
            let haystack = haystack.to_ascii_lowercase();
            let mut score = 0.0_f64;
            let mut matched_all = true;
            for term in &query_terms {
                let count = haystack.matches(term).count();
                if count == 0 {
                    matched_all = false;
                    break;
                }
                score += count as f64
                    + if thread.title.to_ascii_lowercase().contains(term) {
                        2.0
                    } else {
                        0.0
                    };
            }
            if !query_terms.is_empty() && !matched_all {
                continue;
            }
            if query_terms.is_empty() {
                score = 1.0;
            }
            let provider = turn
                .provenance
                .provider
                .clone()
                .unwrap_or_else(|| "terminal".to_string());
            *providers.entry(provider.clone()).or_default() += 1;
            *kinds
                .entry(turn.provenance.source_kind.clone())
                .or_default() += 1;
            if let Some(model) = &turn.provenance.model {
                *models.entry(model.clone()).or_default() += 1;
            }
            let reference = WorkRef::thread_turn(
                thread.id.clone(),
                Some(version.id.clone()),
                turn.turn_id.clone(),
            )
            .to_string();
            let title = {
                let title = turn_title(conn, turn_id)?;
                if title.trim().is_empty() {
                    thread.title.clone()
                } else {
                    title
                }
            };
            hits.push(json!({
                "ref": reference,
                "thread_id": thread.id,
                "thread_title": thread.title,
                "version_id": version.id,
                "turn_id": turn.turn_id,
                "position": position,
                "score": score,
                "title": title,
                "snippet": snippet(&text, &query),
                "provenance": turn.provenance,
            }));
        }
    }
    // Terminal history is a reverse timeline, not a lexicographic list of content ids.
    if source_kind_filter.as_deref() == Some("terminal") && query_terms.is_empty() {
        hits.sort_by_cached_key(|hit| {
            let time = ["started_at", "ended_at"].iter().find_map(|key| {
                chrono::DateTime::parse_from_rfc3339(hit["provenance"][*key].as_str()?).ok()
            });
            (
                std::cmp::Reverse((time, hit["position"].as_u64())),
                hit["ref"].as_str().unwrap_or_default().to_owned(),
            )
        });
    } else {
        hits.sort_by(|left, right| {
            right["score"]
                .as_f64()
                .unwrap_or_default()
                .partial_cmp(&left["score"].as_f64().unwrap_or_default())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    left["ref"]
                        .as_str()
                        .unwrap_or_default()
                        .cmp(right["ref"].as_str().unwrap_or_default())
                })
        });
    }
    let total = hits.len();
    let page: Vec<Value> = hits.into_iter().skip(offset).take(limit).collect();
    let facet = |map: BTreeMap<String, usize>| -> Value {
        let mut items: Vec<(String, usize)> = map.into_iter().collect();
        items.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        Value::Array(
            items
                .into_iter()
                .map(|(key, count)| json!({"key": key, "count": count}))
                .collect(),
        )
    };
    let refs: BTreeSet<String> = page
        .iter()
        .filter_map(|hit| hit["ref"].as_str().map(str::to_string))
        .collect();
    Ok(json!({
        "query": query,
        "total": total,
        "offset": offset,
        "limit": limit,
        "hits": page,
        "refs": refs.into_iter().collect::<Vec<_>>(),
        "facets": {
            "providers": facet(providers),
            "source_kinds": facet(kinds),
            "models": facet(models),
        },
    }))
}
