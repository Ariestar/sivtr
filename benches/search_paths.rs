//! Retrieval path latency harness.
//!
//! One run per scenario, no criterion: the corpus is large and the slow paths
//! must stay visible even before they are optimized, so a single sample with
//! printed timings is more useful (and cheaper) than repeated measurements.
//!
//! Run: `cargo bench -p sivtr --bench search_paths --features perf-benches`
//! Set `SIVTR_BENCH_N` to override the record count, `SIVTR_BENCH_ASSERT=1` to
//! fail on regression thresholds (used by the perf gate).

use std::path::Path;
use std::time::{Duration, Instant};

use sivtr_core::record::{
    MessageRole, WorkContent, WorkPart, WorkPartBody, WorkRecord, WorkRef, WorkSessionRef,
    WorkTime, RECORD_SCHEMA_VERSION,
};
use sivtr_core::search::{Bm25Index, Field, Filter, PartKind, Searcher, Sort};
use sivtr_core::workset::WorkSet;

const VOCAB: &[&str] = &[
    "cargo",
    "build",
    "release",
    "error",
    "warning",
    "rust",
    "sqlite",
    "postings",
    "index",
    "query",
    "search",
    "archive",
    "session",
    "terminal",
    "command",
    "output",
    "failed",
    "success",
    "retry",
    "database",
    "schema",
    "migration",
    "token",
    "document",
    "test",
    "deploy",
    "config",
    "cache",
    "record",
    "payload",
    "vector",
    "embedding",
    "provider",
    "codex",
    "claude",
    "cursor",
    "performance",
    "latency",
    "corpus",
    "ranking",
    "bm25",
    "passage",
    "relevant",
    "filter",
    "exclude",
    "pattern",
    "regex",
    "sort",
    "limit",
    "window",
];

fn word(seed: usize) -> &'static str {
    VOCAB[seed % VOCAB.len()]
}

fn text(seed: usize, words: usize) -> String {
    (0..words)
        .map(|offset| word(seed * 31 + offset * 7))
        .collect::<Vec<_>>()
        .join(" ")
}

fn record(session: &str, index: usize) -> WorkRecord {
    let body = text(session.len() + index, 300);
    WorkRecord {
        schema_version: RECORD_SCHEMA_VERSION,
        work_ref: WorkRef::terminal(session, index),
        session: WorkSessionRef {
            id: session.to_string(),
            canonical_id: Some(session.to_string()),
            path: None,
        },
        cwd: None,
        time: WorkTime::default(),
        status: None,
        title: format!("turn {index} {}", text(index, 4)),
        parts: vec![WorkPart {
            seq: 1,
            occurred_at: None,
            body: WorkPartBody::Message {
                role: MessageRole::Assistant,
                label: None,
                content: WorkContent::Text {
                    content: body,
                    ansi: None,
                },
            },
        }],
    }
}

fn corpus(records: usize) -> Vec<WorkRecord> {
    let per_session = 20;
    (0..records)
        .map(|index| record(&format!("s{:06}", index / per_session), index % per_session))
        .collect()
}

fn anchors(records: &[WorkRecord]) -> Vec<WorkRef> {
    records
        .iter()
        .map(|record| record.work_ref.whole())
        .collect()
}

fn report(label: &str, duration: Duration) -> f64 {
    let ms = duration.as_secs_f64() * 1_000.0;
    println!("{label:<44} {ms:>12.2} ms");
    ms
}

fn main() {
    let count = std::env::var("SIVTR_BENCH_N")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10_000);
    let assert = std::env::var("SIVTR_BENCH_ASSERT").is_ok_and(|value| value == "1");

    let records = corpus(count);
    let all_anchors = anchors(&records);
    println!("corpus: {count} records\n");

    let mut from_parts = Vec::new();
    for size in [count / 8, count / 4, count / 2, count] {
        let slice = all_anchors[..size].to_vec();
        let start = Instant::now();
        let set = WorkSet::from_parts("bench", Vec::new(), slice);
        from_parts.push((
            size,
            report(
                &format!("workset_from_parts anchors={size}"),
                start.elapsed(),
            ),
        ));
        drop(set);
    }
    let owned_records = records.clone();
    let start = Instant::now();
    let set = WorkSet::from_parts("bench", owned_records, all_anchors.clone());
    report("workset_from_parts anchors+records", start.elapsed());
    drop(set);

    let searcher = Searcher::new(&records);
    let pattern = Filter {
        pattern: Some("zzzznomatch".into()),
        limit: Some(5),
        ..Filter::default()
    };
    let start = Instant::now();
    let hits = searcher
        .search(&pattern, &all_anchors, Path::new("."))
        .expect("pattern search");
    let pattern_ms = report("search full-corpus pattern (no hits)", start.elapsed());
    assert_eq!(hits.len(), 0);

    let kind = Filter {
        kind: Some(PartKind::Assistant),
        limit: Some(5),
        ..Filter::default()
    };
    let start = Instant::now();
    let hits = searcher
        .search(&kind, &all_anchors, Path::new("."))
        .expect("kind search");
    let kind_ms = report("search full-corpus kind", start.elapsed());
    assert_eq!(hits.len(), 5);

    let rank = Filter {
        rank: Some("error".into()),
        in_field: Field::Content,
        sort: Sort::Relevance,
        limit: Some(5),
        ..Filter::default()
    };
    let start = Instant::now();
    let hits = searcher
        .search(&rank, &all_anchors, Path::new("."))
        .expect("rank search");
    let rank_ms = report("search rank (builds BM25 index)", start.elapsed());
    assert_eq!(hits.len(), 5);

    let start = Instant::now();
    let hits = searcher
        .search(&rank, &all_anchors, Path::new("."))
        .expect("rank search warm");
    report("search rank (warm index)", start.elapsed());
    assert_eq!(hits.len(), 5);

    let start = Instant::now();
    let index = Bm25Index::build(&records);
    report("bm25_build", start.elapsed());
    drop(index);

    if assert {
        // Post-fix thresholds. The pre-fix harness is the baseline record.
        assert!(
            from_parts.last().is_some_and(|(_, ms)| *ms < 50.0),
            "WorkSet::from_parts must be linear: {from_parts:?}"
        );
        assert!(
            kind_ms < 350.0,
            "full-corpus kind search too slow: {kind_ms:.1} ms"
        );
        assert!(
            pattern_ms < 350.0,
            "full-corpus pattern search too slow: {pattern_ms:.1} ms"
        );
        assert!(rank_ms < 5_000.0, "rank search too slow: {rank_ms:.1} ms");
    }
}
