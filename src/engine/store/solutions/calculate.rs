//! `FILTER` and `BIND`, for some solutions at a time.
use super::{
    bag::{Bag, Source},
    evaluation::Evaluation,
    frame::Frame,
    plan::{Calculation, Operand},
    rows::{Block, RowSession},
    slot::{Slot, Slots},
};
use crate::{
    engine::id::Id,
    expressions::{Evaluator, Expression},
};
use rdf_structural_model::Term;
use std::{borrow::Cow, collections::HashMap, io};

/// Where an operand is for the rows of one relation.
enum Read {
    Constant(usize),
    Column(usize),
    IsBound(usize),
    /// A variable that no row has.
    Nothing,
}
/// An expression over the columns of a relation.
struct Reader {
    expression: Expression<Read>,
    /// The columns whose terms it reads, and all that its value depends on.
    // bounded: by the text of the expression.
    texts: Vec<usize>,
    columns: Vec<usize>,
    /// `false`, `true`, and then the terms that the expression names.
    constants: Vec<Option<Term>>,
}
// bounded: as many terms as the budget has room for.
type Terms = HashMap<Id, Term>;

impl Reader {
    fn new(calculation: &Calculation, bag: &Bag) -> Self {
        let truths = [false, true].map(|truth| {
            let truth = Expression::<Read>::Truth(truth);
            let value = Evaluator::default().value(&truth, &|_| None);
            value.map(Cow::into_owned)
        });
        let mut constants = Vec::from(truths);
        let (mut texts, mut columns) = (Vec::new(), Vec::new());
        let expression = calculation.expression.map(&mut |operand| match operand {
            Operand::Constant(term) => {
                constants.push(Some(term.clone()));
                Read::Constant(constants.len() - 1)
            }
            Operand::Variable(slot) => bag.place(*slot).map_or(Read::Nothing, |place| {
                texts.push(place);
                columns.push(place);
                Read::Column(place)
            }),
            Operand::Bound(slot) => match bag.place(*slot) {
                Some(place) => {
                    columns.push(place);
                    Read::IsBound(place)
                }
                None => Read::Constant(usize::from(bag.certain.contains(slot))),
            },
        });
        for places in [&mut texts, &mut columns] {
            places.sort_unstable();
            places.dedup();
        }
        Self {
            expression,
            texts,
            columns,
            constants,
        }
    }
    fn operand<'r>(&'r self, read: &Read, row: &[u64], terms: &'r Terms) -> Option<&'r Term> {
        match read {
            Read::Constant(place) => self.constants[*place].as_ref(),
            Read::Column(place) => terms.get(&Id::from_number(row[*place])),
            Read::IsBound(place) => self.constants[usize::from(row[*place] != 0)].as_ref(),
            Read::Nothing => None,
        }
    }
    fn key(&self, row: &[u64]) -> Vec<u64> {
        self.columns.iter().map(|place| row[*place]).collect()
    }
}
impl Evaluation {
    /// The solutions for which all conditions are true.
    pub async fn keep(
        &mut self,
        frame: &Frame,
        bag: Bag,
        conditions: &[&Calculation],
        wanted: &Slots,
    ) -> io::Result<Bag> {
        // Those that ask about patterns are more work, so they come last.
        let asks = |condition: &&Calculation| !condition.exists.is_empty();
        let (last, first): (Vec<&Calculation>, Vec<_>) = conditions.iter().copied().partition(asks);
        let mut needed = wanted.clone();
        for condition in &last {
            needed.append(&mut condition.mentioned());
        }
        let mut bag = self.keep_all(frame, bag, &first, &needed, &[]).await?;
        if last.is_empty() {
            return Ok(bag);
        }
        for exists in last.iter().flat_map(|condition| &condition.exists) {
            bag = Box::pin(self.ask(frame, bag, exists)).await?;
        }
        self.keep_all(frame, bag, &last, wanted, &[]).await
    }
    /// `first` are the columns that the rows are then sorted by.
    pub async fn keep_all(
        &mut self,
        frame: &Frame,
        bag: Bag,
        conditions: &[&Calculation],
        wanted: &Slots,
        first: &[Slot],
    ) -> io::Result<Bag> {
        if conditions.is_empty() {
            return Ok(bag);
        }
        let own = bag.slots();
        let bag = self.with_values(frame, bag, conditions).await?;
        // bounded: by the text of one query, as the columns.
        let readers: Vec<_> = conditions.iter().map(|c| Reader::new(c, &bag)).collect();
        let is_wanted = |slot: Slot| slot.is_left(&own) || wanted.contains(&slot);
        let columns = Bag::arranged(bag.columns.iter().copied(), is_wanted, first);
        let sources = bag.sources(&columns);
        let mut session = RowSession::new(&self.env, columns.len());
        let size = self.together(&readers);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for part in block.parts(size) {
                let terms = self.terms(&readers, part).await?;
                // Many solutions differ in other variables only.
                // bounded: one for each of these solutions.
                let mut known: HashMap<Vec<u64>, bool> = HashMap::new();
                for row in part.rows() {
                    let key = readers.iter().flat_map(|reader| reader.key(row)).collect();
                    let is_true = *known.entry(key).or_insert_with(|| {
                        readers.iter().all(|reader| {
                            let operand = |read: &_| reader.operand(read, row, &terms);
                            let evaluator = self.calculator.evaluator();
                            evaluator.truth(&reader.expression, &operand) == Some(true)
                        })
                    });
                    if is_true {
                        session.push(sources.iter().map(|source| source.alone(row)));
                    }
                }
                session.settle().await?;
            }
        }
        let mut kept = Bag::finish(session, columns).await?;
        kept.certain.clone_from(&bag.certain);
        Ok(kept)
    }
    /// Give a variable the value of an expression, where it has one.
    pub async fn bind(
        &mut self,
        frame: &Frame,
        mut bag: Bag,
        value: &Calculation,
        slot: Slot,
        wanted: &Slots,
    ) -> io::Result<Bag> {
        if !wanted.contains(&slot) {
            return Ok(bag);
        }
        for exists in &value.exists {
            bag = Box::pin(self.ask(frame, bag, exists)).await?;
        }
        let own = bag.slots();
        let bag = self.with_values(frame, bag, &[value]).await?;
        let is_wanted = |slot: Slot| slot.is_left(&own) || wanted.contains(&slot);
        let all = bag.columns.iter().copied().chain([slot]);
        let columns = Bag::arranged(all, is_wanted, &[]);
        let mut sources = bag.sources(&columns);
        let own = columns.iter().position(|column| *column == slot);
        let mut session = RowSession::new(&self.env, columns.len());
        let mut certain = bag.certain.clone();
        if let Expression::Operand(Operand::Variable(same)) = &value.expression {
            if let (Some(own), Some(place)) = (own, bag.place(*same)) {
                sources[own] = Source::Left(place);
            }
            if certain.contains(same) {
                certain.insert(slot);
            }
            bag.copy_to(&mut session, &sources, |_| true).await?;
        } else {
            if let Some(own) = own {
                sources[own] = Source::Right(0);
            }
            let reader = [Reader::new(value, &bag)];
            let size = self.together(&reader);
            let mut rows = bag.rows.cursor();
            while let Some(block) = rows.next().await? {
                for part in block.parts(size) {
                    let values = self.values(&reader, part).await?;
                    for (row, value) in part.rows().zip(values) {
                        session.push(sources.iter().map(|source| source.of(row, &[value])));
                    }
                    session.settle().await?;
                }
            }
        }
        let mut bound = Bag::finish(session, columns).await?;
        bound.certain = certain;
        Ok(bound)
    }
    /// The value of an expression for each of some solutions, or 0.
    async fn values(&mut self, reader: &[Reader; 1], part: Block<'_>) -> io::Result<Vec<u64>> {
        let terms = self.terms(reader, part).await?;
        let [reader] = reader;
        // bounded: one for each of these solutions, as all here.
        let mut known: HashMap<Vec<u64>, Option<usize>> = HashMap::new();
        let mut values: Vec<Term> = Vec::new();
        let mut places = Vec::with_capacity(part.len());
        for row in part.rows() {
            places.push(*known.entry(reader.key(row)).or_insert_with(|| {
                let operand = |read: &_| reader.operand(read, row, &terms);
                let evaluator = self.calculator.evaluator();
                let value = evaluator.value(&reader.expression, &operand)?;
                values.push(value.into_owned());
                Some(values.len() - 1)
            }));
        }
        let ids = self.calculator.enter_calculated(values.iter()).await?;
        let places = places.into_iter();
        Ok(places
            .map(|place| place.map_or(0, |place| ids[place].number()))
            .collect())
    }
    /// How many solutions are calculated together.
    fn together(&self, readers: &[Reader]) -> usize {
        let texts: usize = readers.iter().map(|reader| reader.texts.len()).sum();
        (self.env.budget.texts() / texts.max(1)).max(1)
    }
    async fn terms(&mut self, readers: &[Reader], part: Block<'_>) -> io::Result<Terms> {
        // bounded: some for each of these solutions.
        let mut wanted = Vec::new();
        for place in readers.iter().flat_map(|reader| &reader.texts) {
            wanted.extend(part.column(*place).filter(|value| *value != 0));
        }
        wanted.sort_unstable();
        wanted.dedup();
        let wanted = wanted.into_iter().map(Id::from_number).collect();
        self.calculator.terms(wanted).await
    }
    /// Columns for the values from outside that some expressions read, and for what new terms
    /// belong to.
    async fn with_values(
        &self,
        frame: &Frame,
        mut bag: Bag,
        calculations: &[&Calculation],
    ) -> io::Result<Bag> {
        let mut read = Slots::new();
        for calculation in calculations {
            calculation.expression.visit(&mut |operand| {
                if let Operand::Variable(slot) = operand {
                    read.insert(*slot);
                }
            });
        }
        bag = frame.provide(&self.env, bag, &read).await?;
        for naming in calculations.iter().filter_map(|one| one.naming.as_ref()) {
            bag = Box::pin(self.with_naming(frame, bag, naming)).await?;
        }
        Ok(bag)
    }
}
