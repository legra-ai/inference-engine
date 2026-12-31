//! Whether rules can mark facts as temporary.
use crate::shacl::vocabulary as v;
use crate::sparql_rl::{
    BuiltInFunction, Element, Expression, PredicatePattern, Rule, RuleElement, TermPattern,
    TriplePattern,
};

/// Whether a rule can conclude something with `sh:tempTriple`.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Temporary {
    #[default]
    Never,
    /// Only if the data has this IRI.
    IfNamed,
    Always,
}
impl Rule {
    fn heads(&self, is_wanted: impl Fn(&PredicatePattern) -> bool) -> bool {
        self.head.iter().any(|triple| is_wanted(&triple.predicate))
    }
    /// Whether its conclusions can have `sh:tempTriple` as their predicate.
    pub(super) fn marks_temporary(&self) -> Temporary {
        let is_it = |predicate: &PredicatePattern| matches!(predicate, PredicatePattern::Iri(iri) if iri.as_str() == v::TEMPORARY);
        if self.heads(is_it) {
            return Temporary::Always;
        }
        match self.heads(|predicate| matches!(predicate, PredicatePattern::Variable(_))) {
            true => Temporary::IfNamed,
            false => Temporary::Never,
        }
    }
    /// Whether it can find or make an IRI that is no term of the data by itself.
    pub(super) fn makes_names(&self) -> bool {
        self.body.iter().any(RuleElement::makes_names)
    }
}
impl RuleElement {
    fn makes_names(&self) -> bool {
        match &self.element {
            Element::Triple(pattern) => pattern.opens_triple_terms(),
            Element::Path(_) | Element::Target(_) => false,
            Element::Set(set) => set.expression.makes_names(),
            Element::Group(group) => group.pattern.iter().any(Self::makes_names),
            Element::Combined(combined) => {
                let mut sources = combined.sources.iter();
                sources.any(|source| source.elements.iter().any(Self::makes_names))
            }
            Element::Constructed(_) => true,
            Element::Filter(_) | Element::Not(_) | Element::Conforming(_) => false,
        }
    }
}
impl TriplePattern {
    /// Whether a variable is the predicate of a triple term.
    fn opens_triple_terms(&self) -> bool {
        let mut opens = false;
        self.object.visit(&mut |term| {
            if let TermPattern::Triple(triple) = term {
                let mut variables = false;
                triple.visit_variables(&mut |_| variables = true);
                opens |= variables;
            }
        });
        opens
    }
}
impl Expression {
    fn makes_names(&self) -> bool {
        type F = BuiltInFunction;
        let mut makes = false;
        self.visit(&mut |part| {
            if let Self::BuiltIn(call) = part {
                let known = [F::Iri, F::Uri, F::Subject, F::Predicate, F::Object];
                makes |= known.contains(&call.function);
            }
        });
        makes
    }
}
