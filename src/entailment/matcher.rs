use super::{EntailmentError, EntailmentLimits, EntailmentReport, EntailmentTerms};
use crate::reasoning::{TripleCursor, TripleSource};
use std::future::{Future, Ready};

type Unfiltered<T, E> = fn([T; 3]) -> Ready<Result<bool, EntailmentError<E>>>;

// A native equality service is explicit to the stronger-regime controller and to
// the selected-value negative fragment. Identity-only simple entailment and the
// literal-free checked fragments never opt in.
pub(crate) struct EqualityResult {
    pub(crate) same: bool,
    pub(crate) steps: u64,
}
/// Which bound terms an exact source index may be probed with.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Probes {
    /// Equal terms have one identity.
    Identity,
    /// Equal non-triple terms have one identity; triple terms may not.
    Atoms,
    /// Distinct term identities can be equal: scan and compare.
    Scan,
}
pub(crate) trait MatchingEquality<T, E>: Send {
    fn probes(&self) -> Probes;
    fn equivalent(
        &mut self,
        left: &T,
        right: &T,
        maximum_steps: u64,
    ) -> impl Future<Output = Result<EqualityResult, E>> + Send;
}
struct IdentityEquality;
impl<T: Eq, E: Send> MatchingEquality<T, E> for IdentityEquality {
    fn probes(&self) -> Probes {
        Probes::Identity
    }
    fn equivalent(
        &mut self,
        left: &T,
        right: &T,
        _: u64,
    ) -> impl Future<Output = Result<EqualityResult, E>> + Send {
        std::future::ready(Ok(EqualityResult {
            same: left == right,
            steps: 0,
        }))
    }
}

/// Source-to-target simple entailment by consistent existential graph matching.
pub struct SimpleEntailment {
    limits: EntailmentLimits,
}

struct Selection<F> {
    predicate: Option<F>,
    initial_steps: u64,
}
struct Frame<C> {
    cursor: C,
    checkpoint: usize,
}
pub(super) struct State {
    pub(super) limits: EntailmentLimits,
    pub(super) steps: u64,
}

impl SimpleEntailment {
    /// Select finite target, binding, recursive-worklist and work budgets.
    pub const fn new(limits: EntailmentLimits) -> Self {
        Self { limits }
    }

    /// Decide whether the source graph contains one instance of the target.
    ///
    /// Source/target snapshots and term identity must be immutable for the whole
    /// call. Source triples are streamed through indexed scans. Only explicitly
    /// capped target patterns, bindings, owned cursors and term pairs are retained.
    /// Triple terms are decomposed for substitution and never added as assertions.
    ///
    /// # Errors
    /// Any read failure, cancellation or exhausted cap aborts the decision.
    /// Resource exhaustion must never be interpreted as non-entailment.
    pub async fn check<S, Q, A>(
        &self,
        source: &S,
        target: &Q,
        terms: &A,
    ) -> Result<EntailmentReport, EntailmentError<S::Error>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
    {
        self.check_selected(
            source,
            target,
            terms,
            None::<Unfiltered<S::Term, S::Error>>,
            0,
        )
        .await
    }

    // Selection is internal to checked controllers. Meter every raw row and each
    // metadata selection, even when no pattern will be retained. No second matcher.
    pub(crate) async fn check_selected<S, Q, A, F, Fut>(
        &self,
        source: &S,
        target: &Q,
        terms: &A,
        select: Option<F>,
        initial_steps: u64,
    ) -> Result<EntailmentReport, EntailmentError<S::Error>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
        F: FnMut([S::Term; 3]) -> Fut,
        Fut: Future<Output = Result<bool, EntailmentError<S::Error>>>,
    {
        self.check_selected_by(
            source,
            target,
            terms,
            Selection {
                predicate: select,
                initial_steps,
            },
            &mut IdentityEquality,
        )
        .await
    }

    pub(crate) async fn check_equivalent<S, Q, A>(
        &self,
        source: &S,
        target: &Q,
        terms: &A,
        equality: &mut impl MatchingEquality<S::Term, S::Error>,
    ) -> Result<EntailmentReport, EntailmentError<S::Error>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
    {
        self.check_selected_by(
            source,
            target,
            terms,
            Selection {
                predicate: None::<Unfiltered<S::Term, S::Error>>,
                initial_steps: 0,
            },
            equality,
        )
        .await
    }

    // Checked negative fragments with selected values: one matcher, metered selection.
    pub(crate) async fn check_selected_equivalent<S, Q, A, F, Fut>(
        &self,
        source: &S,
        target: &Q,
        terms: &A,
        select: F,
        initial_steps: u64,
        equality: &mut impl MatchingEquality<S::Term, S::Error>,
    ) -> Result<EntailmentReport, EntailmentError<S::Error>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
        F: FnMut([S::Term; 3]) -> Fut,
        Fut: Future<Output = Result<bool, EntailmentError<S::Error>>>,
    {
        self.check_selected_by(
            source,
            target,
            terms,
            Selection {
                predicate: Some(select),
                initial_steps,
            },
            equality,
        )
        .await
    }

    async fn check_selected_by<S, Q, A, F, Fut>(
        &self,
        source: &S,
        target: &Q,
        terms: &A,
        selection: Selection<F>,
        equality: &mut impl MatchingEquality<S::Term, S::Error>,
    ) -> Result<EntailmentReport, EntailmentError<S::Error>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
        F: FnMut([S::Term; 3]) -> Fut,
        Fut: Future<Output = Result<bool, EntailmentError<S::Error>>>,
    {
        let Selection {
            predicate: mut select,
            initial_steps,
        } = selection;
        if initial_steps > self.limits.steps.get() {
            return Err(EntailmentError::StepLimit);
        }
        let mut state = State {
            limits: self.limits,
            steps: initial_steps,
        };
        state.step(terms).await?;
        let mut cursor = target
            .scan([None, None, None])
            .await
            .map_err(EntailmentError::Storage)?;
        // bounded: reject before retaining more than limits.patterns target tuples.
        let mut patterns = Vec::new();
        loop {
            state.step(terms).await?;
            let tuple = cursor.next().await.map_err(EntailmentError::Storage)?;
            state.cancel(terms)?;
            let Some(tuple) = tuple else {
                break;
            };
            if let Some(select) = &mut select {
                state.step(terms).await?;
                let keep = select(tuple.clone()).await?;
                state.cancel(terms)?;
                if !keep {
                    continue;
                }
            }
            if patterns.len() == self.limits.patterns.get() as usize {
                return Err(EntailmentError::TargetLimit);
            }
            patterns.push(tuple);
        }
        drop(cursor);
        if patterns.is_empty() {
            return Ok(state.report(true, 0));
        }
        // bounded: limits.bindings caps retained existential assignments before insertion.
        let mut bindings = Vec::new();
        // bounded: one owned cursor per capped target pattern; no source relation is collected.
        let mut frames = Vec::new();
        let probe = state
            .probe_by(&patterns[0], &bindings, terms, equality)
            .await?;
        state.step(terms).await?;
        frames.push(Frame {
            cursor: source.scan(probe).await.map_err(EntailmentError::Storage)?,
            checkpoint: 0,
        });
        while let Some(frame) = frames.last_mut() {
            bindings.truncate(frame.checkpoint);
            state.step(terms).await?;
            let tuple = frame
                .cursor
                .next()
                .await
                .map_err(EntailmentError::Storage)?;
            state.cancel(terms)?;
            let Some(tuple) = tuple else {
                frames.pop();
                continue;
            };
            let index = frames.len() - 1;
            if !state
                .bind_by(&patterns[index], &tuple, &mut bindings, terms, equality)
                .await?
            {
                continue;
            }
            if index + 1 == patterns.len() {
                return Ok(state.report(true, patterns.len() as u32));
            }
            let probe = state
                .probe_by(&patterns[index + 1], &bindings, terms, equality)
                .await?;
            state.step(terms).await?;
            frames.push(Frame {
                cursor: source.scan(probe).await.map_err(EntailmentError::Storage)?,
                checkpoint: bindings.len(),
            });
        }
        state.cancel(terms)?;
        Ok(state.report(false, patterns.len() as u32))
    }
}

impl State {
    fn report(&self, entailed: bool, target_triples: u32) -> EntailmentReport {
        EntailmentReport {
            entailed,
            target_triples,
            steps: self.steps,
        }
    }
    fn cancel<A: EntailmentTerms>(&self, terms: &A) -> Result<(), EntailmentError<A::Error>> {
        if terms.is_cancelled() {
            Err(EntailmentError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub(super) async fn step<A: EntailmentTerms>(
        &mut self,
        terms: &A,
    ) -> Result<(), EntailmentError<A::Error>> {
        self.cancel(terms)?;
        if self.steps == self.limits.steps.get() {
            return Err(EntailmentError::StepLimit);
        }
        self.steps += 1;
        crate::cooperative::checkpoint(self.steps).await;
        self.cancel(terms)
    }
    pub(super) async fn probe<A: EntailmentTerms>(
        &mut self,
        pattern: &[A::Term; 3],
        bindings: &[(A::Term, A::Term)],
        terms: &A,
    ) -> Result<[Option<A::Term>; 3], EntailmentError<A::Error>> {
        let mut probe = [None, None, None];
        for (index, term) in pattern.iter().enumerate() {
            self.step(terms).await?;
            if terms
                .is_blank(term)
                .await
                .map_err(EntailmentError::Storage)?
            {
                probe[index] = bindings
                    .iter()
                    .find(|(key, _)| key == term)
                    .map(|(_, value)| value.clone());
            } else if terms
                .triple_term(term)
                .await
                .map_err(EntailmentError::Storage)?
                .is_none()
            {
                probe[index] = Some(term.clone());
            }
            self.cancel(terms)?;
        }
        Ok(probe)
    }
    async fn probe_by<A: EntailmentTerms>(
        &mut self,
        pattern: &[A::Term; 3],
        bindings: &[(A::Term, A::Term)],
        terms: &A,
        equality: &impl MatchingEquality<A::Term, A::Error>,
    ) -> Result<[Option<A::Term>; 3], EntailmentError<A::Error>> {
        match equality.probes() {
            Probes::Identity => self.probe(pattern, bindings, terms).await,
            Probes::Atoms => {
                let mut probe = self.probe(pattern, bindings, terms).await?;
                for slot in &mut probe {
                    let Some(term) = slot else { continue };
                    self.step(terms).await?;
                    if terms
                        .triple_term(term)
                        .await
                        .map_err(EntailmentError::Storage)?
                        .is_some()
                    {
                        *slot = None;
                    }
                }
                Ok(probe)
            }
            Probes::Scan => {
                // No identity-only index may hide a distinct term with equal value.
                self.step(terms).await?;
                Ok([None, None, None])
            }
        }
    }
    pub(super) async fn bind<A: EntailmentTerms>(
        &mut self,
        pattern: &[A::Term; 3],
        tuple: &[A::Term; 3],
        bindings: &mut Vec<(A::Term, A::Term)>,
        terms: &A,
    ) -> Result<bool, EntailmentError<A::Error>> {
        self.bind_by(pattern, tuple, bindings, terms, &mut IdentityEquality)
            .await
    }
    async fn bind_by<A: EntailmentTerms>(
        &mut self,
        pattern: &[A::Term; 3],
        tuple: &[A::Term; 3],
        bindings: &mut Vec<(A::Term, A::Term)>,
        terms: &A,
        equality: &mut impl MatchingEquality<A::Term, A::Error>,
    ) -> Result<bool, EntailmentError<A::Error>> {
        // bounded: limits.terms caps pending pairs, including the initial three slots.
        let mut pending = Vec::new();
        self.push_pairs(&mut pending, pattern, tuple)?;
        while let Some((target, candidate)) = pending.pop() {
            self.step(terms).await?;
            if terms
                .is_blank(&target)
                .await
                .map_err(EntailmentError::Storage)?
            {
                if let Some((_, value)) = bindings.iter().find(|(key, _)| key == &target) {
                    let same = self.compare(value, &candidate, terms, equality).await?;
                    self.cancel(terms)?;
                    if !same {
                        return Ok(false);
                    }
                } else {
                    if bindings.len() == self.limits.bindings.get() as usize {
                        return Err(EntailmentError::BindingLimit);
                    }
                    bindings.push((target, candidate));
                }
            } else if let Some(target) = terms
                .triple_term(&target)
                .await
                .map_err(EntailmentError::Storage)?
            {
                let Some(candidate) = terms
                    .triple_term(&candidate)
                    .await
                    .map_err(EntailmentError::Storage)?
                else {
                    return Ok(false);
                };
                self.push_pairs(&mut pending, &target, &candidate)?;
            } else {
                let same = self.compare(&target, &candidate, terms, equality).await?;
                self.cancel(terms)?;
                if !same {
                    return Ok(false);
                }
            }
            self.cancel(terms)?;
        }
        Ok(true)
    }
    async fn compare<A: EntailmentTerms>(
        &mut self,
        left: &A::Term,
        right: &A::Term,
        terms: &A,
        equality: &mut impl MatchingEquality<A::Term, A::Error>,
    ) -> Result<bool, EntailmentError<A::Error>> {
        let remaining = self.limits.steps.get() - self.steps;
        let result = equality
            .equivalent(left, right, remaining)
            .await
            .map_err(EntailmentError::Storage)?;
        self.cancel(terms)?;
        if result.steps > remaining {
            return Err(EntailmentError::StepLimit);
        }
        self.steps += result.steps;
        Ok(result.same)
    }
    fn push_pairs<T: Clone, E>(
        &self,
        pending: &mut Vec<(T, T)>,
        target: &[T; 3],
        candidate: &[T; 3],
    ) -> Result<(), EntailmentError<E>> {
        if pending.len().saturating_add(3) > self.limits.terms.get() as usize {
            return Err(EntailmentError::TermLimit);
        }
        for (target, candidate) in target.iter().zip(candidate).rev() {
            pending.push((target.clone(), candidate.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "matcher_tests.rs"]
mod tests;
