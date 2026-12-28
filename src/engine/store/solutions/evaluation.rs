use super::{
    super::{Env, derive::Calculator, lexicon::Lexicon, run::Run, tasks::Running},
    bag::Bag,
    frame::Frame,
    join::Join,
    plan::{Group, Pattern, Step, Table},
    rows::RowSession,
    slot::{Slot, Slots},
};
use crate::engine::id::Id;
use iri_rfc3987::Iri;
use std::{collections::HashMap, io, pin::Pin, sync::Arc};

/// The evaluation of one query over the statements of a graph.
///
/// Each operator has the solutions of all starts at once as sorted rows, and passes them on so.
pub(super) struct Evaluation {
    pub env: Arc<Env>,
    // bounded: the runs of a view.
    pub runs: Vec<Arc<Run>>,
    /// Those of the input alone.
    // bounded: as the others.
    pub input: Option<Vec<Arc<Run>>>,
    /// The identifiers of the terms of the plan.
    // bounded: by the text of one query, as the properties.
    pub terms: Arc<[u64]>,
    pub properties: Arc<HashMap<Iri<String>, Id>>,
    pub calculator: Calculator,
}
type Evaluating = Pin<Box<dyn Future<Output = io::Result<Bag>> + Send>>;

impl Evaluation {
    fn fork(&self) -> Self {
        Self {
            env: self.env.clone(),
            runs: self.runs.clone(),
            input: self.input.clone(),
            terms: self.terms.clone(),
            properties: self.properties.clone(),
            calculator: self.calculator.fork(),
        }
    }
    /// The solutions of a group, with those columns of `wanted` that can have a value.
    ///
    /// It is a task of its own, so that groups in groups do not need more of one stack.
    pub async fn group(
        &self,
        frame: &Arc<Frame>,
        group: &Arc<Group>,
        wanted: Slots,
    ) -> io::Result<Bag> {
        let solutions = self.fork().solutions(frame.clone(), group.clone(), wanted);
        Running(tokio::spawn(solutions)).end().await
    }
    fn solutions(mut self, frame: Arc<Frame>, group: Arc<Group>, wanted: Slots) -> Evaluating {
        Box::pin(async move {
            let frame = &frame;
            // What is needed after each step.
            // bounded: by the text of one query.
            let mut later = Vec::with_capacity(group.steps.len());
            let mut needed = wanted.clone();
            for filter in &group.filters {
                needed.append(&mut filter.mentioned());
            }
            for step in group.steps.iter().rev() {
                later.push(needed.clone());
                needed.append(&mut step.mentioned());
            }
            let mut found = Bag::one(&self.env).await?;
            found.certain = if group.is_empty_first {
                frame.given.clone()
            } else {
                frame.from_group.clone()
            };
            for (step, needed) in group.steps.iter().zip(later.iter().rev()) {
                found = self.step(frame, found, step, needed).await?;
            }
            self.keep(frame, found, &group.filters, &wanted).await
        })
    }
    async fn step(
        &mut self,
        frame: &Arc<Frame>,
        before: Bag,
        step: &Step,
        needed: &Slots,
    ) -> io::Result<Bag> {
        match step {
            Step::Links(links) => Box::pin(self.links(frame, before, links, needed)).await,
            Step::Join(pattern) => {
                let wanted = needed | &before.slots();
                let mut found = self.pattern(frame, pattern, wanted).await?;
                if before.is_one() && !found.is_open(&before.certain) {
                    found.certain.extend(&before.certain);
                    return Ok(found);
                }
                self.join(frame, &before, &found, needed).inner().await
            }
            Step::Optional(group, filters) => {
                let mut read = needed.clone();
                for filter in filters {
                    read.append(&mut filter.mentioned());
                }
                let wanted = &read | &before.slots();
                let found = self.group(frame, group, wanted).await?;
                // The other rows do not have these values, unless they had them before.
                let new: Slots = &(&read & &found.certain) - &before.certain;
                let found = frame.provide(&self.env, found, &new).await?;
                let before = self.beside(frame, before, &found).await?;
                let optional = Box::pin(self.optional(frame, before, found, filters, needed));
                optional.await
            }
            Step::Minus(group) => {
                let found = self.group(frame, group, before.slots()).await?;
                let before = self.beside(frame, before, &found).await?;
                self.minus(frame, &before, &found, needed).await
            }
            Step::Bind(value, slot) => {
                Box::pin(self.bind(frame, before, value, *slot, needed)).await
            }
        }
    }
    /// Solutions that are compared with others, which can differ from start to start.
    async fn beside(&self, frame: &Frame, before: Bag, found: &Bag) -> io::Result<Bag> {
        match found.has(Slot::Start) {
            true => frame.per_start(&self.env, before).await,
            false => Ok(before),
        }
    }
    pub fn join<'j>(
        &'j self,
        frame: &'j Frame,
        left: &'j Bag,
        right: &'j Bag,
        wanted: &'j Slots,
    ) -> Join<'j> {
        Join {
            env: &self.env,
            left,
            right,
            given: &frame.given,
            on: &[],
            wanted,
            first: &[],
        }
    }
    async fn pattern(
        &self,
        frame: &Arc<Frame>,
        pattern: &Pattern,
        wanted: Slots,
    ) -> io::Result<Bag> {
        match pattern {
            Pattern::Group(group) => self.group(frame, group, wanted).await,
            Pattern::OfInput(group) => {
                let mut inner = self.fork();
                let input = inner.input.clone();
                inner.runs = input.ok_or_else(|| io::Error::other("nobody kept the input"))?;
                inner.group(frame, group, wanted).await
            }
            Pattern::Union(parts) => {
                let mut found = Vec::with_capacity(parts.len());
                for part in parts {
                    found.push(self.group(frame, part, wanted.clone()).await?);
                }
                self.union(frame, found, &wanted).await
            }
            Pattern::Table(table) => self.table(frame, table).await,
            Pattern::Select(select) => {
                let mut inner = self.fork();
                Box::pin(inner.select(frame, select, &wanted, false)).await
            }
        }
    }
    /// All solutions of some patterns.
    async fn union(&self, frame: &Frame, parts: Vec<Bag>, wanted: &Slots) -> io::Result<Bag> {
        let certain = parts.iter().map(|part| part.certain.clone());
        let certain = certain.reduce(|all, part| &all & &part).unwrap_or_default();
        let is_somewhere = |slot: &Slot| parts.iter().any(|part| part.certain.contains(slot));
        // A value from outside that only some parts have needs a column.
        let mixed: Slots = wanted
            .iter()
            .copied()
            .filter(|slot| frame.given.contains(slot))
            .filter(|slot| !certain.contains(slot) && is_somewhere(slot))
            .collect();
        // bounded: by the text of one query.
        let mut provided = Vec::with_capacity(parts.len());
        for part in parts {
            provided.push(frame.provide(&self.env, part, &mixed).await?);
        }
        if provided.iter().any(|part| part.has(Slot::Start)) {
            for part in &mut provided {
                *part = frame.per_start(&self.env, part.clone()).await?;
            }
        }
        Bag::stacked(&self.env, &provided).await
    }
    /// The solutions of `VALUES`.
    pub async fn table(&self, frame: &Frame, table: &Table) -> io::Result<Bag> {
        let value = |term: &Option<_>| term.map_or(0, |super::plan::Constant(at)| self.terms[at]);
        let fits = |row: &&Vec<Option<_>>| {
            let mut values = row.iter().zip(&table.columns);
            values.all(|(term, slot)| match frame.fixed.get(slot) {
                Some(fixed) => term.is_none() || value(term) == *fixed,
                None => true,
            })
        };
        let mut session = RowSession::new(&self.env, table.columns.len());
        for row in table.rows.iter().filter(fits) {
            session.push(row.iter().map(value));
        }
        let mut found = Bag::finish(session, table.columns.clone()).await?;
        found.certain = Slots::new();
        for (place, slot) in table.columns.iter().enumerate() {
            if table.rows.iter().all(|row| row[place].is_some()) {
                found.certain.insert(*slot);
            }
        }
        let columns = table.columns.iter().copied();
        let on: Vec<_> = columns.filter(|slot| frame.varies(*slot)).collect();
        if !on.is_empty() {
            let values = on.iter().copied().collect();
            found = frame.join_starts(&self.env, &found, &values, &on).await?;
        }
        Ok(found)
    }
    pub fn lexicon(&self) -> &Lexicon {
        self.calculator.lexicon()
    }
}
