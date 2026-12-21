//! One value case's equalities: graphs and terms seen through representatives.
use crate::{
    entailment::{
        EntailmentTerms, IriTermAccess,
        matcher::{EqualityResult, MatchingEquality, Probes},
    },
    reasoning::{TripleCursor, TripleSource},
};
use std::num::NonZeroU32;

/// Resources a value case makes equal, each class with one representative.
///
/// bounded: at most `ValueModelLimits::resources` merged terms.
#[derive(Clone)]
pub(in crate::entailment) struct Quotient<T> {
    classes: Vec<EqualityClass<T>>,
}
#[derive(Clone)]
struct EqualityClass<T> {
    representative: T,
    // Every member, the representative included.
    members: Vec<T>,
}
impl<T> Default for Quotient<T> {
    fn default() -> Self {
        Self {
            classes: Vec::new(),
        }
    }
}
impl<T: Clone + Eq> Quotient<T> {
    /// Whether no two terms are equal.
    pub fn is_identity(&self) -> bool {
        self.classes.is_empty()
    }

    fn class(&self, term: &T) -> Option<&EqualityClass<T>> {
        self.classes
            .iter()
            .find(|class| class.members.contains(term))
    }

    /// The term standing for `term` in this case.
    pub fn representative<'a>(&'a self, term: &'a T) -> &'a T {
        self.class(term).map_or(term, |class| &class.representative)
    }

    /// Whether `term` is equal to another term.
    pub fn is_merged(&self, term: &T) -> bool {
        self.class(term).is_some()
    }

    /// Equate the classes of two terms; `representative` stands for both.
    pub fn merge(&mut self, representative: T, other: &T) {
        let mut members = Vec::new();
        for term in [&representative, other] {
            if members.contains(term) {
                continue;
            }
            match self.classes.iter().position(|c| c.members.contains(term)) {
                Some(index) => members.append(&mut self.classes.swap_remove(index).members),
                None => members.push(term.clone()),
            }
        }
        self.classes.push(EqualityClass {
            representative,
            members,
        });
    }

    fn map(&self, row: [T; 3]) -> [T; 3] {
        if self.is_identity() {
            return row;
        }
        row.map(|term| self.representative(&term).clone())
    }
}

/// A graph with every term replaced by its representative.
///
/// A probe with a representative reads the rows of every member of its class.
/// Rows equal after replacement are repeated, which rules and matching allow.
pub(in crate::entailment) struct QuotientSource<'a, S: TripleSource> {
    pub source: &'a S,
    pub quotient: &'a Quotient<S::Term>,
}
impl<'a, S: TripleSource> TripleSource for QuotientSource<'a, S> {
    type Term = S::Term;
    type Error = S::Error;
    type Cursor = QuotientCursor<'a, S>;
    async fn scan(&self, pattern: [Option<S::Term>; 3]) -> Result<Self::Cursor, S::Error> {
        // bounded: the members of at most three equality classes.
        let slots = pattern.map(|slot| match slot {
            None => vec![None],
            Some(term) => match self.quotient.class(&term) {
                None => vec![Some(term)],
                Some(class) => class.members.iter().cloned().map(Some).collect(),
            },
        });
        let mut cursor = QuotientCursor {
            source: self.source,
            quotient: self.quotient,
            slots,
            probe: 0,
            rows: None,
        };
        // Opening fails here, as for the source itself; later members open in turn.
        if let Some(first) = cursor.pattern() {
            cursor.rows = Some(self.source.scan(first).await?);
        }
        Ok(cursor)
    }
}

/// Streams the member probes of one quotient scan, one open cursor at a time.
pub(in crate::entailment) struct QuotientCursor<'a, S: TripleSource> {
    source: &'a S,
    quotient: &'a Quotient<S::Term>,
    slots: [Vec<Option<S::Term>>; 3],
    probe: usize,
    rows: Option<S::Cursor>,
}
impl<S: TripleSource> QuotientCursor<'_, S> {
    // The mixed-radix digits of `probe` select one member per slot.
    fn pattern(&self) -> Option<[Option<S::Term>; 3]> {
        let mut rest = self.probe;
        let pattern = [0, 1, 2].map(|i| {
            let slot = &self.slots[i];
            let member = slot[rest % slot.len()].clone();
            rest /= slot.len();
            member
        });
        (rest == 0).then_some(pattern)
    }
}
impl<S: TripleSource> TripleCursor for QuotientCursor<'_, S> {
    type Term = S::Term;
    type Error = S::Error;
    async fn next(&mut self) -> Result<Option<[S::Term; 3]>, S::Error> {
        loop {
            if let Some(rows) = self.rows.as_mut() {
                if let Some(row) = rows.next().await? {
                    return Ok(Some(self.quotient.map(row)));
                }
                self.rows = None;
                self.probe += 1;
            }
            let Some(pattern) = self.pattern() else {
                return Ok(None);
            };
            self.rows = Some(self.source.scan(pattern).await?);
        }
    }
}

/// Term access whose triple-term components are representatives.
pub(in crate::entailment) struct QuotientTerms<'a, A: EntailmentTerms> {
    pub access: &'a A,
    pub quotient: &'a Quotient<A::Term>,
}
impl<A: EntailmentTerms> QuotientTerms<'_, A> {
    /// Whether an equality of this case applies inside the triple term `term`.
    pub async fn is_congruence_affected(&self, term: &A::Term) -> Result<bool, A::Error> {
        if self.quotient.is_identity() {
            return Ok(false);
        }
        // bounded: components of one finite, already admitted triple term.
        let mut pending = vec![term.clone()];
        while let Some(term) = pending.pop() {
            if let Some(components) = self.access.triple_term(&term).await? {
                for component in components {
                    if self.quotient.is_merged(&component) {
                        return Ok(true);
                    }
                    pending.push(component);
                }
            }
        }
        Ok(false)
    }
}
impl<A: EntailmentTerms> EntailmentTerms for QuotientTerms<'_, A> {
    type Term = A::Term;
    type Error = A::Error;
    async fn is_blank(&self, term: &A::Term) -> Result<bool, A::Error> {
        self.access.is_blank(term).await
    }
    async fn triple_term(&self, term: &A::Term) -> Result<Option<[A::Term; 3]>, A::Error> {
        Ok(self
            .access
            .triple_term(term)
            .await?
            .map(|triple| self.quotient.map(triple)))
    }
    fn is_cancelled(&self) -> bool {
        self.access.is_cancelled()
    }
}
impl<A: IriTermAccess> IriTermAccess for QuotientTerms<'_, A> {
    type Iri<'a>
        = A::Iri<'a>
    where
        Self: 'a;
    async fn iri<'a>(
        &'a self,
        term: &'a A::Term,
        maximum_bytes: NonZeroU32,
    ) -> Result<Option<Self::Iri<'a>>, A::Error> {
        self.access.iri(term, maximum_bytes).await
    }
}

/// Term equality of one case between representatives: identity, extended to
/// triple terms with equal components.
pub(in crate::entailment) struct QuotientEquality<'a, A: EntailmentTerms>(
    pub &'a QuotientTerms<'a, A>,
);
impl<A: EntailmentTerms> MatchingEquality<A::Term, A::Error> for QuotientEquality<'_, A> {
    fn probes(&self) -> Probes {
        if self.0.quotient.is_identity() {
            Probes::Identity
        } else {
            Probes::Atoms
        }
    }
    async fn equivalent(
        &mut self,
        left: &A::Term,
        right: &A::Term,
        maximum_steps: u64,
    ) -> Result<EqualityResult, A::Error> {
        if left == right || self.0.quotient.is_identity() {
            return Ok(EqualityResult {
                same: left == right,
                steps: 0,
            });
        }
        let mut steps = 0_u64;
        // bounded: one frame per nesting level of two finite triple terms.
        let mut pending = vec![(left.clone(), right.clone())];
        while let Some((left, right)) = pending.pop() {
            steps += 1;
            // More steps than allowed make the matcher report its step limit.
            if steps > maximum_steps {
                break;
            }
            if left == right {
                continue;
            }
            let (Some(left), Some(right)) = (
                self.0.triple_term(&left).await?,
                self.0.triple_term(&right).await?,
            ) else {
                return Ok(EqualityResult { same: false, steps });
            };
            pending.extend(left.into_iter().zip(right));
        }
        Ok(EqualityResult { same: true, steps })
    }
}
