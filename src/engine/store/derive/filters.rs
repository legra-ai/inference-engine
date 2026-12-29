//! Filters that a join tests before all of its premises are read.
use super::rule::Step;
use crate::{
    engine::id::Id,
    reasoning::program::{Calculation, Slot},
};

/// What a join calculates, in the order in which it does so.
pub(super) struct Calculations {
    /// For each step, the filters that can be tested after it. A match that they drop reads
    /// nothing for the steps that follow.
    // bounded: the filters of one finite rule.
    early: Vec<Vec<Calculation<Id>>>,
    /// All others, once every premise is read.
    // bounded: as those of the rule.
    pub last: Vec<Calculation<Id>>,
}
impl Calculations {
    /// `calculations` are in the order of the rule, which has some number of variables.
    pub fn new(calculations: Vec<Calculation<Id>>, steps: &[Step], variables: usize) -> Self {
        // bounded: the variables of one finite rule.
        let mut known_after = vec![None; variables];
        for (place, step) in steps.iter().enumerate() {
            for variable in step.variables() {
                known_after[variable].get_or_insert(place);
            }
        }
        let mut early = vec![Vec::new(); steps.len()];
        let mut last = Vec::new();
        for calculation in calculations {
            let place = match &calculation {
                Calculation::Keep(condition) => {
                    let mut place = Some(0);
                    condition.visit(&mut |slot| {
                        if let Slot::Variable(variable) = slot {
                            let known = known_after[*variable];
                            place = place.zip(known).map(|(place, known)| place.max(known));
                        }
                    });
                    place
                }
                Calculation::Set(..) | Calculation::Meet(..) => None,
            };
            match place.and_then(|place| early.get_mut(place)) {
                Some(filters) => filters.push(calculation),
                None => last.push(calculation),
            }
        }
        Self { early, last }
    }
    /// The filters for matches of the first `depth` steps, which no step before has tested.
    pub fn after(&self, depth: usize) -> &[Calculation<Id>] {
        let last_step = depth.checked_sub(1);
        last_step.map_or(&[], |step| &self.early[step])
    }
}
