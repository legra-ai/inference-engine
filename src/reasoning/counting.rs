//! Rules with a premise about the number that a literal is.
//!
//! OWL 2 RL names literals such as `"0"^^xsd:nonNegativeInteger`. A literal is what its
//! value is, so a rule is applied for each literal with the value.
use super::{
    Cardinality, Limit, ReasoningError, ReasoningStore, TripleCursor, TripleSource,
    program::{Atom, Relation, Rule, Slot},
};
use std::num::NonZeroU64;

/// A rule of which one variable has to be a literal with a certain value.
pub(super) struct CountingRule<T> {
    rule: Rule<T>,
    literal: usize,
}
impl<T: Clone + Eq> CountingRule<T> {
    /// The rule without its premise about a literal. `None` if it has no such premise.
    pub fn of(rule: &Rule<T>) -> Option<Self> {
        let place = rule.premises.iter().position(|premise| {
            matches!(
                premise.relation,
                Relation::ZeroCardinality | Relation::OneCardinality
            )
        });
        let place = place?;
        let mut rule = rule.clone();
        match rule.premises.remove(place).slots[..] {
            [Slot::Variable(literal)] => Some(Self { rule, literal }),
            _ => unreachable!("the shared catalogue has a variable for the literal"),
        }
    }
    /// The rule for one literal.
    fn with(&self, literal: &T) -> Rule<T> {
        let slot = |slot: &Slot<T>| match slot {
            Slot::Variable(variable) if *variable == self.literal => {
                Slot::Constant(literal.clone())
            }
            slot => slot.clone(),
        };
        let filled = |atom: &Atom<T>| Atom {
            relation: atom.relation,
            slots: atom.slots.iter().map(slot).collect(),
        };
        Rule {
            premises: self.rule.premises.iter().map(filled).collect(),
            ..self.rule.clone()
        }
    }
}

/// Goes through the literals that a rule can be about. Its first premise has the literal
/// as its object.
pub(super) struct Literals<'a, P: TripleSource> {
    rule: &'a CountingRule<P::Term>,
    wanted: Cardinality,
    rows: P::Cursor,
    /// Most stores have the rows with one object together.
    last: Option<P::Term>,
}
impl<'a, P: TripleSource> Literals<'a, P> {
    /// Rules that are made together.
    const BATCH: usize = 16;

    pub async fn open(
        rule: &'a CountingRule<P::Term>,
        wanted: Cardinality,
        view: &P,
    ) -> Result<Self, ReasoningError<P::Error>> {
        let pattern = rule.rule.premises[0].probe(&rule.rule.unbound());
        Ok(Self {
            rule,
            wanted,
            rows: view.scan(pattern).await.map_err(ReasoningError::Storage)?,
            last: None,
        })
    }
    /// The rules for the next literals with the value. None after the last one. A literal
    /// can come again if the store does not have its rows together.
    pub async fn rules<S>(
        &mut self,
        store: &mut S,
        examined: &mut u64,
        limit: NonZeroU64,
    ) -> Result<Vec<Rule<S::Term>>, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error>,
    {
        // bounded: BATCH literals.
        let mut found: Vec<S::Term> = Vec::new();
        while found.len() < Self::BATCH {
            let row = self.rows.next().await.map_err(ReasoningError::Storage)?;
            let Some([_, _, literal]) = row else {
                break;
            };
            *examined = examined.saturating_add(1);
            if *examined > limit.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Matches));
            }
            crate::cooperative::checkpoint(*examined).await;
            if store.is_cancelled() {
                return Err(ReasoningError::Cancelled);
            }
            if self.last.as_ref() == Some(&literal) || found.contains(&literal) {
                continue;
            }
            let value = store.cardinality(&literal).await;
            match value.map_err(ReasoningError::Storage)? {
                Cardinality::Unknown => return Err(ReasoningError::UnknownCardinality),
                value if value == self.wanted => found.push(literal.clone()),
                _ => {}
            }
            self.last = Some(literal);
        }
        Ok(found
            .iter()
            .map(|literal| self.rule.with(literal))
            .collect())
    }
}
