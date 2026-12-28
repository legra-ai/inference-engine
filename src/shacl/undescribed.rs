//! Shapes that others refer to, and about which the shapes graph says nothing (ADR 0028).
use super::{
    ShapeError, ShapesGraph,
    reader::Reader,
    sparql::{Ignored, IgnoredReason},
    values::Switch,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashMap;

/// Such a shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Undescribed {
    pub shape: Iri<String>,
    /// What the shapes graph imports without having it, if the shape can be in there.
    pub import: Option<Iri<String>>,
}
impl Undescribed {
    /// Why it can be missing, as a sentence.
    pub fn reason(&self) -> String {
        Self::reason_for(self.import.as_ref())
    }
    pub fn reason_for(import: Option<&Iri<String>>) -> String {
        import.map_or_else(
            || "The name may be misspelled, or a vocabulary is missing.".to_owned(),
            |import| format!("It may be in <{import}>, which is imported and was not loaded."),
        )
    }
}
/// The shapes that cannot be checked for any node, as `sh:property` has such a value. Each has the
/// place of the shape with that statement.
// bounded: by the statements of the shapes graph.
pub(super) type Incomplete = HashMap<usize, (usize, Undescribed)>;

impl ShapesGraph {
    /// Say that there are statements about a node which have nothing to do with shapes, so that
    /// they are not here.
    pub(crate) fn describe(&mut self, node: Term) {
        self.described.insert(node);
    }
    /// The name of a shape about which nothing is stated. A blank node is none, as nobody else can
    /// say something about it.
    pub(super) fn undescribed(&self, node: &Term) -> Option<Undescribed> {
        let Term::Iri(iri) = node else { return None };
        if !self.about(node).is_empty() || self.described.contains(node) {
            return None;
        }
        let imports = self.subjects().flat_map(|id| self.objects(id, v::IMPORTS));
        let missing = imports.filter_map(|import| match import {
            Term::Iri(name) if self.about(import).is_empty() => {
                (!self.described.contains(import) && Self::is_in(iri, name)).then_some(name)
            }
            _ => None,
        });
        Some(Undescribed {
            shape: iri.clone(),
            import: missing.max_by_key(|name| name.as_str().len()).cloned(),
        })
    }
    /// Whether the name of an ontology is the beginning of a name in it.
    fn is_in(name: &Iri<String>, ontology: &Iri<String>) -> bool {
        let ontology = ontology.as_str().trim_end_matches(['#', '/']);
        let rest = name.as_str().strip_prefix(ontology);
        rest.is_some_and(|rest| rest.starts_with(['#', '/']))
    }
}
impl<'g> Reader<'g> {
    /// Note the references to such shapes.
    pub(super) fn undescribed(&self, ignored: &mut Vec<Ignored>) -> Result<Incomplete, ShapeError> {
        let graph = self.graph();
        let mut found = Incomplete::new();
        for node in graph.subjects().filter(|node| !self.is_deactivated(node)) {
            let one = v::TO_SHAPE.iter().chain([&v::PROPERTY]);
            let one = one.flat_map(|name| graph.objects(node, name).map(move |at| (*name, at, at)));
            let several = v::TO_SHAPES.iter().flat_map(|name| {
                let lists = graph.objects(node, name);
                lists.flat_map(move |list| {
                    let members = graph.members(list).into_iter();
                    members.map(move |member| (*name, list, member))
                })
            });
            for (property, value, shape) in one.chain(several) {
                let Some(undescribed) = graph.undescribed(shape) else {
                    continue;
                };
                if matches!(self.switch(node, property, value)?, Switch::Off) {
                    continue;
                }
                // Such a condition of a rule is refused, as the rule would infer facts about all nodes.
                if property == v::CONDITION && self.place_of(node).is_none() {
                    continue;
                }
                let is_needed = property == v::PROPERTY;
                if is_needed && let Some(place) = self.place_of(node) {
                    let missing = || (place, undescribed.clone());
                    found.entry(place).or_insert_with(missing);
                }
                let reason = IgnoredReason::Undescribed {
                    undescribed,
                    is_needed,
                };
                let property = Iri::<String>::known(property);
                ignored.push(Ignored::term(node, &property, reason));
            }
        }
        if !found.is_empty() {
            self.add_siblings(&mut found);
        }
        Ok(found)
    }
    /// A qualified shape can depend on those next to it, too.
    fn add_siblings(&self, found: &mut Incomplete) {
        let graph = self.graph();
        for node in graph.subjects() {
            if graph.objects(node, v::QUALIFIED_DISJOINT).next().is_none() {
                continue;
            }
            let Some(place) = self.place_of(node) else {
                continue;
            };
            let mut parents = self.parents(node).iter();
            let missing = parents.find_map(|parent| {
                let mut properties = graph.objects(parent, v::PROPERTY);
                let missing = properties.find_map(|property| graph.undescribed(property))?;
                Some((self.place_of(parent).unwrap_or(place), missing))
            });
            if let Some(missing) = missing {
                found.entry(place).or_insert(missing);
            }
        }
    }
}
