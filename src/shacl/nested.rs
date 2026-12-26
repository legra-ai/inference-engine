//! The shapes that values have to conform to.
use super::{
    Constraint, Nested, ShapeError, ShapesGraph, annotation::Declared, reader::Reader,
    values::Values, vocabulary as v,
};
use rdf_structural_model::Term;
use shacl_structural_model::Component;
use std::collections::HashSet;

/// Constraints whose value is a shape.
const ONE: [&str; 5] = [
    v::NODE,
    v::NOT,
    v::QUALIFIED,
    v::SOME_VALUE,
    v::MEMBER_SHAPE,
];
/// Constraints whose value is a list of shapes.
const SEVERAL: [&str; 3] = [v::AND, v::OR, v::XONE];

impl ShapesGraph {
    /// The shapes that a shape refers to, sometimes twice.
    pub(super) fn referred_by<'g>(&'g self, shape: &Term) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found: Vec<_> = self.objects(shape, v::PROPERTY).collect();
        found.extend(
            ONE.iter()
                .flat_map(|property| self.objects(shape, property)),
        );
        for head in SEVERAL
            .iter()
            .flat_map(|property| self.objects(shape, property))
        {
            // A list that is not complete is an error once the shape is read.
            let mut seen = HashSet::new();
            let mut next = Some(head);
            while let Some(cell) = next.filter(|cell| seen.insert(*cell)) {
                found.extend(self.objects(cell, v::FIRST));
                next = self.objects(cell, v::REST).next();
            }
        }
        found
    }
}
impl<'g> Values<'g> {
    /// The constraints that are about other shapes, but for those of `sh:property`.
    pub fn shape_constraints(self) -> Result<Vec<Declared<'g>>, ShapeError> {
        type OfMembers = fn(Vec<Term>) -> Constraint;
        type OfShape = fn(Term) -> Constraint;
        const SINGLE: [(&str, OfShape); 4] = [
            (v::NODE, Component::Node),
            (v::NOT, Component::Not),
            (v::MEMBER_SHAPE, Component::MemberShape),
            (v::SOME_VALUE, Component::SomeValue),
        ];
        const LISTS: [(&str, OfMembers); 3] = [
            (v::AND, Component::And),
            (v::OR, Component::Or),
            (v::XONE, Component::Xone),
        ];
        // bounded: by the statements of the shape.
        let mut found = Vec::new();
        for (property, constraint) in SINGLE {
            for shape in self.all(property) {
                found.push(Declared::by(property, shape, constraint(shape.clone())));
            }
        }
        for (property, constraint) in LISTS {
            for list in self.all(property) {
                let members = self.list(property, list)?;
                let constraint = constraint(members.into_iter().cloned().collect());
                found.push(Declared::by(property, list, constraint));
            }
        }
        self.qualified(&mut found)?;
        Ok(found)
    }
    /// The two limits are constraints of their own.
    fn qualified(self, found: &mut Vec<Declared<'g>>) -> Result<(), ShapeError> {
        let counts = [self.count(v::QUALIFIED_MIN)?, self.count(v::QUALIFIED_MAX)?];
        // A constraint has a shape and a count. One without the other says nothing.
        let Some(shape) = self.one(v::QUALIFIED)? else {
            return Ok(());
        };
        self.needs_path(v::QUALIFIED)?;
        let [min_count, max_count] = counts;
        let disjoint = self.flag(v::QUALIFIED_DISJOINT)?;
        let limits = [
            (v::QUALIFIED_MIN, min_count, None),
            (v::QUALIFIED_MAX, None, max_count),
        ];
        for (property, min_count, max_count) in limits {
            if min_count.is_some() || max_count.is_some() {
                let constraint = Component::QualifiedValueShape {
                    shape: shape.clone(),
                    min_count,
                    max_count,
                    disjoint,
                };
                let declared = Declared::once(v::QUALIFIED, constraint);
                found.push(declared.with(v::QUALIFIED_DISJOINT).with(property));
            }
        }
        Ok(())
    }
}
impl Reader<'_> {
    /// Where the shapes are that a constraint refers to.
    pub(super) fn nested(&self, values: Values<'_>, constraint: &Constraint) -> Nested {
        let places = |shapes: &[Term]| shapes.iter().map(|shape| self.place(shape)).collect();
        match constraint {
            Component::Node(shape)
            | Component::Not(shape)
            | Component::SomeValue(shape)
            | Component::MemberShape(shape) => Nested {
                members: places(std::slice::from_ref(shape)),
                siblings: Vec::new(),
            },
            Component::And(shapes) | Component::Or(shapes) | Component::Xone(shapes) => Nested {
                members: places(shapes),
                siblings: Vec::new(),
            },
            Component::QualifiedValueShape {
                shape, disjoint, ..
            } => {
                let siblings = disjoint.then(|| self.siblings(values.id, shape));
                Nested {
                    members: places(std::slice::from_ref(shape)),
                    siblings: siblings.unwrap_or_default(),
                }
            }
            _ => Nested::default(),
        }
    }
    /// The other qualified shapes of the shapes that have this property shape.
    fn siblings(&self, property_shape: &Term, own: &Term) -> Vec<Option<super::ShapeIndex>> {
        let graph = self.graph();
        // bounded: by the statements of the shapes graph.
        let mut found: Vec<&Term> = Vec::new();
        for parent in self.parents(property_shape) {
            for property in graph.objects(parent, v::PROPERTY) {
                for shape in graph.objects(property, v::QUALIFIED) {
                    if shape != own && !found.contains(&shape) {
                        found.push(shape);
                    }
                }
            }
        }
        found.into_iter().map(|shape| self.place(shape)).collect()
    }
}
