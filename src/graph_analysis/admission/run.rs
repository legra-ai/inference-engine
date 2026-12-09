//! Iterative indexed set construction and repeated-declaration equality proof.
use super::{
    AdmissionError, DatasetDeclarations, DatasetSetStore, GraphDeclarationCursor, GraphEntry,
    MemberMark,
};
use crate::reasoning::{TripleCursor, TripleSource};
type Failure<D, W> =
    AdmissionError<
        <D as DatasetDeclarations>::Error,
        <W as DatasetSetStore<
            <D as DatasetDeclarations>::Name,
            <D as DatasetDeclarations>::Term,
        >>::Error,
    >;
pub(super) struct Context<'a, D: DatasetDeclarations, W: DatasetSetStore<D::Name, D::Term>> {
    pub input: &'a D,
    pub store: &'a mut W,
    pub remaining: u64,
    pub used: u64,
    pub ordinal: u64,
    pub conflict: bool,
}
impl<D: DatasetDeclarations, W: DatasetSetStore<D::Name, D::Term>> Context<'_, D, W> {
    async fn step(&mut self) -> Result<(), Failure<D, W>> {
        if self.input.is_cancelled() {
            return Err(AdmissionError::Cancelled);
        }
        if self.remaining == 0 {
            return Err(AdmissionError::WorkLimit);
        }
        self.remaining -= 1;
        self.used = self
            .used
            .checked_add(1)
            .ok_or(AdmissionError::CounterOverflow)?;
        crate::cooperative::checkpoint(self.used).await;
        if self.input.is_cancelled() {
            return Err(AdmissionError::Cancelled);
        }
        Ok(())
    }
    pub async fn run(&mut self) -> Result<(), Failure<D, W>> {
        self.step().await?;
        let default = self
            .input
            .default_graph()
            .await
            .map_err(AdmissionError::Source)?;
        self.step().await?;
        let entry = self
            .store
            .entry(None)
            .await
            .map_err(AdmissionError::Storage)?;
        if !entry.is_new {
            return Err(AdmissionError::ProviderInvariant);
        }
        self.graph(default, entry).await?;
        self.step().await?;
        let mut names = self
            .input
            .named_graphs()
            .await
            .map_err(AdmissionError::Source)?;
        loop {
            self.step().await?;
            let Some((name, graph)) = names.next().await.map_err(AdmissionError::Source)? else {
                break;
            };
            self.step().await?;
            let entry = self
                .store
                .entry(Some(&name))
                .await
                .map_err(AdmissionError::Storage)?;
            self.graph(graph, entry).await?;
        }
        if self.input.is_cancelled() {
            return Err(AdmissionError::Cancelled);
        }
        if self.conflict {
            return Err(AdmissionError::ConflictingNamedGraph);
        }
        Ok(())
    }
    async fn graph(
        &mut self,
        graph: D::Graph,
        entry: GraphEntry<W::Slot>,
    ) -> Result<(), Failure<D, W>> {
        self.ordinal = self
            .ordinal
            .checked_add(1)
            .ok_or(AdmissionError::CounterOverflow)?;
        self.step().await?;
        let mut rows = graph
            .scan([None, None, None])
            .await
            .map_err(AdmissionError::Source)?;
        let mut count = 0u64;
        loop {
            self.step().await?;
            let Some(triple) = rows.next().await.map_err(AdmissionError::Source)? else {
                break;
            };
            self.step().await?;
            let novel = if entry.is_new {
                self.store
                    .insert(&entry.slot, &triple)
                    .await
                    .map_err(AdmissionError::Storage)?
            } else {
                match self
                    .store
                    .mark(&entry.slot, self.ordinal, &triple)
                    .await
                    .map_err(AdmissionError::Storage)?
                {
                    MemberMark::Absent => {
                        self.conflict = true;
                        false
                    }
                    MemberMark::First => true,
                    MemberMark::Repeated => false,
                }
            };
            if novel {
                count = count
                    .checked_add(1)
                    .ok_or(AdmissionError::CounterOverflow)?;
            }
        }
        if self.input.is_cancelled() {
            return Err(AdmissionError::Cancelled);
        }
        if entry.is_new {
            self.step().await?;
            self.store
                .seal_graph(&entry.slot, count)
                .await
                .map_err(AdmissionError::Storage)?;
        } else if count != entry.unique_triples {
            self.conflict = true;
        }
        Ok(())
    }
}
