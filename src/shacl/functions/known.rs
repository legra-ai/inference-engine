//! All functions of a shapes graph.
use super::declared::Function;
use crate::shacl::{
    IllFormed, ShapesGraph, discovery::Kinds, error::Role, expression::Expression, values::Values,
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What the expressions of a shapes graph need to know about the rest of it.
pub(in crate::shacl) struct Known<'g> {
    /// Properties that shapes calculate, so their values are not only those of the data.
    // bounded: by the statements of the shapes graph, as all below.
    pub derived: HashSet<&'g str>,
    /// Those that take a list, by their names.
    pub(super) lists: BTreeMap<&'g str, Function<'g>>,
    /// Those with named parameters, in the order of their names.
    pub(super) named: Vec<Function<'g>>,
    /// The place of the function that has a key.
    keys: HashMap<&'g str, usize>,
    /// What has a body and is no function.
    pub(super) others: Vec<&'g Term>,
    /// Functions of the standard, which keep their meaning.
    pub(super) standard: Vec<&'g Term>,
}
impl<'g> Known<'g> {
    pub fn new(graph: &'g ShapesGraph, kinds: &Kinds<'g>, derived: HashSet<&'g str>) -> Self {
        let mut known = Self {
            derived,
            lists: BTreeMap::new(),
            named: Vec::new(),
            keys: HashMap::new(),
            others: Vec::new(),
            standard: Vec::new(),
        };
        // Without a body, it is documentation.
        let has_body = |node: &&Term| graph.objects(node, v::BODY).next().is_some();
        for id in graph.subjects().filter(has_body) {
            let is_list = kinds.list_functions.has(id);
            let is_named = kinds.named_functions.has(id);
            let Term::Iri(iri) = id else {
                known.others.push(id);
                continue;
            };
            if Self::is_standard(iri.as_str()) {
                known.standard.push(id);
                continue;
            }
            let values = Values {
                graph,
                id,
                role: Role::Function,
            };
            if is_list {
                let function = Function::new(values, iri, false);
                known.lists.insert(iri.as_str(), function);
            }
            if is_named {
                known.named.push(Function::new(values, iri, true));
            }
            if !is_list && !is_named {
                known.others.push(id);
            }
        }
        known.named.sort_by_key(|function| function.iri.as_str());
        known.find_keys();
        known
    }
    /// Each key belongs to one function, whichever the graph has first.
    fn find_keys(&mut self) {
        let mut owners: BTreeMap<&'g str, Vec<(&'g Iri<String>, usize)>> = BTreeMap::new();
        for (place, function) in self.named.iter().enumerate() {
            for key in &function.keys {
                owners.entry(key.as_str()).or_default().push((key, place));
            }
        }
        for (name, all) in owners {
            let (key, first) = all[0];
            self.keys.insert(name, first);
            for (at, (_, place)) in all.iter().enumerate() {
                if Self::is_standard(name) {
                    let function = &mut self.named[*place];
                    let error = || {
                        let values = function.values;
                        values.ill_formed(v::KEY_PARAMETER, IllFormed::OfTheStandard)
                    };
                    function.problem.get_or_insert_with(error);
                }
                let other = all.iter().enumerate().find(|(other, _)| *other != at);
                if let Some((_, (_, other))) = other {
                    let other = self.named[*other].iri;
                    self.named[*place].shares(key, other);
                }
                // A list belongs to the function with that name.
                if let Some(other) = self.lists.get(name).map(|list| list.iri) {
                    self.named[*place].shares(key, other);
                }
            }
        }
    }
    /// Whether SHACL itself has the function, or the parameter.
    fn is_standard(iri: &str) -> bool {
        let of_sparql = "http://www.w3.org/ns/sparql#";
        let namespaces = [v::EXPRESSIONS, of_sparql];
        let mut namespaces = namespaces.iter();
        namespaces.any(|namespace| iri.starts_with(namespace)) || v::local(iri).is_some()
    }
    pub(super) fn list(&self, name: &str) -> Option<&Function<'g>> {
        self.lists.get(name)
    }
    pub(super) fn by_key(&self, name: &str) -> Option<&Function<'g>> {
        self.keys.get(name).map(|place| &self.named[*place])
    }
    /// The body of a function that some expression calls with a list.
    pub fn body(&self, function: &Iri<String>) -> &Expression {
        let body = self.lists[function.as_str()].body.get();
        &body.expect("the reader reads it for a call").expression
    }
}
