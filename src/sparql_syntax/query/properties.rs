//! The properties whose statements a query reads by their names.
use super::{ComputedKind, ElementKind, Group, Projection, Query, Select, Value};
use crate::sparql_syntax::{PredicatePattern, TriplesItem};
use iri_rfc3987::Iri;

impl Query {
    /// Visit the property of each pattern, also those in paths, sub-queries and `EXISTS`. A
    /// variable in its place can stand for any.
    pub fn visit_properties<'q>(&'q self, visitor: &mut impl FnMut(&'q Iri<String>)) {
        self.select.visit_properties(visitor);
    }
}
impl Select {
    fn visit_properties<'q>(&'q self, visitor: &mut dyn FnMut(&'q Iri<String>)) {
        if let Projection::Some(all) = &self.projection {
            let values = all.iter().filter_map(|one| one.value.as_ref());
            values.for_each(|value| value.visit_properties(visitor));
        }
        self.pattern.visit_properties(visitor);
        let keys = self.keys.iter().flatten().map(|key| &key.value);
        let order = self.order.iter().map(|key| &key.value);
        for value in keys.chain(&self.having).chain(order) {
            value.visit_properties(visitor);
        }
    }
}
impl Group {
    fn visit_properties<'q>(&'q self, visitor: &mut dyn FnMut(&'q Iri<String>)) {
        for element in &self.elements {
            match &element.kind {
                ElementKind::Triples(items) => {
                    for item in items {
                        match item {
                            TriplesItem::Triple(triple) => {
                                if let PredicatePattern::Iri(iri) = &triple.predicate {
                                    visitor(iri);
                                }
                            }
                            TriplesItem::Path(path) => {
                                path.path.visit_properties(&mut |iri| visitor(iri));
                            }
                        }
                    }
                }
                ElementKind::Filter(value) | ElementKind::Bind(value, _) => {
                    value.visit_properties(visitor);
                }
                ElementKind::Group(inner)
                | ElementKind::Optional(inner)
                | ElementKind::Minus(inner)
                | ElementKind::Graph(_, inner) => inner.visit_properties(visitor),
                ElementKind::Union(parts) => {
                    parts.iter().for_each(|part| part.visit_properties(visitor));
                }
                ElementKind::Values(_) => {}
                ElementKind::Select(select) => select.visit_properties(visitor),
            }
        }
    }
}
impl Value {
    fn visit_properties<'q>(&'q self, visitor: &mut dyn FnMut(&'q Iri<String>)) {
        for part in &self.computed {
            match &part.kind {
                ComputedKind::Exists(group) => group.visit_properties(visitor),
                ComputedKind::Aggregate(aggregate) => {
                    if let Some(argument) = &aggregate.argument {
                        argument.visit_properties(visitor);
                    }
                }
            }
        }
    }
}
