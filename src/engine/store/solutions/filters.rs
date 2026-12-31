//! The filters of a group, each tested as early as possible.
use super::{
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    plan::{Calculation, Group},
    slot::Slots,
};
use std::io;

/// Those that no operator has tested yet.
///
/// A filter is for the solutions of its whole group (SPARQL 1.2, 18.3.2.2). But a value stays as it
/// is in all later steps, so a filter gives the same once each of its variables has one.
pub(super) struct Filters<'g> {
    // bounded: by the text of one query.
    left: Vec<&'g Calculation>,
    /// The variables that the group can give a value.
    provided: Option<&'g Slots>,
}
impl<'g> Filters<'g> {
    pub fn of(group: &'g Group) -> Self {
        Self {
            left: group.filters.iter().collect(),
            provided: Some(&group.provided),
        }
    }
    /// For a part of a pattern that cannot test any.
    pub const fn none() -> Self {
        Self {
            left: Vec::new(),
            provided: None,
        }
    }
    pub fn left(&self) -> &[&'g Calculation] {
        &self.left
    }
    /// These columns, and those that the filters need.
    pub fn with_mentioned(&self, mut slots: Slots) -> Slots {
        for filter in &self.left {
            slots.append(&mut filter.mentioned());
        }
        slots
    }
    /// Take out those whose value is known for these solutions.
    fn ready(&mut self, frame: &Frame, bag: &Bag) -> Vec<&'g Calculation> {
        let provided = self.provided;
        let is_ready = |filter: &mut &Calculation| {
            // To ask about patterns is more work, and new terms belong to whole solutions.
            filter.exists.is_empty()
                && filter.naming.is_none()
                && filter.read().iter().all(|slot| {
                    let is_provided = provided.is_some_and(|slots| slots.contains(slot));
                    match frame.given.contains(slot) {
                        true => bag.has(*slot) || frame.fixed.contains_key(slot),
                        false if is_provided => bag.has(*slot) && bag.certain.contains(slot),
                        // It never has a value.
                        false => true,
                    }
                })
        };
        self.left.extract_if(.., is_ready).collect()
    }
}
impl Evaluation {
    /// Test the filters whose value is known. `needed` are the columns for what comes later,
    /// without those of the filters.
    pub(super) async fn keep_early(
        &self,
        frame: &Frame,
        mut bag: Bag,
        filters: &mut Filters<'_>,
        needed: &Slots,
    ) -> io::Result<Bag> {
        let ready = filters.ready(frame, &bag);
        if ready.is_empty() {
            return Ok(bag);
        }
        let certain = bag.certain.clone();
        bag.certain.extend(frame.fixed.keys());
        let needed = filters.with_mentioned(needed.clone());
        // The order in which the next step looks up the rows stays.
        let first = bag.columns.clone();
        let mut evaluation = self.fork();
        let mut kept = evaluation
            .keep_all(frame, bag, &ready, &needed, &first)
            .await?;
        kept.certain = certain;
        Ok(kept)
    }
}
