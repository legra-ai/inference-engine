//! The shapes that values have to conform to.
use super::{
    Constraint, IllFormed, Nested, ShapeError, ShapesGraph, annotation::Declared, reader::Reader,
    values::Values, vocabulary as v,
};
use rdf_structural_model::Term;
use shacl_structural_model::Component;
use std::{collections::HashSet, slice};

impl ShapesGraph {
    /// The shapes that a shape refers to, sometimes twice.
    pub(super) fn referred_by<'g>(&'g self, shape: &Term) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found: Vec<_> = self.objects(shape, v::PROPERTY).collect();
        found.extend(
            v::TO_SHAPE
                .iter()
                .flat_map(|property| self.objects(shape, property)),
        );
        for head in v::TO_SHAPES
            .iter()
            .flat_map(|property| self.objects(shape, property))
        {
            found.extend(self.members(head));
        }
        found
    }
    /// The qualified shapes next to the one of a property shape: those of all shapes that have it.
    pub(super) fn siblings<'g>(&'g self, property_shape: &Term) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found = Vec::new();
        for parent in self.owners(&[v::PROPERTY], property_shape) {
            for property in self.objects(parent, v::PROPERTY) {
                found.extend(self.objects(property, v::QUALIFIED));
            }
        }
        let mut seen = HashSet::new();
        found.retain(|shape| seen.insert(*shape));
        found
    }
    /// The members of a list, as far as it goes. A list that is not complete is an error once the
    /// shape is read.
    pub(super) fn members<'g>(&'g self, head: &'g Term) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph, as is the other one.
        let (mut found, mut seen) = (Vec::new(), HashSet::new());
        let mut next = Some(head);
        while let Some(cell) = next.filter(|cell| seen.insert(*cell)) {
            found.extend(self.objects(cell, v::FIRST));
            next = self.objects(cell, v::REST).next();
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
        self.reifiers(&mut found)?;
        Ok(found)
    }
    /// The shapes for those nodes that say something about the statements with the values.
    fn reifiers(self, found: &mut Vec<Declared<'g>>) -> Result<(), ShapeError> {
        let is_stated = self.all(v::REIFICATION_REQUIRED).next().is_some();
        let required = self.flag(v::REIFICATION_REQUIRED)?;
        let mut shapes = self.all(v::REIFIER_SHAPE).peekable();
        if shapes.peek().is_none() {
            let alone = self.ill_formed(v::REIFICATION_REQUIRED, IllFormed::RequiredAlone);
            return if is_stated { Err(alone) } else { Ok(()) };
        }
        self.needs_path(v::REIFIER_SHAPE)?;
        if !matches!(self.one(v::PATH)?, Some(Term::Iri(_))) {
            return Err(self.ill_formed(v::REIFIER_SHAPE, IllFormed::LongPath));
        }
        for shape in shapes {
            let constraint = Component::ReifierShape {
                shape: shape.clone(),
                reification_required: is_stated.then_some(required),
            };
            let declared = Declared::by(v::REIFIER_SHAPE, shape, constraint);
            found.push(declared.with(v::REIFICATION_REQUIRED));
        }
        Ok(())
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
    pub(super) fn nested(
        &self,
        values: Values<'_>,
        constraint: &Constraint,
    ) -> Result<Nested, ShapeError> {
        let (property, shapes) = match constraint {
            Component::Node(shape) => (v::NODE, slice::from_ref(shape)),
            Component::Not(shape) => (v::NOT, slice::from_ref(shape)),
            Component::SomeValue(shape) => (v::SOME_VALUE, slice::from_ref(shape)),
            Component::MemberShape(shape) => (v::MEMBER_SHAPE, slice::from_ref(shape)),
            Component::ReifierShape { shape, .. } => (v::REIFIER_SHAPE, slice::from_ref(shape)),
            Component::QualifiedValueShape { shape, .. } => (v::QUALIFIED, slice::from_ref(shape)),
            Component::And(shapes) => (v::AND, shapes.as_slice()),
            Component::Or(shapes) => (v::OR, shapes.as_slice()),
            Component::Xone(shapes) => (v::XONE, shapes.as_slice()),
            _ => return Ok(Nested::default()),
        };
        let place = |shape| self.place(values, property, shape);
        let siblings = match constraint {
            Component::QualifiedValueShape {
                shape,
                disjoint: true,
                ..
            } => {
                let found = self.graph().siblings(values.id).into_iter();
                let others = found.filter(|sibling| *sibling != shape);
                others.map(place).collect::<Result<_, _>>()?
            }
            _ => Vec::new(),
        };
        Ok(Nested {
            members: shapes.iter().map(place).collect::<Result<_, _>>()?,
            siblings,
        })
    }
}
