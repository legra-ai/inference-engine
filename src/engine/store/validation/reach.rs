//! The classes that a pass can ask about.
use super::{Check, Plan, Target, plan::Planned, shape_use::ShapeUse};
use std::collections::{BTreeSet, HashSet};

impl Plan {
    /// The numbers of the sets of classes that count when these shapes decide about their target
    /// nodes: their own, and those of all shapes that they refer to in any way.
    /// `None` means all shapes.
    pub fn sets_of(&self, shapes: Option<&[usize]>) -> BTreeSet<u32> {
        // An expression can give any shape.
        let Some(shapes) = shapes.filter(|_| !self.keeps_decisions) else {
            // bounded: by the statements of the shapes graph, as the one below.
            return (0..self.classes.sets.len() as u32).collect();
        };
        let mut sets = BTreeSet::new();
        // bounded: by the shapes, as the other one.
        let mut open = shapes.to_vec();
        let mut seen: HashSet<_> = shapes.iter().copied().collect();
        while let Some(place) = open.pop() {
            let shape = self.at(place);
            sets.extend(shape.own_sets());
            open.extend(shape.referred().filter(|place| seen.insert(*place)));
        }
        sets
    }
}
impl Planned {
    /// Those that the shape names itself. Its targets count too, as `sh:uniqueValuesFor` compares
    /// a node with them.
    fn own_sets(&self) -> impl Iterator<Item = u32> {
        let targets = self.targets.iter().filter_map(|target| match target {
            Target::Class(set) => Some(*set),
            Target::Node(_) | Target::SubjectsOf(_) | Target::ObjectsOf(_) | Target::Where(_) => {
                None
            }
        });
        let checks = self.checks.iter().filter_map(|check| match check {
            Check::Class(set) | Check::RootClass(set) => Some(*set),
            _ => None,
        });
        targets.chain(checks)
    }
    /// The places of all shapes that it refers to.
    fn referred(&self) -> impl Iterator<Item = usize> {
        let targets = self.targets.iter().filter_map(|target| match target {
            Target::Where(shape) => *shape,
            _ => None,
        });
        let below = self.below(ShapeUse::deciding(0)).map(ShapeUse::place);
        targets.chain(self.conditions.iter().copied()).chain(below)
    }
}
