//! Rank queries against the SQLite postings projection.
//!
//! The scoring math mirrors [`super::bm25::Bm25Index`]: passage-level BM25+
//! with per-kind weights, the title/command gate, and passage max. Only the
//! storage differs: terms load from `postings`, so a query costs postings plus
//! top-k hydration instead of every record body.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

use super::bm25::{body_text, passage_kind_by_index, SimpleTokenizer, B, DELTA, K1, TITLE_WEIGHT};
use super::expand::Prf;
use super::filter::PRF_ENABLED;
use crate::record::WorkRef;

#[derive(Debug, Clone)]
pub struct RankedRecord {
    pub record_id: i64,
    pub reference: WorkRef,
    pub score: f64,
    /// Record timestamp used for deterministic tie-breaking.
    pub time: String,
}

struct Corpus {
    n: f64,
    avgdl: [f64; 8],
    df: HashMap<String, f64>,
}

/// Version of the ranked-cache result semantics. Bump when the default scope
/// changes (for example a new visibility filter), so hits written by an older
/// binary are ignored instead of served.
const RANK_CACHE_VERSION: u32 = 1;

/// Rank one query over the postings projection.
pub fn rank(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    query: &str,
    limit: usize,
) -> Result<Vec<RankedRecord>> {
    let tokens = SimpleTokenizer.tokenize(query);
    if tokens.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let scope = format!(
        "v{RANK_CACHE_VERSION}|{}|{}",
        namespaces.join(","),
        cwd.map(|path| path.display().to_string())
            .unwrap_or_default()
    );
    let revision_key = crate::archive::store::search_revision_key(cwd);
    let revision: String = conn
        .query_row(
            "SELECT COALESCE((SELECT value FROM archive_meta WHERE key = ?1), '0')",
            [&revision_key],
            |row| row.get(0),
        )
        .context("Failed to read the search revision")?;
    if let Some(hits) = cached_hits(conn, &scope, query, limit, &revision)? {
        return Ok(hits);
    }
    let mut terms: Vec<(String, f64)> = tokens.iter().cloned().map(|token| (token, 1.0)).collect();
    let title_weight = if tokens.len() >= 2 { TITLE_WEIGHT } else { 0.0 };

    let mut corpus = load_corpus(conn, namespaces, cwd, &terms)?;
    let mut ranked = corpus.score(conn, namespaces, cwd, &terms, title_weight)?;
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    if PRF_ENABLED {
        let prf = Prf::default();
        if prf.gate(&tokens, |token| corpus.df_ratio(token)) {
            let top: Vec<i64> = ranked.iter().take(prf.top_k).map(|(id, _)| *id).collect();
            let docs = hydrate_bodies(conn, top)?;
            for term in prf.select_terms(&tokens, &docs) {
                terms.push((term, prf.lambda));
            }
            corpus = load_corpus(conn, namespaces, cwd, &terms)?;
            ranked = corpus.score(conn, namespaces, cwd, &terms, title_weight)?;
        }
    }
    let ids: Vec<i64> = ranked.iter().map(|(id, _)| *id).collect();
    let refs = load_refs(conn, &ids)?;
    // Total order used by both dedup and top-k selection: score desc, newest
    // first, then the reference string for determinism.
    let compare = |a: &RankedRecord, b: &RankedRecord| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.time.cmp(&a.time))
            .then_with(|| a.reference.to_string().cmp(&b.reference.to_string()))
    };
    // Duplicate copies of one logical record share a reference; keep the copy
    // the old sort-then-dedup pass would have surfaced (best under `compare`).
    let mut by_ref: HashMap<String, RankedRecord> = HashMap::new();
    for (record_id, score) in ranked {
        let Some((reference_text, time)) = refs.get(&record_id) else {
            continue;
        };
        let Ok(reference) = reference_text.parse::<WorkRef>() else {
            continue;
        };
        let key = reference.to_string();
        let hit = RankedRecord {
            record_id,
            reference,
            score,
            time: time.clone(),
        };
        match by_ref.get(&key) {
            Some(existing) if !compare(&hit, existing).is_lt() => {}
            _ => {
                by_ref.insert(key, hit);
            }
        }
    }
    let mut hits: Vec<RankedRecord> = by_ref.into_values().collect();
    // Selection instead of a full sort: the tail never reaches the caller.
    if hits.len() > limit {
        hits.select_nth_unstable_by(limit, compare);
        hits.truncate(limit);
    }
    hits.sort_by(compare);
    store_hits(conn, &scope, query, limit, &revision, &hits)?;
    Ok(hits)
}

impl Corpus {
    fn df_ratio(&self, token: &str) -> f64 {
        self.df.get(token).copied().unwrap_or(0.0) / self.n.max(1.0)
    }

    fn score(
        &self,
        conn: &Connection,
        namespaces: &[&str],
        cwd: Option<&Path>,
        terms: &[(String, f64)],
        title_weight: f64,
    ) -> Result<Vec<(i64, f64)>> {
        let (filter, base_values) = scope_filter(conn, namespaces, cwd)?;
        let mut unique: Vec<String> = terms.iter().map(|(term, _)| term.clone()).collect();
        unique.sort_unstable();
        unique.dedup();
        let placeholders = (0..unique.len())
            .map(|offset| format!("?{}", offset + base_values.len() + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT p.term, r.id, p.passage_id, p.kind, p.tf, p.len
             FROM postings p
             JOIN records r ON r.id = p.record_id
             JOIN sessions_native s ON s.id = r.session_row
             WHERE p.term IN ({placeholders}) {filter}"
        );
        let mut values = base_values;
        values.extend(
            unique
                .iter()
                .map(|term| rusqlite::types::Value::Text(term.clone())),
        );
        let weights: HashMap<&str, f64> = terms
            .iter()
            .map(|(term, weight)| (term.as_str(), *weight))
            .collect();
        let mut passage_scores: HashMap<(i64, i64), f64> = HashMap::new();
        let mut stmt = conn
            .prepare(&sql)
            .context("Failed to prepare the postings query")?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .context("Failed to read the postings query")?;
        for row in rows {
            let (term, record_id, passage_id, kind_idx, tf, len) =
                row.context("Failed to read the postings query")?;
            let Some(&df) = self.df.get(&term) else {
                continue;
            };
            let weight = weights.get(term.as_str()).copied().unwrap_or(1.0);
            let kind = passage_kind_by_index(kind_idx as usize);
            let kind_weight = if matches!(
                kind,
                super::bm25::PassageKind::Title | super::bm25::PassageKind::Command
            ) {
                title_weight
            } else {
                kind.weight()
            };
            let idf = ((self.n - df + 0.5) / (df + 0.5) + 1.0).ln();
            let tf = tf as f64;
            let len = len as f64;
            let avgdl = self.avgdl[kind_idx as usize].max(1.0);
            let sat = tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * len / avgdl));
            let contribution = idf * (kind_weight * sat + DELTA);
            *passage_scores.entry((record_id, passage_id)).or_insert(0.0) += weight * contribution;
        }
        let mut record_scores: HashMap<i64, f64> = HashMap::new();
        for ((record_id, _), score) in passage_scores {
            let entry = record_scores.entry(record_id).or_insert(0.0);
            if score > *entry {
                *entry = score;
            }
        }
        Ok(record_scores.into_iter().collect())
    }
}

fn scope_filter(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
) -> Result<(String, Vec<rusqlite::types::Value>)> {
    let placeholders = (0..namespaces.len())
        .map(|offset| format!("?{}", offset + 4))
        .collect::<Vec<_>>()
        .join(",");
    let visibility = crate::archive::store::library_visibility_sql(
        conn,
        "s",
        crate::archive::store::LibraryVisibility::Active,
    )?;
    let filter = format!(
        "AND s.provider IN ({placeholders})
         AND (?1 = 1 OR s.cwd_norm = ?2 OR (?3 != '' AND s.workspace_key = ?3))
         {visibility}"
    );
    let browsing_key = cwd
        .and_then(crate::workspace::repo_identity)
        .unwrap_or_default();
    let cwd_norm = cwd
        .map(crate::agents::normalize_path_for_match)
        .unwrap_or_default();
    let mut values = vec![
        rusqlite::types::Value::Integer(cwd.is_none() as i64),
        rusqlite::types::Value::Text(cwd_norm),
        rusqlite::types::Value::Text(browsing_key),
    ];
    values.extend(
        namespaces
            .iter()
            .map(|namespace| rusqlite::types::Value::Text((*namespace).to_string())),
    );
    Ok((filter, values))
}

fn load_corpus(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    terms: &[(String, f64)],
) -> Result<Corpus> {
    let (filter, values) = scope_filter(conn, namespaces, cwd)?;
    let n: f64 = conn
        .query_row(
            &format!(
                "SELECT COALESCE(SUM(s.record_count), 0) FROM sessions_native s
                 WHERE 1 = 1 {filter}"
            ),
            rusqlite::params_from_iter(values.iter()),
            |row| row.get(0),
        )
        .context("Failed to count the search scope")?;

    let mut avgdl = [1.0_f64; 8];
    let mut totals: HashMap<usize, (f64, f64)> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT k.kind, SUM(k.tokens), SUM(k.passages)
                 FROM session_kind_stats k
                 JOIN sessions_native s ON s.id = k.session_row
                 WHERE 1 = 1 {filter}
                 GROUP BY k.kind"
            ))
            .context("Failed to prepare search statistics")?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, f64>(2)?,
                ))
            })
            .context("Failed to read search statistics")?;
        for row in rows {
            let (kind, tokens, passages) = row.context("Failed to read search statistics")?;
            totals.insert(kind as usize, (tokens, passages));
        }
    }
    for (kind, (tokens, passages)) in totals {
        if kind < avgdl.len() && passages > 0.0 {
            avgdl[kind] = tokens / passages;
        }
    }

    let mut unique: Vec<String> = terms.iter().map(|(term, _)| term.clone()).collect();
    unique.sort_unstable();
    unique.dedup();
    let placeholders = (0..unique.len())
        .map(|offset| format!("?{}", offset + values.len() + 1))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT p.term, COUNT(DISTINCT p.record_id)
         FROM postings p
         JOIN records r ON r.id = p.record_id
         JOIN sessions_native s ON s.id = r.session_row
         WHERE p.term IN ({placeholders}) {filter}
         GROUP BY p.term"
    );
    let mut all_values = values;
    all_values.extend(
        unique
            .iter()
            .map(|term| rusqlite::types::Value::Text(term.clone())),
    );
    let mut df = HashMap::new();
    let mut stmt = conn
        .prepare(&sql)
        .context("Failed to prepare search statistics")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(all_values.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })
        .context("Failed to read search statistics")?;
    for row in rows {
        let (term, count) = row.context("Failed to read search statistics")?;
        df.insert(term, count);
    }
    Ok(Corpus { n, avgdl, df })
}

fn cached_hits(
    conn: &Connection,
    scope: &str,
    query: &str,
    limit: usize,
    revision: &str,
) -> Result<Option<Vec<RankedRecord>>> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT revision, hits FROM search_cache
             WHERE scope = ?1 AND query = ?2 AND max_hits = ?3",
            rusqlite::params![scope, query, limit as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("Failed to read the ranked query cache")?;
    let Some((cached_revision, hits)) = row else {
        return Ok(None);
    };
    if cached_revision != revision {
        return Ok(None);
    }
    let mut records = Vec::new();
    for line in hits.lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(id), Some(score), Some(reference)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(record_id), Ok(score)) = (id.parse::<i64>(), score.parse::<f64>()) else {
            continue;
        };
        let Ok(reference) = reference.parse() else {
            continue;
        };
        records.push(RankedRecord {
            record_id,
            reference,
            score,
            time: String::new(),
        });
    }
    Ok(Some(records))
}

fn store_hits(
    conn: &Connection,
    scope: &str,
    query: &str,
    limit: usize,
    revision: &str,
    hits: &[RankedRecord],
) -> Result<()> {
    // Drop superseded entries for this scope only; other workspaces keep
    // their caches across an unrelated ingest.
    conn.execute(
        "DELETE FROM search_cache WHERE scope = ?1 AND revision != ?2",
        rusqlite::params![scope, revision],
    )
    .context("Failed to prune the ranked query cache")?;
    let payload = hits
        .iter()
        .map(|hit| format!("{}\t{}\t{}", hit.record_id, hit.score, hit.reference))
        .collect::<Vec<_>>()
        .join("\n");
    conn.execute(
        "INSERT INTO search_cache (scope, query, max_hits, revision, hits)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(scope, query, max_hits) DO UPDATE SET
             revision = excluded.revision,
             hits = excluded.hits",
        rusqlite::params![scope, query, limit as i64, revision, payload],
    )
    .context("Failed to store the ranked query cache")?;
    Ok(())
}

fn load_refs(conn: &Connection, ids: &[i64]) -> Result<HashMap<i64, (String, String)>> {
    let mut refs: HashMap<i64, (String, String)> = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("?{}", offset + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT r.id, s.provider,
                    s.session_id,
                    r.idx, COALESCE(r.ended_at, r.started_at, '')
             FROM records r JOIN sessions_native s ON s.id = r.session_row
             WHERE r.id IN ({placeholders})"
        );
        let mut stmt = conn
            .prepare(&sql)
            .context("Failed to prepare the ranked refs")?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .context("Failed to read the ranked refs")?;
        for row in rows {
            let (id, provider, session, idx, time) =
                row.context("Failed to read the ranked refs")?;
            refs.insert(id, (format!("{provider}/{session}/{idx}"), time));
        }
    }
    Ok(refs)
}

fn hydrate_bodies(conn: &Connection, ids: Vec<i64>) -> Result<Vec<Vec<String>>> {
    let loaded = crate::archive::store::load_records_by_ids(
        conn,
        &ids,
        crate::archive::store::BlobMode::Full,
    )?;
    let mut docs = Vec::new();
    for id in ids {
        if let Some(record) = loaded.get(&id) {
            docs.push(SimpleTokenizer.tokenize(&body_text(record)));
        } else {
            docs.push(Vec::new());
        }
    }
    Ok(docs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::store::{upsert_session, SessionUpsert};
    use crate::record::WorkRecord;
    use crate::search::bm25::Bm25Index;
    fn record(session: &str, index: usize, text: &str) -> WorkRecord {
        let mut record = crate::test_fixtures::terminal_record(session, index, "title", text);
        record.session.canonical_id = Some(session.to_string());
        record
    }

    #[test]
    fn postings_rank_matches_the_in_memory_index() {
        let conn = Connection::open_in_memory().unwrap();
        crate::archive::schema::init_schema(&conn).unwrap();
        let records = vec![
            record("s1", 1, "error archive sync failed"),
            record("s2", 1, "error archive retry succeeded"),
            record("s3", 1, "error archive rebuild finished"),
        ];
        for (index, (session, record)) in [
            ("s1", &records[0]),
            ("s2", &records[1]),
            ("s3", &records[2]),
        ]
        .into_iter()
        .enumerate()
        {
            let path = format!("/repo/sessions-{index}.jsonl");
            let up = SessionUpsert {
                provider: "terminal",
                session_id: session,
                source_path: Path::new(&path),
                cwd: Some("/repo"),
                workspace_key: "repo-key",
                title: None,
                stamp: (1, 0, 0),
                fingerprint: 0,
                records: std::slice::from_ref(record),
                usage_events: &[],
            };
            upsert_session(&conn, &up).unwrap();
        }
        let query = "error archive";
        let tokens = SimpleTokenizer.tokenize(query);
        let terms: Vec<(String, f64)> = tokens.iter().cloned().map(|t| (t, 1.0)).collect();
        let title_weight = if tokens.len() >= 2 { TITLE_WEIGHT } else { 0.0 };
        let memory = Bm25Index::build(&records);

        let expected = memory.rank_terms_with(&terms, title_weight);
        let actual = rank(&conn, &["terminal"], Some(Path::new("/repo")), query, 10).unwrap();
        assert_eq!(actual.len(), expected.len());
        for (got, want) in actual.iter().zip(expected.iter()) {
            assert_eq!(got.reference.to_string(), want.0.to_string());
            assert!(
                (got.score as f32 - want.1).abs() < 1e-6,
                "postings score {} != in-memory {}",
                got.score,
                want.1
            );
        }

        // Top-k selection must equal the head of the full ranking.
        let top = rank(&conn, &["terminal"], Some(Path::new("/repo")), query, 2).unwrap();
        assert_eq!(top.len(), 2);
        for (got, want) in top.iter().zip(actual.iter()) {
            assert_eq!(got.reference.to_string(), want.reference.to_string());
            assert!((got.score - want.score).abs() < 1e-9);
        }
        // A cache hit must keep the real scores, not zero them.
        let cached = rank(&conn, &["terminal"], Some(Path::new("/repo")), query, 10).unwrap();
        assert_eq!(cached.len(), actual.len());
        for (got, want) in cached.iter().zip(actual.iter()) {
            assert_eq!(got.reference.to_string(), want.reference.to_string());
            assert!(
                (got.score - want.score).abs() < 1e-9,
                "cache lost the score"
            );
        }
    }
}
