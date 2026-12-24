//! Validation as the text of the standard has it: one node after the other.
use super::{Found, Triple, text};
use crate::shacl::{Borrowed as _, Constraint, Shape, ShapeTarget, Shapes, ValueTest};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{Component, ShaclPath};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

pub(super) struct Plain<'a> {
    pub data: &'a [Triple],
    pub shapes: &'a Shapes,
}
impl<'a> Plain<'a> {
    pub fn validate(&self) -> BTreeMap<Found, u64> {
        let mut found = BTreeMap::new();
        for shape in self.shapes.iter() {
            // A node that several targets have is one focus node.
            let mut nodes: HashSet<&Term> = HashSet::new();
            for target in shape.targets() {
                let more: Vec<&Term> = match target {
                    ShapeTarget::Node(node) => vec![node],
                    ShapeTarget::Class(class) => {
                        let subjects = self.data.iter().map(|[s, ..]| s);
                        subjects
                            .filter(|node| self.is_instance(node, class))
                            .collect()
                    }
                    ShapeTarget::SubjectsOf(property) => {
                        self.having(property).map(|[s, ..]| s).collect()
                    }
                    ShapeTarget::ObjectsOf(property) => {
                        self.having(property).map(|[.., o]| o).collect()
                    }
                };
                nodes.extend(more);
            }
            for node in nodes {
                self.check(shape, node, &mut found);
            }
        }
        found
    }
    fn having(&self, property: &Iri<String>) -> impl Iterator<Item = &'a Triple> {
        let is_it = move |p: &Term| matches!(p, Term::Iri(iri) if iri == property);
        self.data.iter().filter(move |[_, p, _]| is_it(p))
    }
    fn objects(&self, subject: &Term, property: &str) -> Vec<&'a Term> {
        let property = property.parse().unwrap();
        let about = self.having(&property).filter(|[s, ..]| s == subject);
        about.map(|[.., o]| o).collect()
    }
    fn is_instance(&self, node: &Term, class: &Iri<String>) -> bool {
        // bounded: the classes of a test.
        let mut seen: Vec<&Term> = self.objects(node, TYPE);
        let mut next = 0;
        while let Some(known) = seen.get(next).copied() {
            if matches!(known, Term::Iri(iri) if iri == class) {
                return true;
            }
            for above in self.objects(known, SUBCLASS) {
                if !seen.contains(&above) {
                    seen.push(above);
                }
            }
            next += 1;
        }
        false
    }
    fn check(&self, shape: &Shape, focus: &Term, found: &mut BTreeMap<Found, u64>) {
        let itself = [focus.clone()];
        let values: BTreeSet<_> = match shape.path() {
            None => itself.iter().map(text).collect(),
            Some(ShaclPath::Predicate(property)) => self
                .objects(focus, property.as_str())
                .into_iter()
                .map(text)
                .collect(),
            Some(_) => unreachable!(),
        };
        let terms: Vec<&Term> = match shape.path() {
            None => itself.iter().collect(),
            Some(ShaclPath::Predicate(property)) => self.objects(focus, property.as_str()),
            Some(_) => unreachable!(),
        };
        for constraint in shape.constraints() {
            let mut add = |value: Option<&Term>| {
                let name = format!("{constraint:?}");
                let key = (shape.id().clone(), name, None, text(focus), value.map(text));
                *found.entry(key).or_insert(0) += 1;
            };
            match constraint {
                Component::MinCount(least) if !least.is_reached_by(values.len() as u64) => {
                    add(None)
                }
                Component::MaxCount(most) if most.is_exceeded_by(values.len() as u64) => add(None),
                Component::MinCount(_) | Component::MaxCount(_) => {}
                Component::HasValue(value) if !terms.contains(&value) => add(None),
                Component::HasValue(_) => {}
                other => {
                    for value in terms.iter().filter(|value| !self.holds(other, value)) {
                        add(Some(value));
                    }
                }
            }
        }
        for property in shape.properties() {
            for value in &terms {
                self.check(self.shapes.get(*property), value, found);
            }
        }
    }
    fn holds(&self, constraint: &Constraint, value: &Term) -> bool {
        match constraint {
            Component::In(members) => members.contains(value),
            Component::Class(classes) => classes.iter().any(|class| self.is_instance(value, class)),
            other => ValueTest::of(other).unwrap().accepts(&value.borrowed()),
        }
    }
}
