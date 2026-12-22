use crate::sparql_rl::Rule;
use crate::sparql_syntax::{PredicatePattern, TermPattern, TriplePattern};
use std::collections::HashMap;

/// A triple template and the number of its rule.
type Template<'a> = (usize, &'a TriplePattern);
/// The IRI of a predicate, or nothing for a variable.
type PredicateKey<'a> = Option<&'a str>;
/// An IRI or literal as object, or nothing for anything else.
type ObjectKey<'a> = Option<&'a TermPattern>;

/// The heads of a rule set, by the terms that patterns most often name. Without this
/// every pattern would be compared with every template.
// bounded: three references per triple in the heads of one rule set.
#[derive(Default)]
pub(super) struct Templates<'a> {
    all: Vec<Template<'a>>,
    by_predicate: HashMap<PredicateKey<'a>, Vec<Template<'a>>>,
    by_object: HashMap<(PredicateKey<'a>, ObjectKey<'a>), Vec<Template<'a>>>,
}
impl<'a> Templates<'a> {
    pub fn new(rules: &'a [Rule]) -> Self {
        let mut templates = Self::default();
        for (index, rule) in rules.iter().enumerate() {
            for triple in &rule.head {
                let (predicate, object) = Self::keys(triple);
                let template = (index, triple);
                templates.all.push(template);
                let same_predicate = templates.by_predicate.entry(predicate).or_default();
                same_predicate.push(template);
                let same_object = templates.by_object.entry((predicate, object)).or_default();
                same_object.push(template);
            }
        }
        templates
    }
    fn keys(triple: &TriplePattern) -> (PredicateKey<'_>, ObjectKey<'_>) {
        let predicate = match &triple.predicate {
            PredicatePattern::Iri(iri) => Some(iri.as_str()),
            PredicatePattern::Variable(_) => None,
        };
        let object = match &triple.object {
            object @ (TermPattern::Iri(_) | TermPattern::Literal(_)) => Some(object),
            _ => None,
        };
        (predicate, object)
    }
    /// Every template that could match the pattern, in up to four lists.
    pub fn candidates(&self, pattern: &'a TriplePattern) -> [&[Template<'a>]; 4] {
        let with_predicate = |key| self.by_predicate.get(&key).map_or(&[][..], Vec::as_slice);
        let with_object = |predicate, object| {
            let found = self.by_object.get(&(predicate, object));
            found.map_or(&[][..], Vec::as_slice)
        };
        match Self::keys(pattern) {
            (None, _) => [&self.all, &[], &[], &[]],
            (predicate, None) => [with_predicate(predicate), with_predicate(None), &[], &[]],
            (predicate, object) => [
                with_object(predicate, object),
                with_object(predicate, None),
                with_object(None, object),
                with_object(None, None),
            ],
        }
    }
}
