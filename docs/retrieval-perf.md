# Retrieval path performance

The retrieval pipeline has three cost layers. Measure them separately so a
regression in one is not hidden by another.

Run the harness:

```bash
cargo bench -p sivtr --bench search_paths --features perf-benches
```

It builds an in-memory corpus of generated `WorkRecord`s (default 10,000; set
`SIVTR_BENCH_N`), then times:

- `WorkSet::from_parts` for growing anchor counts — must stay linear;
- a full-corpus pattern search and a full-corpus kind search;
- a relevance search (cold index build + warm scoring) and `Bm25Index::build`.

Set `SIVTR_BENCH_ASSERT=1` to turn the thresholds into a perf gate.

## Baseline — 2026-12-09, Windows 11, release

Corpus: 10,000 records, one 300-word message part each.

| Scenario | Time |
|---|---|
| `from_parts` 1,250 anchors | 25.4 ms |
| `from_parts` 2,500 anchors | 102.7 ms |
| `from_parts` 5,000 anchors | 414.9 ms |
| `from_parts` 10,000 anchors | 1,624.9 ms |
| `from_parts` 10,000 anchors + records | 1,749.5 ms |
| full-corpus pattern (no hits) | 7.4 ms |
| full-corpus kind | 66.8 ms |
| rank (cold, builds BM25 index) | 603.0 ms |
| rank (warm index) | 108.8 ms |
| `Bm25Index::build` | 491.4 ms |

`from_parts` grows 4× per doubling of anchors: anchor canonicalization is
quadratic and dwarfs the actual search in every full-corpus query path.
Fixing it is the first performance change; everything after that targets the
remaining linear costs (corpus decode, SQLite postings, sync).

## After linear anchor normalization (same corpus)

| Scenario | Time |
|---|---|
| `from_parts` 1,250 anchors | 1.0 ms |
| `from_parts` 2,500 anchors | 1.6 ms |
| `from_parts` 5,000 anchors | 4.0 ms |
| `from_parts` 10,000 anchors | 9.0 ms |
| `from_parts` 10,000 anchors + records | 9.8 ms |
| full-corpus pattern (no hits) | 6.9 ms |
| full-corpus kind | 49.9 ms |
| rank (cold, builds BM25 index) | 559.0 ms |
| rank (warm index) | 91.0 ms |
| `Bm25Index::build` | 417.4 ms |

## After the storage and query-path stack (same corpus)

| Scenario | Time |
|---|---|
| `from_parts` 1,250 anchors | 1.1 ms |
| `from_parts` 2,500 anchors | 1.7 ms |
| `from_parts` 5,000 anchors | 4.3 ms |
| `from_parts` 10,000 anchors | 8.2 ms |
| `from_parts` 10,000 anchors + records | 9.5 ms |
| full-corpus pattern (no hits) | 6.7 ms |
| full-corpus kind | 45.6 ms |
| rank (cold, builds BM25 index) | 532.4 ms |
| rank (warm index) | 96.0 ms |
| `Bm25Index::build` | 410.6 ms |

The CLI full-corpus path now spends its time in corpus loading and filtering,
not in anchor bookkeeping. Pattern/exclude queries with `in_field=content` are
answered from the persisted `part_text` projection (no payload decode), and
ranked queries select a dedup-safe top-k instead of sorting the whole tail.
Costs accepted for those wins: the projection stores a second copy of part
text on disk, and semantic search requires one `sivtr embed` pass first.
