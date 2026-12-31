//! Patterns that take every triple, or every one with some property.
use super::growth::{Growth, Point, Scope};
use super::overlap::{Name, TooManyComparisons};
use crate::sparql_syntax::TriplePattern;
use iri_rfc3987::Iri;

impl<'a> Growth<'a> {
    /// The subject of a triple that stands for all templates with a property, or for all templates.
    /// Predicate and object follow it. `None` if there are no such templates.
    ///
    /// Many rules can read the same property. An edge from each template to each of them would
    /// be far too many, so they all go through this one triple.
    pub(super) fn any(
        &mut self,
        property: Option<&'a Iri<String>>,
    ) -> Result<Option<Point>, TooManyComparisons> {
        if let Some(known) = self.any.get(&property) {
            return Ok(*known);
        }
        let pattern = TriplePattern::any(property);
        let candidates = self.templates.candidates(&pattern).concat();
        // bounded: the templates of the rules.
        let subjects: Vec<_> = candidates
            .into_iter()
            .map(|(_, template)| self.places[&std::ptr::from_ref(template)])
            .collect();
        let mut any = None;
        if !subjects.is_empty() {
            let triple = self.triple();
            for subject in subjects {
                for offset in 0..3 {
                    self.edge(subject.after(offset), triple.after(offset), false)?;
                }
            }
            any = Some(triple);
        }
        self.any.insert(property, any);
        Ok(any)
    }
}
impl Scope<'_> {
    /// Whether a pattern with these names takes each triple with its property, or each triple if it
    /// names that too.
    pub(super) fn takes_all(&self, names: [Option<Name<'_>>; 3]) -> bool {
        let [subject, predicate, object] = names;
        let (Some(subject), Some(object)) = (subject, object) else {
            return false;
        };
        if subject == object || predicate.is_some_and(|name| name == subject || name == object) {
            return false;
        }
        let is_filtered = self.filters.iter().any(|filter| {
            let mut is_named = false;
            filter.visit_variables(&mut |variable| {
                is_named |= names.contains(&Some(Name::Variable(variable)));
            });
            is_named
        });
        !is_filtered
    }
}
