//! Where statements come from, and where results go.
use super::finding::Finding;
use rdf_structural_model::Quad;
use std::{convert::Infallible, error::Error};

/// Gives the statements of a run.
///
/// It is polled in the task of the caller, and asked only when the engine has room.
pub trait StatementSource: Send {
    /// Why there are no more statements.
    type Error: Error + Send + Sync + 'static;
    /// The next statements, as many as the source likes, or `None` at the end.
    fn next(&mut self) -> impl Future<Output = Result<Option<Vec<Quad>>, Self::Error>> + Send;
}

/// Takes what a run finds.
///
/// It is polled in the task of the caller. While it waits, the engine waits too, once its
/// queues are full.
pub trait ResultSink: Send {
    /// Why the sink takes nothing more.
    type Error: Error + Send + Sync + 'static;
    /// Facts that follow from the statements and are not among them. Each comes once, in any
    /// order. A run for findings alone has none. With
    /// [`Engine::report_in`](super::Engine::report_in) the statements about findings come here
    /// too.
    fn facts(&mut self, facts: Vec<Quad>) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// One finding. See [`Engine::run`](super::Engine::run) for their order.
    fn finding(&mut self, finding: Finding)
    -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Statements that are in memory, or that an iterator makes.
#[derive(Clone, Debug)]
pub struct Statements<I>(I);
impl<I: Iterator<Item = Quad>> Statements<I> {
    /// Statements that are given to the engine together.
    const TOGETHER: usize = 1024;

    /// The statements in this order.
    pub fn new(statements: impl IntoIterator<IntoIter = I>) -> Self {
        Self(statements.into_iter())
    }
}
impl<I: Iterator<Item = Quad> + Send> StatementSource for Statements<I> {
    type Error = Infallible;
    async fn next(&mut self) -> Result<Option<Vec<Quad>>, Infallible> {
        let next: Vec<_> = self.0.by_ref().take(Self::TOGETHER).collect();
        Ok((!next.is_empty()).then_some(next))
    }
}

/// Keeps all results in memory, for small runs.
#[derive(Clone, Debug, Default)]
pub struct Collected {
    /// The facts, in the order in which they came.
    pub facts: Vec<Quad>,
    /// The findings, in the order of a report.
    pub findings: Vec<Finding>,
}
impl ResultSink for Collected {
    type Error = Infallible;
    async fn facts(&mut self, facts: Vec<Quad>) -> Result<(), Infallible> {
        self.facts.extend(facts);
        Ok(())
    }
    async fn finding(&mut self, finding: Finding) -> Result<(), Infallible> {
        self.findings.push(finding);
        Ok(())
    }
}
