use super::{
    super::{
        plan::{Calculation, Group, Link, Pattern, Step, Table},
        rows::WIDEST,
        slot::Slots,
        unsupported::{Construct, UnsupportedQuery},
    },
    names::{Names, Translated},
};
use crate::sparql_syntax::{Position, query};
use std::sync::Arc;

impl query::ElementKind {
    /// Whether it is joined with what stands before it, and not something done to that.
    const fn is_joined(&self) -> bool {
        !matches!(
            self,
            Self::Bind(..) | Self::Optional(_) | Self::Minus(_) | Self::Filter(_)
        )
    }
}
impl Names {
    /// `position` is where the group belongs. What new terms belong to at its end stays known.
    pub fn group(&mut self, position: Position, group: &query::Group) -> Translated<Group> {
        let mut elements = group.elements.iter().map(|element| &element.kind);
        let first = elements.find(|kind| !matches!(kind, query::ElementKind::Filter(_)));
        self.same_solution = None;
        let mut translated = Group {
            is_empty_first: first.is_none_or(|kind| !kind.is_joined()),
            ..Group::default()
        };
        for element in &group.elements {
            let is_same = match element.kind {
                query::ElementKind::Filter(_) => continue,
                query::ElementKind::Bind(..) => true,
                // Nothing is joined with it.
                query::ElementKind::Group(_) => translated.steps.is_empty(),
                _ => false,
            };
            if !is_same {
                self.same_solution = None;
            }
            translated.push(self.step(element, &translated.provided)?);
            if !is_same {
                self.same_solution = None;
            }
        }
        for element in &group.elements {
            if let query::ElementKind::Filter(value) = &element.kind {
                let filter = self.value(element.position, value, &translated.provided)?;
                translated.mentioned.append(&mut filter.mentioned());
                translated.filters.push(filter);
            }
        }
        let filters = translated.filters.iter();
        let answers = translated.steps.iter().flat_map(Step::calculations);
        let answers = answers.chain(filters).map(Calculation::added);
        self.check_width(
            position,
            &translated.provided,
            &translated.mentioned,
            answers.max().unwrap_or(0),
        )?;
        Ok(translated)
    }
    /// Refuse solutions that have no room in a row. `answers` is for the most `EXISTS` that one
    /// expression has.
    pub fn check_width(
        &self,
        position: Position,
        provided: &Slots,
        mentioned: &Slots,
        answers: usize,
    ) -> Translated<()> {
        // Those from around can have two columns, and two are for the places of a start and a row.
        let around: Slots = self.given.union(&self.outside).copied().collect();
        let around: Slots = around
            .into_iter()
            .filter(|slot| self.given.contains(slot) || mentioned.contains(slot))
            .collect();
        let twice = mentioned.intersection(&around).count();
        if provided.union(&around).count() + twice + answers + 2 <= WIDEST && self.has_room() {
            return Ok(());
        }
        Err(UnsupportedQuery {
            position,
            construct: Construct::TooManyVariables { most: WIDEST - 2 },
        })
    }
    fn step(&mut self, element: &query::Element, provided: &Slots) -> Translated<Step> {
        use query::ElementKind as Kind;
        let position = element.position;
        let refused = |name| UnsupportedQuery {
            position,
            construct: Construct::Named(name),
        };
        Ok(match &element.kind {
            Kind::Triples(items) => Step::Links(self.links(items)),
            Kind::Group(group) => {
                Step::Join(Pattern::Group(Arc::new(self.group(position, group)?)))
            }
            Kind::Union(parts) => {
                let parts = parts
                    .iter()
                    .map(|part| self.group(position, part).map(Arc::new));
                Step::Join(Pattern::Union(parts.collect::<Translated<_>>()?))
            }
            Kind::Optional(group) => {
                // Its filters can ask about the variables before it, so their EXISTS too.
                let inside = self.outer.union(provided).copied().collect();
                let before = std::mem::replace(&mut self.outer, inside);
                let group = self.group(position, group);
                self.outer = before;
                let mut group = group?;
                let filters = std::mem::take(&mut group.filters);
                Step::Optional(Arc::new(group), filters)
            }
            Kind::Minus(_) if !self.outside.is_empty() => {
                return Err(refused("MINUS in an EXISTS"));
            }
            Kind::Minus(group) => Step::Minus(Arc::new(self.group(position, group)?)),
            Kind::Bind(value, variable) => {
                let value = self.value(position, value, provided)?;
                Step::Bind(value, self.assigned(position, variable)?)
            }
            Kind::Values(table) => Step::Join(Pattern::Table(self.table(table)?)),
            Kind::Graph(name, group) if self.has_base && name.is_base() => {
                self.reads_input = true;
                Step::Join(Pattern::OfInput(Arc::new(self.group(position, group)?)))
            }
            Kind::Graph(..) if self.has_base => {
                return Err(refused("GRAPH, but for GRAPH <urn:graph:base>,"));
            }
            Kind::Graph(..) => return Err(refused("GRAPH")),
            Kind::Select(select) => {
                // It does not see the solutions before an `OPTIONAL` that it is in.
                let outer = std::mem::take(&mut self.outer);
                let select = self.select(select)?;
                self.outer = outer;
                Step::Join(Pattern::Select(Arc::new(select)))
            }
            // The caller takes them together.
            Kind::Filter(_) => return Err(refused("FILTER here")),
        })
    }
    pub fn table(&mut self, table: &query::Table) -> Translated<Table> {
        let columns = table.variables.iter();
        let columns = columns.map(|variable| self.variable(variable)).collect();
        let rows = table.rows.iter().map(|row| {
            let terms = row.iter().map(|term| match term {
                None => Ok(None),
                Some(term) => match term.ground() {
                    Some(term) => Ok(Some(self.constant(term))),
                    None => Err(UnsupportedQuery {
                        position: table.position,
                        construct: Construct::Named("a literal as the subject of a triple term"),
                    }),
                },
            });
            terms.collect()
        });
        let rows = rows.collect::<Translated<_>>()?;
        Ok(Table { columns, rows })
    }
}
impl Group {
    fn push(&mut self, step: Step) {
        let (provided, mentioned) = step.slots();
        self.provided.extend(provided);
        self.mentioned.extend(mentioned);
        self.steps.push(step);
    }
}
impl Step {
    /// The expressions that are calculated for the solutions of the group itself.
    fn calculations(&self) -> &[Calculation] {
        match self {
            Self::Bind(value, _) => std::slice::from_ref(value),
            Self::Optional(_, filters) => filters,
            _ => &[],
        }
    }
    /// Every variable that stands somewhere in it.
    pub(in super::super) fn mentioned(&self) -> Slots {
        self.slots().1
    }
    /// The variables that it can give values to, and all that stand in it.
    fn slots(&self) -> (Slots, Slots) {
        match self {
            Self::Links(links) => {
                let slots = Link::slots(links);
                (slots.clone(), slots)
            }
            Self::Join(pattern) => pattern.slots(),
            Self::Optional(group, filters) => {
                let mut mentioned = group.mentioned.clone();
                for filter in filters {
                    mentioned.append(&mut filter.mentioned());
                }
                (group.provided.clone(), mentioned)
            }
            Self::Minus(group) => (Slots::new(), group.mentioned.clone()),
            Self::Bind(value, slot) => {
                let mut mentioned = value.mentioned();
                mentioned.insert(*slot);
                (Slots::from([*slot]), mentioned)
            }
        }
    }
}
impl Pattern {
    fn slots(&self) -> (Slots, Slots) {
        match self {
            Self::Group(group) | Self::OfInput(group) => {
                (group.provided.clone(), group.mentioned.clone())
            }
            Self::Union(parts) => {
                let provided = parts.iter().flat_map(|part| &part.provided);
                let mentioned = parts.iter().flat_map(|part| &part.mentioned);
                (provided.copied().collect(), mentioned.copied().collect())
            }
            Self::Table(table) => {
                let slots: Slots = table.columns.iter().copied().collect();
                (slots.clone(), slots)
            }
            Self::Select(select) => (select.projected(), select.mentioned()),
        }
    }
}
