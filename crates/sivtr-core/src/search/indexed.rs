//! Rank queries against the SQLite postings projection.
//!
//! The scoring math mirrors [`super::bm25::Bm25Index`]: passage-level BM25+
//! with per-kind weights, the title/command gate, and passage max. Only the
//! storage differs: terms load from `postings`, so a query costs postings plus
//! top-k hydration instead of every record body.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

use super::bm25::{body_text, passage_kind_by_index, SimpleTokenizer, B, DELTA, K1, TITLE_WEIGHT};
use super::expand::Prf;
use super::filter::PRF_ENABLED;
use crate::record::{WorkRecord, WorkRef};

#[derive(Debug, Clone)]
pub struct RankedRecord {
    pub record_id: i64,
    pub reference: WorkRef,
    pub score: f64,
}

#[derive(Debug, Clone)]
struct Posting {
    record_id: i64,
    passage_id: i64,
    kind: usize,
    tf: f64,
    len: f64,
}

struct Corpus {
    n: f64,
    avgdl: [f64; 8],
    postings: HashMap<String, Vec<Posting>>,
    df: HashMap<String, f64>,
}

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
    let mut terms: Vec<(String, f64)> = tokens.iter().cloned().map(|token| (token, 1.0)).collect();
    let title_weight = if tokens.len() >= 2 { TITLE_WEIGHT } else { 0.0 };

    let mut corpus = load_corpus(conn, namespaces, cwd, &terms)?;
    let mut ranked = corpus.score(&terms, title_weight);
    if PRF_ENABLED {
        let prf = Prf::default();
        if prf.gate(&tokens, |token| corpus.df_ratio(token)) {
            let top: Vec<i64> = ranked.iter().take(prf.top_k).map(|(id, _)| *id).collect();
            let docs = hydrate_bodies(conn, top)?;
            for term in prf.select_terms(&tokens, &docs) {
                terms.push((term, prf.lambda));
            }
            corpus = load_corpus(conn, namespaces, cwd, &terms)?;
            ranked = corpus.score(&terms, title_weight);
        }
    }
    let ids: Vec<i64> = ranked.iter().map(|(id, _)| *id).collect();
    let refs = load_refs(conn, &ids)?;
    ranked.sort_by(|a, b| {
        b.1.total_cmp(&a.1).then_with(|| {
            refs.get(&a.0)
                .map(ToString::to_string)
                .cmp(&refs.get(&b.0).map(ToString::to_string))
        })
    });
    Ok(ranked
        .into_iter()
        .take(limit)
        .filter_map(|(record_id, score)| {
            refs.get(&record_id).map(|reference| RankedRecord {
                record_id,
                reference: reference.clone(),
                score,
            })
        })
        .collect())
}

impl Corpus {
    fn df_ratio(&self, token: &str) -> f64 {
        self.df.get(token).copied().unwrap_or(0.0) / self.n.max(1.0)
    }

    fn score(&self, terms: &[(String, f64)], title_weight: f64) -> Vec<(i64, f64)> {
        let mut passage_scores: HashMap<(i64, i64), f64> = HashMap::new();
        for (token, weight) in terms {
            let (Some(&df), Some(postings)) = (self.df.get(token), self.postings.get(token)) else {
                continue;
            };
            let idf = ((self.n - df + 0.5) / (df + 0.5) + 1.0).ln();
            for posting in postings {
                let kind = passage_kind_by_index(posting.kind);
                let kind_weight = if matches!(
                    kind,
                    super::bm25::PassageKind::Title | super::bm25::PassageKind::Command
                ) {
                    title_weight
                } else {
                    kind.weight()
                };
                let avgdl = self.avgdl[posting.kind].max(1.0);
                let sat = posting.tf * (K1 + 1.0)
                    / (posting.tf + K1 * (1.0 - B + B * posting.len / avgdl));
                let contribution = idf * (kind_weight * sat + DELTA);
                *passage_scores
                    .entry((posting.record_id, posting.passage_id))
                    .or_insert(0.0) += weight * contribution;
            }
        }
        let mut record_scores: HashMap<i64, f64> = HashMap::new();
        for ((record_id, _), score) in passage_scores {
            let entry = record_scores.entry(record_id).or_insert(0.0);
            if score > *entry {
                *entry = score;
            }
        }
        record_scores.into_iter().collect()
    }
}

fn scope_filter(namespaces: &[&str], cwd: Option<&Path>) -> (String, Vec<rusqlite::types::Value>) {
    let placeholders = (0..namespaces.len())
        .map(|offset| format!("?{}", offset + 4))
        .collect::<Vec<_>>()
        .join(",");
    let filter = format!(
        "AND s.provider IN ({placeholders})
         AND (?1 = 1 OR s.cwd_norm = ?2 OR (?3 != '' AND s.workspace_key = ?3))"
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
    (filter, values)
}

fn load_corpus(
    conn: &Connection,
    namespaces: &[&str],
    cwd: Option<&Path>,
    terms: &[(String, f64)],
) -> Result<Corpus> {
    let (filter, values) = scope_filter(namespaces, cwd);
    let n: f64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM records r JOIN sessions s ON s.id = r.session_row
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
                 FROM record_kind_stats k
                 JOIN records r ON r.id = k.record_id
                 JOIN sessions s ON s.id = r.session_row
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
    let term_placeholders = (0..unique.len())
        .map(|offset| format!("?{}", offset + values.len() + 1))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT p.term, r.id, p.passage_id, p.kind, p.tf, p.len
         FROM postings p
         JOIN records r ON r.id = p.record_id
         JOIN sessions s ON s.id = r.session_row
         WHERE p.term IN ({term_placeholders}) {filter}"
    );
    let mut all_values = values.clone();
    all_values.extend(
        unique
            .iter()
            .map(|term| rusqlite::types::Value::Text(term.clone())),
    );
    let mut postings: HashMap<String, Vec<Posting>> = HashMap::new();
    let mut df: HashMap<String, HashSet<i64>> = HashMap::new();
    let mut stmt = conn
        .prepare(&sql)
        .context("Failed to prepare the postings query")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(all_values.iter()), |row| {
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
        let (term, record_id, passage_id, kind, tf, len) =
            row.context("Failed to read the postings query")?;
        df.entry(term.clone()).or_default().insert(record_id);
        postings.entry(term).or_default().push(Posting {
            record_id,
            passage_id,
            kind: kind as usize,
            tf: tf as f64,
            len: len as f64,
        });
    }
    Ok(Corpus {
        n,
        avgdl,
        postings,
        df: df
            .into_iter()
            .map(|(term, ids)| (term, ids.len() as f64))
            .collect(),
    })
}

fn load_refs(conn: &Connection, ids: &[i64]) -> Result<HashMap<i64, WorkRef>> {
    let mut refs = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = (0..chunk.len())
            .map(|offset| format!("?{}", offset + 1))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT r.id, s.provider,
                    COALESCE(NULLIF(s.display_id, ''), NULLIF(s.canonical_id, ''), s.session_id),
                    r.idx
             FROM records r JOIN sessions s ON s.id = r.session_row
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
                ))
            })
            .context("Failed to read the ranked refs")?;
        for row in rows {
            let (id, provider, session, idx) = row.context("Failed to read the ranked refs")?;
            let reference = format!("{provider}/{session}/{idx}");
            refs.insert(
                id,
                reference
                    .parse()
                    .with_context(|| format!("invalid work ref `{reference}`"))?,
            );
        }
    }
    Ok(refs)
}

fn hydrate_bodies(conn: &Connection, ids: Vec<i64>) -> Result<Vec<Vec<String>>> {
    let mut docs = Vec::new();
    for id in ids {
        let blob: Option<Vec<u8>> = conn
            .query_row(
                "SELECT full FROM record_payloads WHERE record_id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read a pseudo-relevant payload")?;
        let Some(blob) = blob else {
            docs.push(Vec::new());
            continue;
        };
        let record: WorkRecord =
            rmp_serde::from_slice(&blob).context("Failed to decode a pseudo-relevant record")?;
        docs.push(SimpleTokenizer.tokenize(&body_text(&record)));
    }
    Ok(docs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::store::{upsert_session, SessionUpsert};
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
            assert!((got.score as f32 - want.1).abs() < 1e-6);
        }
    }
}
