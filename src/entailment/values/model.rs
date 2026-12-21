use super::Denotation;
use crate::{
    entailment::{
        matcher::{EqualityResult, MatchingEquality, Probes},
        numeric::{compare::Comparison, values::ValueError},
    },
    reasoning::{LiteralTermAccess, TripleCursor, TripleSource},
};

/// The closure plus the datatype typings a value assignment adds.
///
/// A constrained resource denoting a value is typed by every datatype of that
/// value's profile; the closure already holds its entailed typings.
pub(in crate::entailment) struct ModelGraph<'a, S: TripleSource> {
    pub closure: &'a S,
    // bounded: constrained resources times mapped datatypes.
    pub typings: &'a [[S::Term; 3]],
}
impl<S: TripleSource> TripleSource for ModelGraph<'_, S> {
    type Term = S::Term;
    type Error = S::Error;
    type Cursor = ModelCursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<S::Term>; 3]) -> Result<Self::Cursor, S::Error> {
        let rows = self.closure.scan(pattern.clone()).await?;
        // bounded: a filtered copy of the bounded assignment typings.
        let extra: Vec<_> = self
            .typings
            .iter()
            .filter(|row| {
                row.iter()
                    .zip(&pattern)
                    .all(|(term, probe)| probe.as_ref().is_none_or(|p| p == term))
            })
            .cloned()
            .collect();
        Ok(ModelCursor {
            rows: Some(rows),
            extra: extra.into_iter(),
        })
    }
}

pub(in crate::entailment) struct ModelCursor<C: TripleCursor> {
    rows: Option<C>,
    extra: std::vec::IntoIter<[C::Term; 3]>,
}
impl<C: TripleCursor> TripleCursor for ModelCursor<C> {
    type Term = C::Term;
    type Error = C::Error;
    async fn next(&mut self) -> Result<Option<[C::Term; 3]>, C::Error> {
        if let Some(rows) = self.rows.as_mut() {
            if let Some(row) = rows.next().await? {
                return Ok(Some(row));
            }
            self.rows = None;
        }
        Ok(self.extra.next())
    }
}

/// Term equality in one value model: constrained resources compare by their
/// assigned denotation, literals by value, everything else by identity.
pub(in crate::entailment) struct ModelEquality<'a, 'b, A: LiteralTermAccess> {
    pub comparison: &'b mut Comparison<'a, A>,
    // bounded: one entry per constrained resource.
    pub assignment: &'b [(A::Term, Denotation)],
}
impl<A: LiteralTermAccess> ModelEquality<'_, '_, A> {
    fn denotation(&self, term: &A::Term) -> Option<&Denotation> {
        self.assignment
            .iter()
            .find(|(resource, _)| resource == term)
            .map(|(_, denotation)| denotation)
    }
}
impl<A: LiteralTermAccess> MatchingEquality<A::Term, ValueError<A::Error>>
    for ModelEquality<'_, '_, A>
{
    fn probes(&self) -> Probes {
        Probes::Scan
    }
    async fn equivalent(
        &mut self,
        left: &A::Term,
        right: &A::Term,
        maximum_steps: u64,
    ) -> Result<EqualityResult, ValueError<A::Error>> {
        let (named, other) = match (self.denotation(left), self.denotation(right)) {
            (Some(a), Some(b)) => {
                return Ok(EqualityResult {
                    same: a == b,
                    steps: 1,
                });
            }
            (None, None) => {
                return self.comparison.equivalent(left, right, maximum_steps).await;
            }
            (Some(Denotation::Named(value)), None) => (value.clone(), right),
            (None, Some(Denotation::Named(value))) => (value.clone(), left),
            (Some(Denotation::Token { .. }), None) | (None, Some(Denotation::Token { .. })) => {
                return Ok(EqualityResult {
                    same: false,
                    steps: 1,
                });
            }
        };
        let (value, steps) = self.comparison.value_of(other, maximum_steps).await?;
        Ok(EqualityResult {
            same: value.as_ref() == Some(&named),
            steps,
        })
    }
}
