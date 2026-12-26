//! Validation as the text of the standard has it: one node after the other.
use super::{Found, Triple, text};
use crate::shacl::{
    Borrowed as _, Constraint, Nested, OrderedValue, ReadablePath, Shape, ShapeIndex, ShapeTarget,
    Shapes, ValueTest, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Subject, Term};
use shacl_structural_model::{Closedness, Component, Severity, ShaclPath};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashSet},
};

/// A result, and whether the node does not conform because of it.
type Checked = (Found, bool);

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
            let nodes = self.targets(shape);
            for node in nodes {
                self.check(shape, node, &mut found);
            }
        }
        found
            .into_iter()
            .map(|((key, _), times)| (key, times))
            .collect()
    }
    fn targets(&self, shape: &'a Shape) -> HashSet<&'a Term> {
        // A node that several targets have is one focus node.
        let mut nodes: HashSet<&'a Term> = HashSet::new();
        for target in shape.targets() {
            let more: Vec<&'a Term> = match target {
                ShapeTarget::Node(node) => vec![node],
                ShapeTarget::Class(class) => {
                    let subjects = self.data.iter().map(|[s, ..]| s);
                    subjects
                        .filter(|node| self.is_instance(node, class))
                        .collect()
                }
                ShapeTarget::Where(shape) => {
                    let nodes = self.data.iter().flat_map(|[s, _, o]| [s, o]);
                    nodes
                        .filter(|node| self.conforms(shape.as_ref(), node))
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
        nodes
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
        self.is_below(self.objects(node, TYPE), class)
    }
    /// Whether one of some classes is the class, or below it. The shapes graph can say so, too.
    fn is_below(&self, classes: Vec<&'a Term>, class: &Iri<String>) -> bool {
        let mut seen: Vec<_> = classes.into_iter().cloned().collect();
        let mut next = 0;
        while let Some(known) = seen.get(next).cloned() {
            if matches!(&known, Term::Iri(iri) if iri == class) {
                return true;
            }
            let stated = self.objects(&known, SUBCLASS).into_iter().cloned();
            let of_shapes = self.shapes.hierarchy().iter();
            let of_shapes = of_shapes.filter(|[below, _]| known == Term::Iri(below.clone()));
            let above = stated.chain(of_shapes.map(|[_, above]| Term::Iri(above.clone())));
            for above in above.collect::<Vec<_>>() {
                if !seen.contains(&above) {
                    seen.push(above);
                }
            }
            next += 1;
        }
        false
    }
    fn list(&self, head: &'a Term) -> Option<Vec<&'a Term>> {
        // bounded: the statements of a test.
        let (mut cells, mut members) = (vec![head], Vec::new());
        while text(cells[cells.len() - 1]) != format!("<{}>", v::NIL) {
            let cell = cells[cells.len() - 1];
            let [first, rest] = [v::FIRST, v::REST].map(|property| self.objects(cell, property));
            let ([member], [next]) = (&first[..], &rest[..]) else {
                return None;
            };
            if cells.contains(next) {
                return None;
            }
            members.push(*member);
            cells.push(next);
        }
        Some(members)
    }
    /// The values of a path, each once.
    fn reached(&self, path: &ShaclPath, from: &'a Term, inverse: bool) -> Vec<&'a Term> {
        let mut found: Vec<&'a Term> = Vec::new();
        let mut add = |more: Vec<&'a Term>| {
            for term in more {
                if !found.contains(&term) {
                    found.push(term);
                }
            }
        };
        let closure = |route: &ShaclPath, mut open: Vec<&'a Term>| {
            let mut next = 0;
            while let Some(node) = open.get(next).copied() {
                for term in self.reached(route, node, inverse) {
                    if !open.contains(&term) {
                        open.push(term);
                    }
                }
                next += 1;
            }
            open
        };
        match path {
            ShaclPath::Predicate(iri) if inverse => {
                let about = self.having(iri).filter(|[.., o]| o == from);
                add(about.map(|[s, ..]| s).collect());
            }
            ShaclPath::Predicate(iri) => add(self.objects(from, iri.as_str())),
            ShaclPath::Sequence(parts) => {
                let mut parts: Vec<_> = parts.iter().collect();
                if inverse {
                    parts.reverse();
                }
                let mut nodes = vec![from];
                for part in parts {
                    let next = nodes
                        .iter()
                        .flat_map(|node| self.reached(part, node, inverse));
                    nodes = next.collect();
                }
                add(nodes);
            }
            ShaclPath::Alternative(parts) => {
                for part in parts {
                    add(self.reached(part, from, inverse));
                }
            }
            ShaclPath::Inverse(path) => add(self.reached(path, from, !inverse)),
            ShaclPath::ZeroOrOne(path) => {
                add(vec![from]);
                add(self.reached(path, from, inverse));
            }
            ShaclPath::ZeroOrMore(path) => add(closure(path, vec![from])),
            ShaclPath::OneOrMore(path) => {
                add(closure(path, self.reached(path, from, inverse)));
            }
        }
        found
    }
    fn conforms(&self, shape: Option<&ShapeIndex>, node: &'a Term) -> bool {
        // Every node conforms to a deactivated shape.
        shape.is_none_or(|shape| {
            let mut found = BTreeMap::new();
            self.check(self.shapes.get(*shape), node, &mut found);
            found.keys().all(|(.., matters)| !matters)
        })
    }
    fn check(&self, shape: &Shape, focus: &'a Term, found: &mut BTreeMap<Checked, u64>) {
        let mut conditions = shape.conditions().iter();
        if !conditions.all(|condition| self.conforms(Some(condition), focus)) {
            return;
        }
        let path = shape.path();
        let values = path.map_or_else(|| vec![focus], |path| self.reached(path, focus, false));
        let shown = path.map_or_else(String::new, |path| ReadablePath(path).to_string());
        let constraints = shape.constraints().iter().zip(shape.nested());
        for (place, (constraint, nested)) in constraints.enumerate() {
            let severity = shape.severity_of(place);
            let matters = matches!(severity, Severity::Violation | Severity::Warning);
            let mut add = |path: &str, value: Option<&Term>| {
                let name = format!("{constraint:?} {path}");
                let key = (shape.id().clone(), name, None, text(focus), value.map(text));
                *found.entry((key, matters)).or_insert(0) += 1;
            };
            let count = values.len() as u64;
            let holds = match constraint {
                Component::MinCount(least) => least.is_reached_by(count),
                Component::MaxCount(most) => !most.is_exceeded_by(count),
                Component::HasValue(value) => values.contains(&value),
                Component::QualifiedValueShape {
                    min_count,
                    max_count,
                    ..
                } => {
                    let own = nested.members().iter();
                    let is_it = |value: &&&'a Term| {
                        own.clone()
                            .all(|shape| self.conforms(shape.as_ref(), value))
                            && !nested
                                .siblings()
                                .iter()
                                .any(|shape| self.conforms(shape.as_ref(), value))
                    };
                    let count = values.iter().filter(is_it).count() as u64;
                    min_count.is_none_or(|least| least.is_reached_by(count))
                        && max_count.is_none_or(|most| !most.is_exceeded_by(count))
                }
                Component::UniqueLang(_) => {
                    let mut tags: BTreeMap<String, u64> = BTreeMap::new();
                    for tag in values.iter().filter_map(|value| Self::language(value)) {
                        *tags.entry(tag).or_default() += 1;
                    }
                    let repeated = tags.values().filter(|count| **count > 1);
                    repeated.for_each(|_| add(&shown, None));
                    true
                }
                Component::Equals(other) => {
                    let others = self.reached(other, focus, false);
                    for value in values.iter().filter(|value| !others.contains(value)) {
                        add(&shown, Some(value));
                    }
                    for value in others.iter().filter(|value| !values.contains(value)) {
                        add(&shown, Some(value));
                    }
                    true
                }
                Component::SubsetOf(other) => {
                    let others = self.reached(other, focus, false);
                    for value in values.iter().filter(|value| !others.contains(value)) {
                        add(&shown, Some(value));
                    }
                    true
                }
                Component::SomeValue(_) => {
                    let shape = nested.members()[0];
                    values
                        .iter()
                        .any(|value| self.conforms(shape.as_ref(), value))
                }
                Component::Disjoint(other) => {
                    let others = self.reached(other, focus, false);
                    for value in values.iter().filter(|value| others.contains(value)) {
                        add(&shown, Some(value));
                    }
                    true
                }
                Component::LessThan(other) | Component::LessThanOrEquals(other) => {
                    let or_equal = matches!(constraint, Component::LessThanOrEquals(_));
                    for value in &values {
                        for other in self.reached(other, focus, false) {
                            let is_less = match Self::order(value, other) {
                                Some(Ordering::Less) => true,
                                Some(Ordering::Equal) => or_equal,
                                _ => false,
                            };
                            if !is_less {
                                add(&shown, Some(value));
                            }
                        }
                    }
                    true
                }
                Component::UniqueValuesFor(names) => {
                    let values_of = |node: &Term| {
                        let names = names.iter();
                        let values =
                            names.map(|name| self.objects(node, name.as_str()).into_iter());
                        values.map(Iterator::collect).collect::<Vec<HashSet<_>>>()
                    };
                    let targets = self.targets(shape);
                    for value in &values {
                        let own = values_of(value);
                        let mut others = targets.iter().filter(|other| *other != value);
                        if own.iter().any(|values| !values.is_empty())
                            && others.any(|other| values_of(other) == own)
                        {
                            add(&shown, None);
                        }
                    }
                    true
                }
                Component::ReifierShape {
                    reification_required,
                    ..
                } => {
                    let property: Term = Term::iri(shown[1..shown.len() - 1].parse().unwrap());
                    for value in &values {
                        let is_it = |o: &Term| match o {
                            Term::Triple(triple) => {
                                let subject = match triple.subject() {
                                    Subject::Iri(iri) => Term::Iri(iri.clone()),
                                    Subject::BlankNode(node) => Term::BlankNode(node.clone()),
                                    Subject::Extension(never) => match *never {},
                                };
                                let predicate = Term::Iri(triple.predicate().clone());
                                subject == *focus
                                    && predicate == property
                                    && triple.object() == *value
                            }
                            _ => false,
                        };
                        let reifies = v::REIFIES.parse().unwrap();
                        let reifiers = self.having(&reifies).filter(|[.., o]| is_it(o));
                        let reifiers: Vec<_> = reifiers.map(|[r, ..]| r).collect();
                        if reifiers.is_empty() && *reification_required == Some(true) {
                            add(&shown, Some(value));
                        }
                        for reifier in reifiers {
                            if !self.conforms(nested.members()[0].as_ref(), reifier) {
                                add(&shown, Some(value));
                            }
                        }
                    }
                    true
                }
                Component::Closed {
                    closedness,
                    ignored_properties,
                } => {
                    for value in &values {
                        let mut allowed = ignored_properties.clone();
                        if *closedness == Closedness::ByTypes {
                            let all = &self.shapes.by_types().0;
                            let types = self.objects(value, TYPE);
                            let places = (0..all.len()).filter(|n| types.contains(&&all[*n].id));
                            let mut open: Vec<_> = places.collect();
                            let mut next = 0;
                            while let Some(place) = open.get(next).copied() {
                                allowed.extend(all[place].properties.iter().cloned());
                                for more in &all[place].more {
                                    if !open.contains(more) {
                                        open.push(*more);
                                    }
                                }
                                next += 1;
                            }
                        }
                        for [s, p, o] in self.data {
                            let Term::Iri(property) = p else { panic!() };
                            if s == *value && !allowed.contains(property) {
                                add(&format!("<{property}>"), Some(o));
                            }
                        }
                    }
                    true
                }
                other => {
                    for value in &values {
                        if !self.holds(other, nested, value) {
                            add(&shown, Some(value));
                        }
                    }
                    true
                }
            };
            if !holds {
                add(&shown, None);
            }
        }
        for property in shape.properties() {
            for value in &values {
                self.check(self.shapes.get(*property), value, found);
            }
        }
    }
    fn holds(&self, constraint: &Constraint, nested: &Nested, value: &'a Term) -> bool {
        let members = nested.members();
        let count = || {
            let conforming = members
                .iter()
                .filter(|shape| self.conforms(shape.as_ref(), value));
            conforming.count()
        };
        match constraint {
            Component::In(members) => members.contains(value),
            Component::Class(classes) => classes.iter().any(|class| self.is_instance(value, class)),
            Component::RootClass(classes) => {
                matches!(value, Term::Iri(_))
                    && classes
                        .iter()
                        .any(|class| self.is_below(vec![value], class))
            }
            Component::MinListLength(least) => {
                let list = self.list(value);
                list.is_some_and(|list| least.is_reached_by(list.len() as u64))
            }
            Component::MaxListLength(most) => {
                let list = self.list(value);
                list.is_some_and(|list| !most.is_exceeded_by(list.len() as u64))
            }
            Component::UniqueMembers(is_on) => self.list(value).is_some_and(|list| {
                let distinct: HashSet<_> = list.iter().collect();
                !is_on || distinct.len() == list.len()
            }),
            Component::MemberShape(_) => self.list(value).is_some_and(|list| {
                let mut list = list.into_iter();
                list.all(|member| self.conforms(members[0].as_ref(), member))
            }),
            Component::Node(_) | Component::And(_) => count() == members.len(),
            Component::Not(_) => count() == 0,
            Component::Or(_) => count() > 0,
            Component::Xone(_) => count() == 1,
            other => ValueTest::of(other).unwrap().accepts(&value.borrowed()),
        }
    }
    fn language(value: &Term) -> Option<String> {
        let shown = text(value);
        let (_, tag) = shown.rsplit_once("\"@")?;
        Some(tag.to_lowercase())
    }
    fn order(a: &Term, b: &Term) -> Option<Ordering> {
        let value = |term: &Term| match term.borrowed() {
            Term::Literal(literal) => OrderedValue::of(&literal),
            _ => None,
        };
        value(a)?.compare(&value(b)?)
    }
}
