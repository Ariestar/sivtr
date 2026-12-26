//! Hash index over one loaded record set.
//!
//! Search, show, zoom, and context expansion all resolve anchors against the
//! same records. A linear scan per anchor turns those paths quadratic on a
//! large WorkSet; this is the one lookup they share.

use std::collections::HashMap;

use super::model::WorkRecord;
use super::refs::{WorkAt, WorkRef};

#[derive(Debug, Clone)]
pub struct RecordIndex<'a> {
    records: &'a [WorkRecord],
    by_ref: HashMap<WorkRef, usize>,
}

impl<'a> RecordIndex<'a> {
    pub fn new(records: &'a [WorkRecord]) -> Self {
        let mut by_ref = HashMap::with_capacity(records.len());
        for (index, record) in records.iter().enumerate() {
            // First occurrence wins, matching a linear `find`.
            by_ref.entry(record.work_ref.clone()).or_insert(index);
        }
        Self { records, by_ref }
    }

    pub fn records(&self) -> &'a [WorkRecord] {
        self.records
    }

    /// Resolve a record or part anchor to the record that owns it.
    pub fn resolve(&self, anchor: &WorkRef) -> Option<&'a WorkRecord> {
        let key = if anchor.at == WorkAt::Whole {
            anchor
        } else {
            &anchor.whole()
        };
        self.by_ref.get(key).map(|&index| &self.records[index])
    }

    pub fn resolve_part(&self, anchor: &WorkRef) -> Option<&'a super::model::WorkPart> {
        let seq = anchor.part()?;
        let record = self.resolve(anchor)?;
        record.parts.iter().find(|part| part.seq == seq)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentProvider;
    use crate::record::model::{MessageRole, WorkSessionRef, WorkTime};
    use crate::test_fixtures::message_part;

    #[test]
    fn resolves_records_and_parts_by_typed_ref() {
        let records = vec![test_record(
            &crate::record::WorkRef::agent(
                crate::agents::AgentProvider::parse("pi").unwrap(),
                "abcdef12",
                2,
            )
            .to_string(),
            "abcdef12",
        )];
        let index = RecordIndex::new(&records);
        let reference = records[0].work_ref.whole();
        assert_eq!(
            index.resolve(&reference).map(|record| &record.work_ref),
            Some(&records[0].work_ref)
        );
        let part = records[0].work_ref.with_part(1);
        assert!(index.resolve_part(&part).is_some());
        assert!(index
            .resolve_part(&records[0].work_ref.with_part(9))
            .is_none());
    }

    fn test_record(work_ref: &str, canonical_id: &str) -> WorkRecord {
        WorkRecord {
            schema_version: 1,
            work_ref: work_ref.parse().expect("record ref"),
            session: WorkSessionRef {
                canonical_id: Some(canonical_id.to_string()),
                path: None,
                provider: Some(AgentProvider::Pi),
            },
            cwd: None,
            time: WorkTime::default(),
            status: None,
            title: "record".to_string(),
            parts: vec![message_part(1, MessageRole::User, "hello")],
        }
    }
}
