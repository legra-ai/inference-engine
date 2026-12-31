//! Gives the results of the engine to the runner.
use super::conformance_support::{NotTaken, Sender};
use inference_engine::engine::{Finding, FindingKind, ProblemKind, ResultSink};
use owl2_conformance::conformance_core::product::FactSink;
use rdf_structural_model::Quad;

pub struct Results<'a> {
    sender: Sender<'a>,
    contradiction: bool,
}
impl<'a> Results<'a> {
    pub fn new(facts: &'a mut FactSink) -> Self {
        Self {
            sender: Sender::new(facts),
            contradiction: false,
        }
    }
    pub async fn send(&mut self, facts: &[Quad]) -> Result<(), NotTaken> {
        self.sender.send(facts).await
    }
    pub const fn has_contradiction(&self) -> bool {
        self.contradiction
    }
    /// A broken list is a problem too, but nothing in it contradicts anything.
    fn contradicts(kind: &FindingKind) -> bool {
        use ProblemKind::{AmbiguousList, CyclicList, IncompleteList};
        match kind {
            FindingKind::Problem(IncompleteList | AmbiguousList | CyclicList) => false,
            FindingKind::Problem(kind) => kind.is_violation(),
            _ => false,
        }
    }
}
impl ResultSink for Results<'_> {
    type Error = NotTaken;
    async fn facts(&mut self, facts: Vec<Quad>) -> Result<(), NotTaken> {
        self.send(&facts).await
    }
    async fn finding(&mut self, finding: Finding) -> Result<(), NotTaken> {
        self.contradiction |= Self::contradicts(&finding.kind);
        Ok(())
    }
}
