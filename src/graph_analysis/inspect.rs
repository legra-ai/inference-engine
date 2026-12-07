//! Complete bounded Boolean queries over one selected immutable graph.
use super::{DatasetSnapshot, GraphInspectionError, GraphNameCursor, GraphSelection};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{LiteralRole, OccurrenceLimits, Rdf12OccurrenceCursor, TripleCursor, TripleSource},
};
use std::num::NonZeroU64;

/// Storage-independent catalog, node, occurrence and groundness inspection.
///
/// Each Boolean query consumes successful EOF and checks final cancellation,
/// even after finding a matching term or blank. Physical duplicates/order do
/// not change the result. Errors never stand for absence or nongroundness.
#[derive(Clone, Copy, Debug)]
pub struct GraphInspector {
    steps: NonZeroU64,
    occurrences: OccurrenceLimits,
}
impl GraphInspector {
    /// Bound per-query operation calls and recursive traversal separately.
    ///
    /// Operation steps count each catalog/view/scan open, cursor read (including
    /// EOF), and blank lookup. An occurrence-cursor call counts one operation;
    /// its internal root reads/decompositions also obey `OccurrenceLimits`.
    /// Bounded-clone handles and adapter payload/cache budgets remain required.
    pub const fn new(steps: NonZeroU64, occurrences: OccurrenceLimits) -> Self {
        Self { steps, occurrences }
    }

    /// Whether the complete named catalog contains this exact checked name.
    ///
    /// # Errors
    /// Storage, cancellation or operation exhaustion abort without a Boolean.
    pub async fn has_named_graph<D: DatasetSnapshot>(
        &self,
        snapshot: &D,
        name: &D::GraphName,
    ) -> Result<bool, GraphInspectionError<D::Error>> {
        let mut work = Work::new(self.steps);
        work.step(snapshot).await?;
        let mut names = snapshot
            .named_graphs()
            .await
            .map_err(GraphInspectionError::Storage)?;
        work.check(snapshot)?;
        let mut found = false;
        loop {
            work.step(snapshot).await?;
            let next = names.next().await.map_err(GraphInspectionError::Storage)?;
            work.check(snapshot)?;
            let Some(next) = next else { break };
            found |= &next == name;
        }
        work.check(snapshot)?;
        Ok(found)
    }

    /// Whether a term is an asserted subject or object of this selected graph.
    /// Predicates and nested components are not automatically graph nodes.
    ///
    /// # Errors
    /// Missing graph, storage, cancellation or work exhaustion abort the query.
    pub async fn contains_node<D: DatasetSnapshot>(
        &self,
        snapshot: &D,
        selection: &GraphSelection<D::GraphName>,
        term: &D::Term,
    ) -> Result<bool, GraphInspectionError<D::Error>> {
        let mut work = Work::new(self.steps);
        let graph = Self::graph(snapshot, selection, &mut work).await?;
        work.step(snapshot).await?;
        let mut rows = graph
            .scan([None, None, None])
            .await
            .map_err(GraphInspectionError::Storage)?;
        work.check(snapshot)?;
        let mut found = false;
        loop {
            work.step(snapshot).await?;
            let row = rows.next().await.map_err(GraphInspectionError::Storage)?;
            work.check(snapshot)?;
            let Some(row) = row else { break };
            found |= &row[0] == term || &row[2] == term;
        }
        work.check(snapshot)?;
        Ok(found)
    }

    /// Whether this exact term appears directly or recursively, including predicates.
    /// Literal metadata and unasserted nested components do not become assertions.
    ///
    /// # Errors
    /// Missing graph, storage, cancellation or either work/traversal budget aborts.
    pub async fn contains_occurrence<D: DatasetSnapshot>(
        &self,
        snapshot: &D,
        selection: &GraphSelection<D::GraphName>,
        term: &D::Term,
    ) -> Result<bool, GraphInspectionError<D::Error>> {
        self.occurrences(snapshot, selection, Some(term)).await
    }

    /// Whether no direct or nested term occurrence in the selected graph is blank.
    /// Named-graph labels are not terms of their graph. An empty graph is ground.
    ///
    /// # Errors
    /// A blank finding never hides subsequent storage/EOF/cancellation failures.
    pub async fn is_ground<D: DatasetSnapshot>(
        &self,
        snapshot: &D,
        selection: &GraphSelection<D::GraphName>,
    ) -> Result<bool, GraphInspectionError<D::Error>> {
        self.occurrences(snapshot, selection, None).await
    }

    async fn occurrences<D: DatasetSnapshot>(
        &self,
        snapshot: &D,
        selection: &GraphSelection<D::GraphName>,
        query: Option<&D::Term>,
    ) -> Result<bool, GraphInspectionError<D::Error>> {
        let mut work = Work::new(self.steps);
        let graph = Self::graph(snapshot, selection, &mut work).await?;
        work.step(snapshot).await?;
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(GraphInspectionError::Storage)?;
        work.check(snapshot)?;
        let mut cursor =
            Rdf12OccurrenceCursor::new(roots, snapshot, LiteralRole::Source, self.occurrences);
        let mut result = query.is_none();
        loop {
            work.step(snapshot).await?;
            let next = cursor
                .next()
                .await
                .map_err(GraphInspectionError::Occurrence)?;
            work.check(snapshot)?;
            let Some(next) = next else { break };
            if let Some(term) = query {
                result |= &next.term == term;
            } else {
                work.step(snapshot).await?;
                let blank = snapshot
                    .is_blank(&next.term)
                    .await
                    .map_err(GraphInspectionError::Storage)?;
                work.check(snapshot)?;
                result &= !blank;
            }
        }
        work.check(snapshot)?;
        Ok(result)
    }

    async fn graph<D: DatasetSnapshot>(
        snapshot: &D,
        selection: &GraphSelection<D::GraphName>,
        work: &mut Work,
    ) -> Result<D::Graph, GraphInspectionError<D::Error>> {
        work.step(snapshot).await?;
        let graph = match selection {
            GraphSelection::Default => Some(
                snapshot
                    .default_graph()
                    .await
                    .map_err(GraphInspectionError::Storage)?,
            ),
            GraphSelection::Named(name) => snapshot
                .named_graph(name)
                .await
                .map_err(GraphInspectionError::Storage)?,
        };
        work.check(snapshot)?;
        graph.ok_or(GraphInspectionError::MissingGraph)
    }
}
struct Work {
    used: u64,
    maximum: u64,
}
impl Work {
    fn new(maximum: NonZeroU64) -> Self {
        Self {
            used: 0,
            maximum: maximum.get(),
        }
    }
    fn check<D: EntailmentTerms>(
        &self,
        snapshot: &D,
    ) -> Result<(), GraphInspectionError<D::Error>> {
        if snapshot.is_cancelled() {
            Err(GraphInspectionError::Cancelled)
        } else {
            Ok(())
        }
    }
    async fn step<D: EntailmentTerms>(
        &mut self,
        snapshot: &D,
    ) -> Result<(), GraphInspectionError<D::Error>> {
        self.check(snapshot)?;
        if self.used == self.maximum {
            return Err(GraphInspectionError::StepLimit);
        }
        self.used += 1;
        crate::cooperative::checkpoint(self.used).await;
        self.check(snapshot)
    }
}
