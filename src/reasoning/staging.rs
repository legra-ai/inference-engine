use super::{Inference, Limit, ReasoningError, ReasoningStore};
use std::num::NonZeroU64;

/// Counts the new tuples of one phase against its output cap.
pub(crate) struct Staging {
    maximum: NonZeroU64,
    inferred: u64,
}
impl Staging {
    pub const fn new(maximum: NonZeroU64) -> Self {
        Self {
            maximum,
            inferred: 0,
        }
    }
    /// New tuples known so far; exact after [`Self::settle`].
    pub const fn inferred(&self) -> u64 {
        self.inferred
    }
    /// Stage one tuple. A new tuple beyond the cap fails the phase, here or at a
    /// later call when the store learns of it late.
    pub async fn stage<S: ReasoningStore>(
        &mut self,
        store: &mut S,
        inference: Inference<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        Self::cancel(store)?;
        if self.inferred == self.maximum.get() {
            let known = store.contains(&inference.triple).await;
            return if known.map_err(ReasoningError::Storage)? {
                Self::cancel(store)
            } else {
                Self::cancel(store)?;
                Err(ReasoningError::LimitExceeded(Limit::Inferred))
            };
        }
        let novel = store.stage(inference).await;
        self.count(novel.map_err(ReasoningError::Storage)?)
    }
    /// Wait until every staged tuple is counted.
    pub async fn settle<S: ReasoningStore>(
        &mut self,
        store: &mut S,
    ) -> Result<(), ReasoningError<S::Error>> {
        let novel = store.settle().await;
        self.count(novel.map_err(ReasoningError::Storage)?)
    }
    fn count<E>(&mut self, novel: u64) -> Result<(), ReasoningError<E>> {
        self.inferred += novel;
        if self.inferred > self.maximum.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Inferred));
        }
        Ok(())
    }
    fn cancel<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}
