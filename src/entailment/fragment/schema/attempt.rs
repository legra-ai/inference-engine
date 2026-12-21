use super::{
    super::{
        Rdfs12FragmentRestriction, Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, Rdfs12SchemaReport,
        Rdfs12ValueReport,
    },
    target_typing::TargetTypings,
};
use crate::{
    entailment::{EntailmentReport, matcher::State},
    reasoning::{RunReport, TermOccurrence},
};

/// Both admitted inputs of one attempt and its cumulative counters.
pub(super) struct Attempt<T> {
    pub source_occurrences: u64,
    pub target_occurrences: u64,
    pub initial_state_steps: u64,
    /// The first target root this procedure cannot prove, only refute.
    pub standard_constraint: Option<TermOccurrence<T>>,
    pub typings: TargetTypings<T>,
    pub structural: RunReport,
    pub values: Rdfs12ValueReport,
    pub work: State,
    pub matching: EntailmentReport,
}
impl<T> Attempt<T> {
    pub fn record(&mut self, matching: EntailmentReport) {
        self.work.steps = matching.steps;
        self.matching = matching;
    }

    pub fn refuted(self, refutation: Rdfs12SchemaRefutation<T>) -> Rdfs12SchemaOutcome<T> {
        Rdfs12SchemaOutcome::NotEntailed {
            report: self.report(),
            refutation,
        }
    }

    /// No checked condition refutes the target in any model of the source.
    pub fn satisfied(mut self) -> Rdfs12SchemaOutcome<T> {
        match self.standard_constraint.take() {
            Some(occurrence) => Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                occurrence,
            },
            None => Rdfs12SchemaOutcome::Entailed(self.report()),
        }
    }

    fn report(&self) -> Rdfs12SchemaReport {
        Rdfs12SchemaReport {
            source_occurrences: self.source_occurrences,
            target_occurrences: self.target_occurrences,
            initial_state_steps: self.initial_state_steps,
            structural: self.structural,
            matching: self.matching,
            search_steps: self.work.steps,
            values: self.values,
        }
    }
}
