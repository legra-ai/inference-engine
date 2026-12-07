//! Iterative positive joins over immutable selected relations, with bounded path state.
use super::{
    Limit, ReasoningError, ReasoningStore, TripleCursor, TripleSource,
    plan::{Bindings, Pattern},
};
use std::num::NonZeroU64;

struct Frame<T, C> {
    cursor: C,
    before: Bindings<T>,
    tuple: Option<[T; 3]>,
}

pub(super) struct JoinCursor<'a, P: TripleSource> {
    source: &'a P,
    patterns: &'a [Pattern<P::Term>],
    // bounded: one cursor, fixed-size binding and premise per compiled rule atom.
    // Callers supply fixed, finite shared rule descriptions, never graph relations.
    frames: Vec<Frame<P::Term, P::Cursor>>,
    matched: Option<Bindings<P::Term>>,
    started: bool,
}
impl<'a, P: TripleSource> JoinCursor<'a, P> {
    pub fn new(source: &'a P, patterns: &'a [Pattern<P::Term>]) -> Self {
        assert!(
            !patterns.is_empty(),
            "compiled positive joins have a premise"
        );
        Self {
            source,
            patterns,
            frames: Vec::with_capacity(patterns.len()),
            matched: None,
            started: false,
        }
    }

    /// Emit one consistent substitution; resume the same cursor path on the next call.
    /// After an error discard the join and all semantic output from its attempt.
    pub async fn next<S>(
        &mut self,
        store: &mut S,
        examined: &mut u64,
        limit: NonZeroU64,
    ) -> Result<bool, ReasoningError<P::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error>,
    {
        self.matched = None;
        Self::cancel(store)?;
        if !self.started {
            self.started = true;
            self.push(std::array::from_fn(|_| None), store).await?;
        }
        while !self.frames.is_empty() {
            Self::cancel(store)?;
            let row = self
                .frames
                .last_mut()
                .expect("active join frame")
                .cursor
                .next()
                .await
                .map_err(ReasoningError::Storage)?;
            Self::cancel(store)?;
            let Some(row) = row else {
                self.frames.pop();
                continue;
            };
            if *examined >= limit.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Matches));
            }
            *examined += 1;
            crate::cooperative::checkpoint(*examined).await;
            Self::cancel(store)?;
            let depth = self.frames.len() - 1;
            let frame = &mut self.frames[depth];
            let pattern = &self.patterns[depth];
            if pattern
                .probe(&frame.before)
                .iter()
                .zip(&row)
                .any(|(bound, term)| bound.as_ref().is_some_and(|bound| bound != term))
            {
                return Err(ReasoningError::InvalidProbe);
            }
            let Some(bindings) = pattern.bind(&row, frame.before.clone()) else {
                continue;
            };
            frame.tuple = Some(row);
            if self.frames.len() == self.patterns.len() {
                self.matched = Some(bindings);
                return Ok(true);
            }
            self.push(bindings, store).await?;
        }
        Self::cancel(store)?;
        Ok(false)
    }
    pub fn bindings(&self) -> &Bindings<P::Term> {
        self.matched
            .as_ref()
            .expect("bindings follow a successful join read")
    }
    pub fn premises<const N: usize>(&self) -> [[P::Term; 3]; N] {
        assert!(
            self.matched.is_some(),
            "premises follow a successful join read"
        );
        assert_eq!(
            N,
            self.patterns.len(),
            "proof arity equals compiled body arity"
        );
        std::array::from_fn(|i| {
            self.frames[i]
                .tuple
                .as_ref()
                .expect("selected premise")
                .clone()
        })
    }
    async fn push<S>(
        &mut self,
        bindings: Bindings<P::Term>,
        store: &mut S,
    ) -> Result<(), ReasoningError<P::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error>,
    {
        Self::cancel(store)?;
        let cursor = self
            .source
            .scan(self.patterns[self.frames.len()].probe(&bindings))
            .await
            .map_err(ReasoningError::Storage)?;
        Self::cancel(store)?;
        self.frames.push(Frame {
            cursor,
            before: bindings,
            tuple: None,
        });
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
