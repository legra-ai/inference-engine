//! Filters that a join tests, and values that it calculates, before all of its premises are read.
use super::rule::Step;
use crate::{
    engine::id::Id,
    reasoning::program::{Calculation, Slot},
};
use std::collections::HashSet;

/// What a join calculates, in the order in which it does so.
pub(super) struct Calculations {
    /// For each step, the filters that can be tested after it, then the values that the next one
    /// needs, and then the filters that have one of these. A match that is dropped calculates and
    /// reads nothing more.
    // bounded: the filters of one finite rule.
    early: Vec<Vec<Calculation<Id>>>,
    /// All others, once every premise is read.
    // bounded: as those of the rule.
    pub last: Vec<Calculation<Id>>,
}
impl Calculations {
    /// `calculations` are in the order of the rule, which has some number of variables.
    pub fn new(calculations: Vec<Calculation<Id>>, steps: &[Step], variables: usize) -> Self {
        // After which step a variable has its value, and whether that is calculated then.
        // bounded: the variables of one finite rule.
        let mut known_after = vec![None; variables];
        // bounded: as the calculations.
        let mut advanced = HashSet::new();
        // bounded: as the calculations, for finitely many steps.
        let mut early = vec![Vec::new(); steps.len()];
        // bounded: as `early`.
        let mut ahead = vec![Vec::new(); steps.len()];
        for (place, step) in steps.iter().enumerate() {
            for one in &step.ahead {
                // The first step has nothing before it from which a value could come.
                known_after[one.variable].get_or_insert((place - 1, true));
                advanced.insert(one.place);
                ahead[place - 1].push(one.calculation.clone());
            }
            for variable in step.variables() {
                known_after[variable].get_or_insert((place, false));
            }
        }
        let mut last = Vec::new();
        for (number, calculation) in calculations.into_iter().enumerate() {
            if advanced.contains(&number) {
                continue;
            }
            let place = match &calculation {
                Calculation::Keep(condition) => {
                    let mut place = Some((0, false));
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
            let filters = place.and_then(|(place, is_ahead)| {
                let filters = if is_ahead { &mut ahead } else { &mut early };
                filters.get_mut(place)
            });
            match filters {
                Some(filters) => filters.push(calculation),
                None => last.push(calculation),
            }
        }
        for (filters, ahead) in early.iter_mut().zip(ahead) {
            filters.extend(ahead);
        }
        Self { early, last }
    }
    /// The filters and values for matches of the first `depth` steps, which no step before has tested.
    pub fn after(&self, depth: usize) -> &[Calculation<Id>] {
        let last_step = depth.checked_sub(1);
        last_step.map_or(&[], |step| &self.early[step])
    }
}
