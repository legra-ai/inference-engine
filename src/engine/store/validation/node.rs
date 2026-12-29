//! One focus node of a shape, while its values are read.
use super::{
    Check, Plan,
    output::{Applied, Asked, Found},
    plan::{Members, Verdict},
    shape_use::ShapeUse,
};
use crate::{
    engine::id::{Id, TermClass},
    shacl::{QueryKind, Switched},
};

pub(super) struct Node<'p> {
    plan: &'p Plan,
    shape: ShapeUse,
    node: Applied,
    count: u64,
    /// Whether the value of each `sh:hasValue` was found, by the place of the constraint.
    // bounded: the constraints of one shape.
    has: Vec<bool>,
    /// What is out of use for the node, by the places of the constraints and property shapes.
    // bounded: the parts of one shape, as the other one.
    without: Vec<bool>,
    without_properties: Vec<bool>,
}
impl<'p> Node<'p> {
    pub fn new(plan: &'p Plan, shape: ShapeUse) -> Self {
        let parts = plan.shape(shape);
        Self {
            without: vec![false; parts.checks.len()],
            without_properties: vec![false; parts.properties.len()],
            plan,
            shape,
            node: Applied::default(),
            count: 0,
            has: vec![false; parts.checks.len()],
        }
    }
    pub fn start(&mut self, node: Applied) {
        self.node = node;
        self.count = 0;
        self.has.fill(false);
        self.without.fill(false);
        self.without_properties.fill(false);
    }
    /// Ignore a part of the shape for the node.
    pub fn leave_out(&mut self, part: Switched) {
        match part {
            Switched::Shape => {}
            Switched::Constraint(place) => self.without[place] = true,
            Switched::Property(place) => self.without_properties[place] = true,
        }
    }
    const fn asked(&self, place: u64) -> Asked {
        Asked {
            shape: self.shape,
            place,
            node: self.node,
        }
    }
    pub fn values(&mut self, values: &[u64], found: &mut Found<'_>) {
        let (plan, number) = (self.plan, self.shape.number());
        let Applied { focus, times } = self.node;
        let shape = plan.shape(self.shape);
        self.count += values.len() as u64;
        for (index, check) in shape.checks.iter().enumerate() {
            if self.without[index] {
                continue;
            }
            let place = index as u64;
            let asked = self.asked(place);
            let values = values.iter().copied();
            match check {
                Check::MinCount(_) | Check::MaxCount(_) | Check::Query(QueryKind::Solutions) => {}
                Check::Query(QueryKind::Values | QueryKind::Expression | QueryKind::NodeShapes) => {
                    let rows = values.map(|value| [number, place, focus, value, times]);
                    found.queried.extend(rows);
                }
                Check::HasValue(wanted) => {
                    let wanted = wanted.map(Id::number);
                    self.has[index] |= values.into_iter().any(|value| Some(value) == wanted);
                }
                Check::In(members) => {
                    let others = values.filter(|value| !members.contains(&Id::from_number(*value)));
                    others.for_each(|value| found.violated(asked, value));
                }
                Check::Class(set) => {
                    for value in values {
                        if Id::from_number(value).class().is_literal() {
                            found.violated(asked, value);
                        } else {
                            let row = [u64::from(*set), value, number, place, focus, times];
                            found.classes.push(row);
                        }
                    }
                }
                Check::RootClass(set) => {
                    for value in values {
                        let class = Id::from_number(value).class();
                        if matches!(class, TermClass::Iri | TermClass::ContainerIri) {
                            let row = [u64::from(*set), value, number, place, focus, times];
                            found.classes.push(row);
                        } else {
                            found.violated(asked, value);
                        }
                    }
                }
                Check::Value(test) => {
                    for value in values {
                        match test.quickly(Id::from_number(value)) {
                            Some(true) => {}
                            Some(false) => found.violated(asked, value),
                            None => found.tests.push([value, number, place, focus, times]),
                        }
                    }
                }
                Check::UniqueLang => {
                    let literals =
                        values.filter(|value| Id::from_number(*value).class().is_literal());
                    let rows = literals.map(|value| [value, number, place, focus, times]);
                    found.tests.extend(rows);
                }
                Check::List(_) => {
                    let rows = values.map(|value| [value, number, place, focus, times]);
                    found.lists.extend(rows);
                }
                Check::Unique { number: unique, .. } => {
                    let rows = values.map(|value| [*unique, value, number, focus, times]);
                    found.unique.extend(rows);
                }
                Check::Reifiers { property, .. } => {
                    // A property without an identifier has no values.
                    if let Some(property) = property.map(Id::number) {
                        let rows =
                            values.map(|value| [property, focus, value, number, place, times]);
                        found.reified.extend(rows);
                    }
                }
                Check::Closed(_) | Check::ClosedByTypes(_) => {
                    let rows = values.map(|value| [value, number, place, focus, times]);
                    found.closed.extend(rows);
                }
                Check::Equals | Check::SubsetOf | Check::Disjoint => {
                    let rows = values.map(|value| [number, place, focus, value, 0, times]);
                    found.pairs.extend(rows);
                }
                Check::Less { .. } => {
                    let rows = values.map(|value| [number, place, focus, 0, value, times]);
                    found.ordered.extend(rows);
                }
                Check::Members(members) => {
                    values.for_each(|value| Self::ask(asked, members, value, found));
                }
            }
        }
        let properties = shape.properties.iter().zip(&self.without_properties);
        for (property, _) in properties.filter(|(_, is_out)| !**is_out) {
            let property = self.shape.beside(*property);
            let reports = self.shape.reports();
            // Whoever only decides does not count.
            let times = if reports { times } else { 0 };
            let layer = plan.layer(property);
            let number = property.number();
            let rows = values.iter();
            found
                .focus
                .extend(rows.map(|value| (layer, [number, *value, times])));
            if !reports {
                let asked = self.asked(Asked::PROPERTY);
                for value in values {
                    found.nest(property, asked, 0, *value);
                }
            }
        }
    }
    /// Have all members of a constraint decide about a value.
    fn ask(asked: Asked, members: &Members, value: u64, found: &mut Found<'_>) {
        if members.shapes.is_empty() && matches!(members.verdict, Verdict::Any | Verdict::One) {
            found.violated(asked, value);
        }
        for (member, shape) in members.shapes.iter().enumerate() {
            let member = member as u64;
            match shape {
                // Every node conforms to a deactivated shape.
                None => found.decided(asked, member, value, true),
                Some(shape) => found.ask(*shape, asked, member, value),
            }
        }
    }
    /// Values of the other path of a constraint.
    pub fn others(&self, place: u64, values: &[u64], found: &mut Found<'_>) {
        if self.without[place as usize] {
            return;
        }
        let number = self.shape.number();
        let Applied { focus, times } = self.node;
        let values = values.iter();
        if let Check::Less { .. } = self.plan.shape(self.shape).checks[place as usize] {
            let rows = values.map(|value| [number, place, focus, 1, *value, times]);
            found.ordered.extend(rows);
        } else {
            let rows = values.map(|value| [number, place, focus, *value, 1, times]);
            found.pairs.extend(rows);
        }
    }
    /// What only all values together tell.
    pub fn end(&self, found: &mut Found<'_>) {
        let checks = self.plan.shape(self.shape).checks.iter();
        for (index, check) in checks
            .enumerate()
            .filter(|(index, _)| !self.without[*index])
        {
            let asked = self.asked(index as u64);
            let holds = match check {
                Check::MinCount(least) => least.is_reached_by(self.count),
                Check::MaxCount(most) => !most.is_exceeded_by(self.count),
                Check::HasValue(_) => self.has[index],
                Check::Query(QueryKind::Solutions) => {
                    let Applied { focus, times } = self.node;
                    let row = [self.shape.number(), index as u64, focus, 0, times];
                    found.queried.push(row);
                    true
                }
                Check::Members(Members {
                    verdict: Verdict::AtLeast(least),
                    ..
                }) if !least.is_reached_by(0) => {
                    // So that a node counts of which no value conforms.
                    found.outcome(asked, 0, 0, false);
                    true
                }
                _ => true,
            };
            if !holds {
                found.violated(asked, 0);
            }
        }
    }
}
