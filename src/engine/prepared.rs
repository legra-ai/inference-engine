//! The built-in rules in the form that a run applies, made once for all runs of an engine.
use crate::reasoning::{Reasoner, RuleSelection, RunLimits};
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, PoisonError},
};

/// What was made at the first use of each selection. Clones share it.
///
/// It has nothing of a run: no data, no terms of a store and no limits. The rules depend on the
/// selection alone, so a run cannot get those of another one.
#[derive(Clone, Default)]
pub(crate) struct PreparedRules(
    // bounded: an engine has one selection, and runs it with or without the rules of equality.
    Arc<Mutex<HashMap<RuleSelection, Reasoner>>>,
);
impl PreparedRules {
    /// The rules of a selection for a run with these limits.
    pub fn reasoner(&self, selection: &RuleSelection, limits: RunLimits) -> Reasoner {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Runs that start together wait here for the one that makes it.
        let reasoner = known
            .entry(selection.clone())
            .or_insert_with(|| Reasoner::for_rules(selection, limits));
        reasoner.clone().with_limits(limits)
    }
}
impl fmt::Debug for PreparedRules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedRules").finish_non_exhaustive()
    }
}
