//! Premises that look into triple terms.
use super::{
    ReasoningError, ReasoningStore, TripleSource,
    join::{Joins, Matches, Step},
    program::{Atom, Bindings, Relation, Slot},
};
use std::cmp::Reverse;

/// What a store knows about the structure of a term.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TripleTermParts<T> {
    /// It is a triple term with this subject, predicate and object.
    Triple([T; 3]),
    /// It is another kind of term.
    Other,
    /// The store cannot tell.
    Unknown,
}

/// When to read a premise, compared with the others: a triple term is taken apart once it
/// is known, and at once. A premise without a known variable waits for those that have one,
/// since it combines all its matches with each partial one.
pub(super) fn rank<T>(premise: &Atom<T>, known: &[bool]) -> (bool, bool, Reverse<usize>) {
    let waits = premise.relation == Relation::TripleTerm && !premise.slots[0].is_known(known);
    let bound = match premise.relation {
        Relation::TripleTerm => usize::MAX,
        _ => premise.bound(known),
    };
    let is_apart = premise.relation != Relation::TripleTerm && !premise.is_joined(known);
    (waits, is_apart, Reverse(bound))
}
impl<S: ReasoningStore, M: Matches<S>> Joins<'_, S, M> {
    /// Extend a partial match by the components of a triple term that it has.
    pub(super) async fn look_into(
        &mut self,
        step: &Step<'_, S::Snapshot>,
        bindings: Bindings<S::Term>,
    ) -> Result<Option<Bindings<S::Term>>, ReasoningError<S::Error>> {
        self.examine().await?;
        let term = match &step.premise.slots[0] {
            Slot::Constant(term) => term,
            Slot::Variable(variable) => {
                let term = bindings[*variable].as_ref();
                term.unwrap_or_else(|| unreachable!("the order puts the term first"))
            }
        };
        let parts = step.relation.triple_term(term).await;
        let [s, p, o] = match parts.map_err(ReasoningError::Storage)? {
            TripleTermParts::Triple(parts) => parts,
            TripleTermParts::Other => return Ok(None),
            TripleTermParts::Unknown => return Err(ReasoningError::UnknownTripleTerm),
        };
        let row = [term.clone(), s, p, o];
        Ok(step.premise.bind(&row, bindings))
    }
}
