//! The prefixes that the queries of a shapes graph can use.
use super::{
    IllFormed, ShapeError, ShapeProblem, ShapesGraph, discovery::Kinds, error::Role,
    values::Values, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Each prefix with its namespace.
// bounded: by the statements of the shapes graph.
pub(super) type Prefixes<'g> = BTreeMap<&'g str, Iri<String>>;

/// Where the prefixes of a shapes graph are declared.
pub(super) struct Declarations<'g> {
    graph: &'g ShapesGraph,
    /// Those for queries that name no others.
    // bounded: by the statements of the shapes graph, as is the map.
    general: Vec<&'g Term>,
    /// The graphs that have this version.
    versions: HashMap<&'g Term, Vec<&'g Term>>,
}
impl<'g> Declarations<'g> {
    pub fn new(graph: &'g ShapesGraph, kinds: &Kinds<'g>) -> Self {
        let mut versions: HashMap<_, Vec<_>> = HashMap::new();
        for node in graph.subjects() {
            for version in graph.objects(node, v::VERSION) {
                versions.entry(version).or_default().push(node);
            }
        }
        let general = graph.subjects().filter(|node| kinds.declaring.has(node));
        Self {
            graph,
            general: general.collect(),
            versions,
        }
    }
    /// Those for the query of this rule, template, constraint or validator.
    pub fn of(&self, owner: Values<'g>) -> Result<Prefixes<'g>, ShapeError> {
        let mut open: Vec<_> = owner.all(v::PREFIXES).collect();
        let names_some = !open.is_empty();
        if !names_some {
            open.clone_from(&self.general);
        }
        for node in &open {
            if !matches!(node, Term::Iri(_) | Term::BlankNode(_)) {
                return Err(owner.ill_formed(v::PREFIXES, IllFormed::NoNode));
            }
        }
        let mut prefixes = Prefixes::new();
        let mut seen = HashSet::new();
        while let Some(node) = open.pop() {
            if !seen.insert(node) {
                continue;
            }
            self.add(node, &mut prefixes)?;
            if names_some {
                // A graph can be named by its version.
                open.extend(self.versions.get(node).into_iter().flatten());
                open.extend(self.graph.objects(node, v::IMPORTS));
            }
        }
        Ok(prefixes)
    }
    fn add(&self, node: &'g Term, prefixes: &mut Prefixes<'g>) -> Result<(), ShapeError> {
        let place = Values {
            graph: self.graph,
            id: node,
            role: Role::Prefixes,
        };
        for declaration in place.all(v::DECLARE) {
            let declared = Values {
                id: declaration,
                ..place
            };
            let error = |property, reason| place.error(property, ShapeProblem::IllFormed(reason));
            let prefix = declared.one(v::PREFIX)?;
            let prefix = prefix.ok_or_else(|| error(v::PREFIX, IllFormed::Missing))?;
            let prefix = declared.typed(prefix, v::XSD_STRING);
            let prefix = prefix.ok_or_else(|| error(v::PREFIX, IllFormed::NotA("xsd:string")))?;
            let namespace = declared.one(v::NAMESPACE)?;
            let namespace = namespace.ok_or_else(|| error(v::NAMESPACE, IllFormed::Missing))?;
            let text = declared
                .typed(namespace, v::XSD_ANY_URI)
                .or_else(|| declared.typed(namespace, v::XSD_STRING));
            let namespace = text.and_then(|text| Iri::parse_owned(text.to_owned()).ok());
            let namespace = namespace.ok_or_else(|| error(v::NAMESPACE, IllFormed::NoIri))?;
            if let Some(other) = prefixes.insert(prefix, namespace.clone())
                && other != namespace
            {
                return Err(error(v::PREFIX, IllFormed::Conflict));
            }
        }
        Ok(())
    }
}
