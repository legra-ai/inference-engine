//! Decides, once the input is loaded, whether terms of it can be equal.
use super::{
    super::{service::Handle, validation::KnownConditions},
    Spellings,
};
use crate::{
    engine::choice::{SameAs, ShownTo},
    reasoning::{Roots, RuleSelection},
};
use std::{
    io,
    sync::{Arc, atomic::Ordering},
};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SUB_PROPERTY: &str = "http://www.w3.org/2000/01/rdf-schema#subPropertyOf";
/// Names with which RDFS makes one property a part of another, without a statement that
/// says so.
const SUB_PROPERTY_BY: [&str; 2] = [
    "http://www.w3.org/2000/01/rdf-schema#isDefinedBy",
    "http://www.w3.org/2000/01/rdf-schema#ContainerMembershipProperty",
];
/// Without these names in the input no two terms are equal but literals with one value, and
/// no term is stated to be different from itself.
const EQUALITY_NAMES: [&str; 7] = [
    "http://www.w3.org/2002/07/owl#sameAs",
    "http://www.w3.org/2002/07/owl#differentFrom",
    "http://www.w3.org/2002/07/owl#FunctionalProperty",
    "http://www.w3.org/2002/07/owl#InverseFunctionalProperty",
    "http://www.w3.org/2002/07/owl#hasKey",
    "http://www.w3.org/2002/07/owl#maxCardinality",
    "http://www.w3.org/2002/07/owl#maxQualifiedCardinality",
];

/// The names that the input has, before the run looks for any other.
struct Vocabulary<'a> {
    handle: &'a Handle,
    /// The input has only terms before this one.
    end: u64,
}
impl Vocabulary<'_> {
    async fn has(&self, iri: &str) -> io::Result<bool> {
        Ok(self.handle.resolve_iri(iri).await?.ordinal() < self.end)
    }
    async fn has_any(&self, iris: &[&str]) -> io::Result<bool> {
        for iri in iris {
            if self.has(iri).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Whether some facts can have a name that a rule reads.
    async fn may_state(&self, iri: &str) -> io::Result<bool> {
        Ok(match iri {
            // Many rules conclude that something is in a class.
            RDF_TYPE => true,
            SUB_PROPERTY => {
                self.has(iri).await?
                    || self.handle.may_have(Roots::ContainerProperties)
                    || self.has_any(&SUB_PROPERTY_BY).await?
            }
            _ => self.has(iri).await?,
        })
    }
    /// Whether one of the rules can tell two literals with one value from one literal.
    async fn tells_values(&self, rules: &RuleSelection) -> io::Result<bool> {
        for names in rules.value_rules() {
            let mut all = true;
            for name in &names {
                all = all && self.may_state(name.as_str()).await?;
            }
            if all {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
impl Handle {
    /// Find the literals with one value, if the rules or the output can tell. Then reason
    /// without equality if the loaded input cannot make terms equal and the output would not
    /// show the difference.
    ///
    /// Two names are only made equal by a fact with the predicate `owl:sameAs`, or by
    /// a property in one of two classes, a key, or a restriction of the number of values.
    /// No rule states a fact with one of these names unless it reads the name in another
    /// fact, and so in the input. What is
    /// left is that each term equals itself, and only an expanded output says so.
    ///
    /// Rule files can tell any two terms apart, and their names count as names of the input.
    /// Shapes can too, if they see what is inferred.
    pub async fn settle_equality(
        &self,
        rules: &RuleSelection,
        shown_to: ShownTo,
    ) -> io::Result<()> {
        let shared = &self.0;
        let Some(same_as) = shared.same_as else {
            return Ok(());
        };
        if shared.named.get().is_some_and(|named| named.opens) {
            shared.lexicon.enter_components().await?;
        }
        let vocabulary = Vocabulary {
            handle: self,
            end: shared.lexicon.next().await,
        };
        // An expanded output has each fact with every spelling, whatever the rules do.
        if shared.expands()
            || shared.named.get().is_some()
            || shown_to != ShownTo::Nobody
            || vocabulary.tells_values(rules).await?
        {
            let spelled = Spellings::new(self).find().await?;
            self.keep_values(Arc::new(spelled));
        }
        if same_as == SameAs::Linked {
            let valued = self.spelled().is_some_and(|found| !found.is_empty());
            // A calculated literal can have the value of another one.
            let makes_terms = shared.named.get().is_some_and(|named| named.made.terms);
            // So can one that only a query names or makes.
            let conditions = shared.conditions.get();
            let queried = shown_to == ShownTo::Queries
                || conditions.is_some_and(KnownConditions::has_queries);
            let needed =
                valued || makes_terms || queried || vocabulary.has_any(&EQUALITY_NAMES).await?;
            shared.equality.store(needed, Ordering::Relaxed);
        }
        Ok(())
    }
    /// How many values of the input are written in several ways, as far as anybody looked.
    pub fn spelled_values(&self) -> u64 {
        self.spelled().map_or(0, |spelled| spelled.values)
    }
}
