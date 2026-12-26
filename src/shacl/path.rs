//! Property paths of the shapes graph.
use super::{IllFormed, ShapeError, ShapeProblem, values::Values, vocabulary as v};
use rdf_structural_model::Term;
use shacl_structural_model::{NodeExpression, ShaclPath};

type PathOf = fn(Box<ShaclPath>) -> ShaclPath;
/// The paths that are written as one property of a blank node.
const OF_ONE: [(&str, PathOf); 4] = [
    (v::INVERSE, ShaclPath::Inverse),
    (v::ZERO_OR_MORE, ShaclPath::ZeroOrMore),
    (v::ONE_OR_MORE, ShaclPath::OneOrMore),
    (v::ZERO_OR_ONE, ShaclPath::ZeroOrOne),
];

impl<'g> Values<'g> {
    /// The path that a value of a property is.
    pub fn property_path(self, property: &str, node: &'g Term) -> Result<ShaclPath, ShapeError> {
        self.path_within(property, node, NodeExpression::<Term>::MAX_DEPTH)
    }
    fn path_within(
        self,
        property: &str,
        node: &'g Term,
        depth: usize,
    ) -> Result<ShaclPath, ShapeError> {
        let error = || self.ill_formed(property, IllFormed::NoPath);
        match node {
            Term::Iri(iri) => return Ok(ShaclPath::Predicate(iri.clone())),
            Term::BlankNode(_) => {}
            _ => return Err(error()),
        }
        // It can lead back to itself, and the calls need a stack.
        let Some(depth) = depth.checked_sub(1) else {
            return Err(self.error(property, ShapeProblem::TooLarge));
        };
        let members = |list| {
            let members = self.list(property, list)?.into_iter();
            let members = members.map(|member| self.path_within(property, member, depth));
            let members: Vec<_> = members.collect::<Result<_, _>>()?;
            (members.len() > 1).then_some(members).ok_or_else(error)
        };
        let about = self.graph.about(node);
        if about.iter().any(|(known, _)| known.as_str() == v::FIRST) {
            return members(node).map(ShaclPath::Sequence);
        }
        let [(kind, value)] = about else {
            return Err(error());
        };
        if kind.as_str() == v::ALTERNATIVE {
            return members(value).map(ShaclPath::Alternative);
        }
        let of_one = OF_ONE.iter().find(|(known, _)| *known == kind.as_str());
        let (_, of) = of_one.ok_or_else(error)?;
        Ok(of(Box::new(self.path_within(property, value, depth)?)))
    }
}
