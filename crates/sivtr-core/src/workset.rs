//! Canonical record and part selection shared by the TUI, CLI, and MCP.

use anyhow::{bail, Context, Result};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::agents::AgentProvider;
use crate::query::{load_session_records, LoadMode};
use crate::record::{WorkAt, WorkRecord, WorkRef, WorkScope};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const WORKSET_SCHEMA_VERSION: u32 = 2;

/// Stream discriminator for a selection scope: `None` = terminal, `Some` =
/// the agent provider — same shape as `WorkPath::provider()`.
pub type WorkSelectionKind = Option<AgentProvider>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkSelectionTarget {
    Scope {
        scope: WorkScope,
        kind: WorkSelectionKind,
        session: Option<String>,
    },
    Whole(WorkRecord),
    Parts {
        record: WorkRecord,
        parts: Vec<usize>,
    },
    Many(Vec<WorkSelectionTarget>),
}

impl WorkSelectionTarget {
    fn matches(&self, record: &WorkRecord) -> bool {
        match self {
            Self::Many(targets) => targets.iter().any(|target| target.matches(record)),
            Self::Scope {
                scope,
                kind,
                session,
            } => {
                if &record.work_ref.scope != scope {
                    return false;
                }
                record.provider() == *kind
                    && session.as_deref().is_none_or(|expected| {
                        record.session.canonical_id.as_deref() == Some(expected)
                            || record.work_ref.session() == expected
                            || crate::record::global_session_id(
                                record.provider().as_ref(),
                                expected,
                            ) == record.work_ref.session()
                    })
            }
            Self::Whole(selected) => selected.work_ref.whole() == record.work_ref.whole(),
            Self::Parts {
                record: selected, ..
            } => selected.work_ref.whole() == record.work_ref.whole(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkSelectionAction {
    Include,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitMeta {
    pub reference: WorkRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_part: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkSet {
    pub schema_version: u32,
    pub created_at: String,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Materialized records backing every anchor.
    records: Vec<WorkRecord>,
    /// Active selection positions; Whole covers every Part of its record.
    anchors: Vec<WorkRef>,
    /// Ranking evidence for anchors produced by a search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    matches: Vec<HitMeta>,
    /// Whether the search limit cut the result.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    truncated: bool,
}

impl WorkSet {
    pub fn new(cwd: impl Into<String>, records: Vec<WorkRecord>) -> Self {
        let anchors = records
            .iter()
            .map(|record| record.work_ref.whole())
            .collect();
        Self::from_parts(cwd, records, anchors)
    }

    pub fn from_parts(
        cwd: impl Into<String>,
        records: Vec<WorkRecord>,
        anchors: Vec<WorkRef>,
    ) -> Self {
        let mut set = Self {
            schema_version: WORKSET_SCHEMA_VERSION,
            created_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            cwd: cwd.into(),
            name: None,
            records,
            anchors,
            matches: Vec::new(),
            truncated: false,
        };
        set.normalize_anchors();
        set
    }

    /// Rewrite every persisted reference (anchors, record refs, ranking
    /// evidence) through `rewrite`, then re-canonicalize anchors. Used for the
    /// Session -> Thread product cutover without changing selection order.
    pub fn rewrite_refs(
        &mut self,
        mut rewrite: impl FnMut(&WorkRef) -> Result<Option<WorkRef>>,
    ) -> Result<()> {
        let mut remapped_anchors = Vec::with_capacity(self.anchors.len());
        for anchor in &self.anchors {
            remapped_anchors.push(rewrite(anchor)?.unwrap_or_else(|| anchor.clone()));
        }
        for record in &mut self.records {
            if let Some(next) = rewrite(&record.work_ref)? {
                record.work_ref = next.whole();
            }
        }
        for hit in &mut self.matches {
            if let Some(next) = rewrite(&hit.reference)? {
                hit.reference = next;
            }
        }
        self.anchors = remapped_anchors;
        self.normalize_anchors();
        Ok(())
    }

    /// Ranking evidence for anchors produced by a search, when present.
    pub fn matches(&self) -> &[HitMeta] {
        &self.matches
    }

    /// Whether the search limit cut the result.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Attach ranking evidence produced by a search fast path.
    pub fn with_evidence(mut self, matches: Vec<HitMeta>, truncated: bool) -> Self {
        self.matches = matches;
        self.truncated = truncated;
        self
    }

    fn normalize_anchors(&mut self) {
        // Canonical anchor form in one linear pass: a Whole anchor evicts every
        // earlier anchor of its record and moves to the end; a Part anchor is
        // dropped when the same part or its Whole is already present. Evicted
        // slots become holes and are compacted before the collapse pass.
        let mut slots: Vec<Option<WorkRef>> = Vec::with_capacity(self.anchors.len());
        let mut positions: HashMap<WorkRef, Vec<usize>> = HashMap::new();
        let mut wholes: HashSet<WorkRef> = HashSet::new();
        let mut parts: HashSet<WorkRef> = HashSet::new();
        for anchor in self.anchors.drain(..) {
            let whole = anchor.whole();
            match anchor.at {
                WorkAt::Whole => {
                    if let Some(evicted) = positions.get(&whole) {
                        for &position in evicted {
                            slots[position] = None;
                        }
                    }
                    slots.push(Some(anchor));
                    positions
                        .entry(whole.clone())
                        .or_default()
                        .push(slots.len() - 1);
                    wholes.insert(whole);
                }
                WorkAt::Part(_) => {
                    if wholes.contains(&whole) || !parts.insert(anchor.clone()) {
                        continue;
                    }
                    slots.push(Some(anchor));
                    positions.entry(whole).or_default().push(slots.len() - 1);
                }
            }
        }
        let mut canonical: Vec<WorkRef> = slots.into_iter().flatten().collect();

        // A record whose every part is anchored collapses to one Whole anchor
        // at the first anchor position. Collapses are disjoint per record, so
        // one rebuild pass reproduces the sequential remove-and-insert result.
        let mut first_position: HashMap<WorkRef, usize> = HashMap::new();
        let mut anchored_parts: HashSet<WorkRef> = HashSet::new();
        let mut anchored_wholes: HashSet<WorkRef> = HashSet::new();
        for (position, anchor) in canonical.iter().enumerate() {
            let whole = anchor.whole();
            first_position.entry(whole.clone()).or_insert(position);
            match anchor.at {
                WorkAt::Whole => {
                    anchored_wholes.insert(whole);
                }
                WorkAt::Part(_) => {
                    anchored_parts.insert(anchor.clone());
                }
            }
        }
        let mut collapse: HashSet<WorkRef> = HashSet::new();
        for record in &self.records {
            if record.parts.is_empty() {
                continue;
            }
            let whole = record.work_ref.whole();
            if !anchored_wholes.contains(&whole)
                && record
                    .parts
                    .iter()
                    .all(|part| anchored_parts.contains(&record.work_ref.with_part(part.seq)))
            {
                collapse.insert(whole);
            }
        }
        if !collapse.is_empty() {
            let mut rebuilt = Vec::with_capacity(canonical.len());
            for (position, anchor) in canonical.into_iter().enumerate() {
                let whole = anchor.whole();
                if !collapse.contains(&whole) {
                    rebuilt.push(anchor);
                } else if first_position.get(&whole).copied() == Some(position) {
                    rebuilt.push(whole);
                }
            }
            canonical = rebuilt;
        }
        self.anchors = canonical;
    }

    pub fn anchors(&self) -> &[WorkRef] {
        &self.anchors
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    pub fn records(&self) -> &[WorkRecord] {
        &self.records
    }

    pub fn records_mut(&mut self) -> &mut [WorkRecord] {
        &mut self.records
    }

    pub fn into_records(self) -> Vec<WorkRecord> {
        self.records
    }

    pub fn into_parts(self) -> (Vec<WorkRecord>, Vec<WorkRef>) {
        (self.records, self.anchors)
    }

    pub fn select_anchors(&mut self, anchors: Vec<WorkRef>) {
        self.records = records_for_anchors(&self.records, &anchors);
        self.anchors = anchors;
        self.normalize_anchors();
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version != WORKSET_SCHEMA_VERSION {
            bail!(
                "unsupported WorkSet schema version {}; expected {}",
                self.schema_version,
                WORKSET_SCHEMA_VERSION
            );
        }
        let mut seen: HashSet<&WorkRef> = HashSet::with_capacity(self.anchors.len());
        let mut parts_by_whole: HashMap<WorkRef, HashSet<usize>> = HashMap::new();
        for anchor in &self.anchors {
            if let WorkAt::Part(seq) = anchor.at {
                parts_by_whole
                    .entry(anchor.whole())
                    .or_default()
                    .insert(seq);
            }
        }
        let mut records_by_whole: HashMap<WorkRef, HashSet<usize>> = HashMap::new();
        for record in &self.records {
            records_by_whole.insert(
                record.work_ref.whole(),
                record.parts.iter().map(|part| part.seq).collect(),
            );
        }
        for anchor in &self.anchors {
            if !seen.insert(anchor) {
                bail!("WorkSet contains duplicate anchor");
            }
            if anchor.at == WorkAt::Whole
                && parts_by_whole
                    .get(&anchor.whole())
                    .is_some_and(|parts| !parts.is_empty())
            {
                bail!("WorkSet contains Part anchors shadowed by Whole");
            }
            let Some(parts) = records_by_whole.get(&anchor.whole()) else {
                bail!("WorkSet anchor has no backing record");
            };
            if let WorkAt::Part(seq) = anchor.at {
                if !parts.contains(&seq) {
                    bail!("WorkSet Part anchor has no matching part");
                }
            }
        }
        Ok(())
    }

    /// Whether this selection covers an address. A Whole anchor covers every
    /// Part of the same record.
    pub fn contains(&self, anchor: &WorkRef) -> bool {
        self.anchors.iter().any(|selected| {
            selected == anchor
                || (selected.at == WorkAt::Whole && selected.whole() == anchor.whole())
        })
    }

    /// Include a complete record. Whole is the canonical representation for a
    /// record-wide selection, so any narrower anchors for it are removed.
    fn include_whole(&mut self, record: WorkRecord) {
        let whole = record.work_ref.whole();
        self.records.retain(|item| item.work_ref.whole() != whole);
        self.records.push(record);
        self.anchors.retain(|anchor| anchor.whole() != whole);
        self.anchors.push(whole);
    }

    fn include_records(&mut self, records: impl IntoIterator<Item = WorkRecord>) {
        for record in records {
            let whole = record.work_ref.whole();
            if !self
                .anchors
                .iter()
                .any(|anchor| anchor.at == WorkAt::Whole && anchor.whole() == whole)
            {
                self.include_whole(record);
            }
        }
    }

    pub fn apply_target(
        &mut self,
        action: WorkSelectionAction,
        target: WorkSelectionTarget,
        records: impl IntoIterator<Item = WorkRecord>,
    ) {
        match target {
            WorkSelectionTarget::Scope { .. } | WorkSelectionTarget::Many(_) => {
                let selected = records
                    .into_iter()
                    .filter(|record| target.matches(record))
                    .collect();
                match action {
                    WorkSelectionAction::Include => self.include_records(selected),
                    WorkSelectionAction::Toggle => self.toggle_records(selected),
                }
            }
            WorkSelectionTarget::Whole(record) => match action {
                WorkSelectionAction::Include => self.include_whole(record),
                WorkSelectionAction::Toggle => self.toggle_whole(record),
            },
            WorkSelectionTarget::Parts { record, parts } => match action {
                WorkSelectionAction::Include => self.include_parts(record, parts),
                WorkSelectionAction::Toggle => self.toggle_parts(record, parts),
            },
        }
    }

    /// Include selected parts of a record. A Whole anchor already covers them
    /// and remains the only stored representation.
    fn include_parts(&mut self, record: WorkRecord, parts: impl IntoIterator<Item = usize>) {
        let parts: Vec<_> = parts.into_iter().collect();
        if parts.is_empty() {
            return;
        }
        let whole = record.work_ref.whole();
        if !self
            .records
            .iter()
            .any(|item| item.work_ref.whole() == whole)
        {
            self.records.push(record.clone());
        }
        for seq in parts {
            self.anchors.push(whole.with_part(seq));
        }
        self.normalize_anchors();
    }

    /// Toggle a complete record selection.
    fn toggle_whole(&mut self, record: WorkRecord) {
        if self
            .anchors
            .iter()
            .any(|anchor| anchor.at == WorkAt::Whole && anchor.whole() == record.work_ref.whole())
        {
            self.exclude(&record.work_ref);
        } else {
            self.include_whole(record);
        }
    }

    /// Toggle a set of parts. A fully selected set is removed; otherwise the
    /// missing parts are added and a Whole selection remains authoritative.
    fn toggle_parts(&mut self, record: WorkRecord, parts: impl IntoIterator<Item = usize>) {
        let parts: Vec<_> = parts.into_iter().collect();
        if parts.is_empty() {
            return;
        }
        if parts
            .iter()
            .all(|seq| self.contains(&record.work_ref.with_part(*seq)))
        {
            let whole = record.work_ref.whole();
            let remove: HashSet<_> = parts.into_iter().map(|seq| whole.with_part(seq)).collect();
            let had_whole = self
                .anchors
                .iter()
                .any(|anchor| anchor.at == WorkAt::Whole && anchor.whole() == whole);
            let insert_at = self
                .anchors
                .iter()
                .position(|anchor| anchor.whole() == whole);
            self.anchors.retain(|anchor| {
                anchor.whole() != whole || (!had_whole && !remove.contains(anchor))
            });
            if had_whole {
                let remaining = record
                    .parts
                    .iter()
                    .map(|part| whole.with_part(part.seq))
                    .filter(|anchor| !remove.contains(anchor));
                if let Some(index) = insert_at {
                    self.anchors.splice(index..index, remaining);
                }
            }
            self.normalize_anchors();
            if !self.anchors.iter().any(|anchor| anchor.whole() == whole) {
                self.records.retain(|item| item.work_ref.whole() != whole);
            }
        } else {
            self.include_parts(record, parts);
        }
    }

    /// Toggle every record in a scope using the same Whole rule.
    fn toggle_records(&mut self, records: Vec<WorkRecord>) {
        if records.is_empty() {
            return;
        }
        let all_selected = records.iter().all(|record| {
            self.anchors.iter().any(|anchor| {
                anchor.at == WorkAt::Whole && anchor.whole() == record.work_ref.whole()
            })
        });
        if all_selected {
            for record in records {
                self.exclude(&record.work_ref);
            }
        } else {
            for record in records {
                self.include_whole(record);
            }
        }
    }

    /// The part-only subset, preserving anchor order. Whole anchors do not
    /// participate in a block-copy operation.
    pub fn parts_only(&self) -> Option<Self> {
        let anchors: Vec<_> = self
            .anchors()
            .iter()
            .filter(|anchor| anchor.at != WorkAt::Whole)
            .cloned()
            .collect();
        if anchors.is_empty() {
            return None;
        }
        let records = self
            .records
            .iter()
            .filter(|record| {
                anchors
                    .iter()
                    .any(|anchor| anchor.whole() == record.work_ref.whole())
            })
            .cloned()
            .collect();
        Some(Self::from_parts(self.cwd.clone(), records, anchors))
    }

    /// Remove a record and every Part anchor belonging to it.
    pub fn exclude(&mut self, record_ref: &WorkRef) {
        let whole = record_ref.whole();
        self.records
            .retain(|record| record.work_ref.whole() != whole);
        self.anchors.retain(|anchor| anchor.whole() != whole);
    }

    /// Fill in `parts` for any light-loaded record (empty `parts`) whose
    /// session file path is known. Each session file is loaded once (full
    /// view), then matching records are patched in place. Records without a
    /// session path (stdin sets) are already complete and stay untouched.
    pub fn materialize_parts(&mut self) -> Result<()> {
        // Group light records by their session file path, then load each
        // session's full records once and patch matching parts back.
        let mut needed: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, record) in self.records().iter().enumerate() {
            if !record.parts.is_empty() {
                continue;
            }
            let Some(path) = record.session.path.as_deref() else {
                continue;
            };
            needed.entry(path.to_string()).or_default().push(index);
        }

        for (path, indices) in &needed {
            // Any record in the group gives us the namespace; pick the first.
            let provider = self.records()[indices[0]].provider();
            let namespace = crate::record::WorkPath::namespace_for(provider.as_ref());
            let full = load_session_records(namespace, Path::new(path), LoadMode::Full)
                .with_context(|| format!("Failed to load full session {path} for {namespace}"))?;
            for index in indices {
                if let Some(record) = self.records_mut().get_mut(*index) {
                    if let Some(full_record) = full
                        .iter()
                        .find(|r| r.work_ref.path.index() == record.work_ref.path.index())
                    {
                        record.parts = full_record.parts.clone();
                    }
                }
            }
        }
        Ok(())
    }
}

/// Apply the canonical filter pipeline over loaded records and return the
/// selected WorkSet. Shared by the CLI, daemon peer queries, and MCP surfaces.
pub fn apply_filter(
    cwd: PathBuf,
    records: Vec<WorkRecord>,
    anchors: Vec<WorkRef>,
    filter: crate::search::Filter,
) -> Result<WorkSet> {
    let searcher = crate::search::Searcher::new(&records);
    let (hits, truncated) = searcher.search_page(&filter, &anchors, &cwd)?;
    let matches: Vec<HitMeta> = hits
        .iter()
        .map(|hit| HitMeta {
            reference: hit.anchor.clone(),
            score: hit.score,
            matched_part: hit.matched_part,
        })
        .collect();
    let anchors: Vec<WorkRef> = hits.into_iter().map(|hit| hit.anchor).collect();
    let selected_records = records_for_anchors(&records, &anchors);
    let mut set = WorkSet::from_parts(cwd.display().to_string(), selected_records, anchors);
    set.matches = matches;
    set.truncated = truncated;
    Ok(set)
}

pub fn records_for_anchors(records: &[WorkRecord], anchors: &[WorkRef]) -> Vec<WorkRecord> {
    let mut selected = Vec::new();
    let mut seen = HashSet::new();
    for anchor in anchors {
        let record_ref = anchor.whole();
        if !seen.insert(record_ref.clone()) {
            continue;
        }
        if let Some(record) = find_record([records], anchor) {
            selected.push(record.clone());
        }
    }
    selected
}

pub fn find_record<'a, I>(record_sets: I, anchor: &WorkRef) -> Option<&'a WorkRecord>
where
    I: IntoIterator<Item = &'a [WorkRecord]>,
{
    let record_ref = anchor.whole();
    record_sets
        .into_iter()
        .flat_map(|records| records.iter())
        .find(|record| record.work_ref.whole() == record_ref)
}

pub fn require_record<'a, I>(record_sets: I, anchor: &WorkRef) -> Result<&'a WorkRecord>
where
    I: IntoIterator<Item = &'a [WorkRecord]>,
{
    find_record(record_sets, anchor)
        .with_context(|| format!("No record found for ref `{}`", anchor.whole()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::MessageRole;
    use crate::test_fixtures::{message_part, terminal_record};

    fn records() -> Vec<WorkRecord> {
        (0..6)
            .map(|index| {
                let mut record = terminal_record("s1", index + 1, "title", "");
                record.parts = (1..=3)
                    .map(|seq| message_part(seq, MessageRole::Assistant, "body"))
                    .collect();
                record
            })
            .collect()
    }

    /// The pre-linear implementation, kept as the semantic oracle.
    fn legacy_normalize(set: &mut WorkSet) {
        let mut canonical = Vec::with_capacity(set.anchors.len());
        for anchor in set.anchors.drain(..) {
            let whole = anchor.whole();
            if anchor.at == WorkAt::Whole {
                canonical.retain(|existing: &WorkRef| existing.whole() != whole);
                canonical.push(anchor);
            } else if !canonical.iter().any(|existing| {
                existing == &anchor || (existing.at == WorkAt::Whole && existing.whole() == whole)
            }) {
                canonical.push(anchor);
            }
        }
        for record in &set.records {
            if record.parts.is_empty() {
                continue;
            }
            let whole = record.work_ref.whole();
            let complete = record.parts.iter().all(|part| {
                canonical
                    .iter()
                    .any(|anchor| anchor.at == WorkAt::Part(part.seq) && anchor.whole() == whole)
            });
            if !complete || canonical.contains(&whole) {
                continue;
            }
            let first = canonical
                .iter()
                .position(|anchor| anchor.whole() == whole)
                .expect("complete parts must have a matching anchor");
            canonical.retain(|anchor| anchor.whole() != whole);
            canonical.insert(first, whole);
        }
        set.anchors = canonical;
    }

    #[test]
    fn normalization_preserves_legacy_semantics() {
        let records = records();
        let mut state = 0x9E37_79B9_u64;
        for _ in 0..400 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let mut anchors = Vec::new();
            let count = (state % 24) as usize;
            for _ in 0..count {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let record = &records[(state % records.len() as u64) as usize];
                anchors.push(if state & 0x100 != 0 {
                    record.work_ref.whole()
                } else {
                    record
                        .work_ref
                        .with_part((state as usize % record.parts.len()) + 1)
                });
            }
            let mut expected = WorkSet {
                schema_version: WORKSET_SCHEMA_VERSION,
                created_at: String::new(),
                cwd: String::new(),
                name: None,
                records: records.clone(),
                anchors: anchors.clone(),
                matches: Vec::new(),
                truncated: false,
            };
            legacy_normalize(&mut expected);
            let mut actual = WorkSet {
                schema_version: WORKSET_SCHEMA_VERSION,
                created_at: String::new(),
                cwd: String::new(),
                name: None,
                records: records.clone(),
                anchors,
                matches: Vec::new(),
                truncated: false,
            };
            actual.normalize_anchors();
            assert_eq!(actual.anchors, expected.anchors);
        }
    }

    #[test]
    fn apply_filter_records_hit_evidence() {
        let records = records();
        let anchors = records
            .iter()
            .map(|record| record.work_ref.whole())
            .collect();
        let set = apply_filter(
            std::path::PathBuf::from("."),
            records,
            anchors,
            crate::search::Filter {
                rank: Some("body".into()),
                sort: crate::search::Sort::Relevance,
                limit: Some(2),
                ..crate::search::Filter::default()
            },
        )
        .expect("filter");
        assert_eq!(set.matches().len(), 2);
        assert!(set.matches()[0].score.is_some());
        assert_eq!(set.matches()[0].matched_part, Some(1));
        assert!(set.truncated());
    }
}
