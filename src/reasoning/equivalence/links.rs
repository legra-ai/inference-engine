//! A union-find of which each link is a proven fact.
use super::{RepresentativeError, RepresentativeStore};
use crate::reasoning::{
    EqualityConflict, EqualityConflictReason, EqualityVocabulary, Evidence, Inference, Premises,
    ReasoningError, RuleReference, Staging,
};
use rdf_reasoning::RuleId;

pub(super) type Failure<S> = RepresentativeError<
    <S as crate::reasoning::ReasoningStore>::Term,
    <S as crate::reasoning::ReasoningStore>::Error,
>;

/// The classes of equal terms. For each term that is linked to another, the store has
/// the fact that the first is equal to the second.
pub(super) struct Links<'a, S: RepresentativeStore> {
    pub store: &'a mut S,
    pub staging: &'a mut Staging,
    pub vocabulary: &'a EqualityVocabulary<S::Term>,
    /// The terms that rules name. They always represent their class.
    // bounded: the constants of the rule catalogue.
    pub constants: &'a [S::Term],
}
impl<S: RepresentativeStore> Links<'_, S> {
    /// The fact that two terms are equal.
    pub fn equal(&self, a: &S::Term, b: &S::Term) -> [S::Term; 3] {
        [a.clone(), self.vocabulary.same_as.clone(), b.clone()]
    }
    /// State what a rule of the catalogue concludes from known facts.
    pub async fn conclude(
        &mut self,
        rule: impl Into<RuleReference>,
        premises: Vec<[S::Term; 3]>,
        triple: [S::Term; 3],
    ) -> Result<(), Failure<S>> {
        if premises.contains(&triple) {
            return Ok(());
        }
        let evidence = Evidence::Rule {
            rule: rule.into(),
            premises: Premises::new(premises),
        };
        let inference = Inference { triple, evidence };
        Ok(self.staging.stage(self.store, inference).await?)
    }
    /// Make literals with the same value equal.
    pub async fn unite_values(&mut self) -> Result<(), Failure<S>> {
        while let Some(inference) = self.vocabulary.next_equal_values(self.store).await? {
            let fact = inference.triple.clone();
            self.staging.stage(self.store, inference).await?;
            self.unite([&fact[0], &fact[2]], &fact).await?;
        }
        Ok(())
    }
    /// From `a = b`, state `b = a`.
    pub async fn turn(&mut self, a: &S::Term, b: &S::Term) -> Result<(), Failure<S>> {
        let (known, turned) = (self.equal(a, b), self.equal(b, a));
        self.conclude(RuleId::EqSym, vec![known], turned).await
    }
    /// From `a = b`, `b = c` and so on, state that the first is equal to the last.
    async fn join(&mut self, path: [&S::Term; 4]) -> Result<(), Failure<S>> {
        let [first, mut last, others @ ..] = path;
        for next in others {
            if first != last && last != next {
                let premises = vec![self.equal(first, last), self.equal(last, next)];
                let joined = self.equal(first, next);
                self.conclude(RuleId::EqTrans, premises, joined).await?;
            }
            last = next;
        }
        Ok(())
    }
    async fn linked(&mut self, term: &S::Term) -> Result<Option<S::Term>, Failure<S>> {
        let linked = self.store.linked(term).await;
        Ok(linked.map_err(ReasoningError::Storage)?)
    }
    async fn link(&mut self, term: &S::Term, to: &S::Term) -> Result<(), Failure<S>> {
        let linked = self.store.link(term.clone(), to.clone()).await;
        Ok(linked.map_err(ReasoningError::Storage)?)
    }
    /// The representative of a term. If it is another term, the store has the fact that
    /// the two are equal afterwards.
    ///
    /// Each pass halves the path to the representative, for all terms on it.
    pub async fn representative(&mut self, term: &S::Term) -> Result<S::Term, Failure<S>> {
        loop {
            let Some(first) = self.linked(term).await? else {
                return Ok(term.clone());
            };
            let Some(mut next) = self.linked(&first).await? else {
                return Ok(first);
            };
            let (mut node, mut middle) = (term.clone(), first);
            loop {
                self.join([&node, &middle, &next, &next]).await?;
                self.link(&node, &next).await?;
                node = next;
                let Some(linked) = self.linked(&node).await? else {
                    break;
                };
                let Some(after) = self.linked(&linked).await? else {
                    break;
                };
                (middle, next) = (linked, after);
            }
        }
    }
    /// Make two terms equal, given the fact that they are. `statement` is the fact to
    /// report if they cannot be.
    pub async fn unite(
        &mut self,
        [x, y]: [&S::Term; 2],
        statement: &[S::Term; 3],
    ) -> Result<bool, Failure<S>> {
        let a = self.representative(x).await?;
        let b = self.representative(y).await?;
        if a == b {
            return Ok(false);
        }
        if self.is_first([&a, &b], statement).await? {
            self.turn(y, &b).await?;
            self.turn(x, y).await?;
            self.join([&b, y, x, &a]).await?;
            self.link(&b, &a).await?;
        } else {
            self.turn(x, &a).await?;
            self.join([&a, x, y, &b]).await?;
            self.link(&a, &b).await?;
        }
        Ok(true)
    }
    /// Whether the first of two representatives is to represent both classes.
    async fn is_first(
        &mut self,
        [a, b]: [&S::Term; 2],
        statement: &[S::Term; 3],
    ) -> Result<bool, Failure<S>> {
        let terms = || [a.clone(), b.clone()];
        let named = [a, b].map(|term| self.constants.contains(term));
        let first = self.store.has_value(a).await;
        let second = self.store.has_value(b).await;
        let valued = [first, second].map(|valued| valued.map_err(ReasoningError::Storage));
        let [first, second] = valued;
        let valued = [first?, second?];
        if valued == [true; 2] {
            let same = self.store.same_value(a, b).await;
            if !same.map_err(ReasoningError::Storage)? {
                return Err(RepresentativeError::Conflict(EqualityConflict {
                    terms: terms(),
                    statement: statement.clone(),
                    reason: EqualityConflictReason::DifferentValues(terms()),
                }));
            }
        }
        // Names of rules and literals represent their class, but not both.
        let fixed = [named[0] || valued[0], named[1] || valued[1]];
        if fixed == [true; 2] && valued != [true; 2] {
            return Err(RepresentativeError::FixedTerms(terms()));
        }
        if fixed[0] != fixed[1] {
            return Ok(fixed[0]);
        }
        let precedes = self.store.precedes(a, b).await;
        Ok(precedes.map_err(ReasoningError::Storage)?)
    }
}
