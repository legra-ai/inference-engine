//! `FILTER` and `SET`, for some matches at a time.
use super::{
    super::{
        Env, batch::Batch, equality::Standing, graph::Graph, lexicon::Lexicon, relation::View,
        service::Handle, term::EncodedTerm, texts::TextReader,
    },
    table::Table,
    worker::Worker,
};
use crate::{
    engine::{id::Id, rdf::BlankLabels},
    expressions::{Evaluator, Expression, Scope},
    reasoning::program::{Calculation, Rule, Slot},
    shacl::Borrowed as _,
};
use rdf_structural_model::Term;
use std::{collections::HashMap, io, sync::Arc};

/// What every worker needs to calculate.
#[derive(Clone)]
pub(in crate::engine::store) struct Calculating {
    handle: Handle,
    standing: Standing,
    scope: Arc<Scope>,
}
impl Calculating {
    pub fn env(&self) -> &Arc<Env> {
        &self.handle.0.env
    }
}
impl Graph {
    /// `None` if the rules have nothing to calculate.
    pub(in crate::engine::store) async fn calculating(
        &mut self,
        rules: &[Rule<Id>],
        view: &View,
    ) -> io::Result<Option<Calculating>> {
        let calculates = |rule: &Rule<Id>| !rule.calculations.is_empty() || rule.grouping.is_some();
        if !rules.iter().any(calculates) {
            return Ok(None);
        }
        self.calculating_always(view).await.map(Some)
    }
    pub(in crate::engine::store) async fn calculating_always(
        &mut self,
        view: &View,
    ) -> io::Result<Calculating> {
        let graph = match self.name.name() {
            Some(name) => TextReader::new(self.handle.0.lexicon.texts())
                .get(name)
                .await?
                .to_owned(),
            None => String::new(),
        };
        let origin = &self.handle.0.origin;
        let (run, now) = (origin.number, origin.now.clone());
        Ok(Calculating {
            scope: Arc::new(Scope { graph, run, now }),
            handle: self.handle.clone(),
            standing: self.standing(view).await?,
        })
    }
}

/// Calculates for one worker.
pub(in crate::engine::store) struct Calculator {
    shared: Calculating,
    evaluator: Evaluator,
    reader: TextReader,
}
/// The terms of some matches.
// bounded: as many terms as the budget has room for, and those that are calculated from them.
pub(super) type Terms = HashMap<Id, Term>;

/// What an expression gives for one match.
#[derive(Clone, Copy)]
enum Outcome<T> {
    Value(T),
    /// The match goes, because of an error in the expression.
    Nothing,
    /// The store has no room for the value, such as for a very long text. This ends the run if
    /// the match is complete. Before that, a pattern or a filter can still drop the match.
    Refused,
}
impl<T> Outcome<T> {
    /// A failure of the store that is about this value only.
    fn of(stored: io::Result<T>, can_wait: bool) -> io::Result<Self> {
        match stored {
            Ok(value) => Ok(Self::Value(value)),
            Err(_) if can_wait => Ok(Self::Refused),
            Err(error) => Err(error),
        }
    }
}

impl Expression<Slot<Id>> {
    /// Each variable once.
    fn variables(&self) -> Vec<usize> {
        // bounded: the variables of one finite rule.
        let mut variables = Vec::new();
        self.visit(&mut |slot| {
            if let Slot::Variable(variable) = slot
                && !variables.contains(variable)
            {
                variables.push(*variable);
            }
        });
        variables
    }
}
impl Calculator {
    pub fn new(shared: &Calculating) -> Self {
        Self {
            evaluator: Evaluator::within(Scope::clone(&shared.scope)),
            reader: TextReader::new(shared.handle.0.lexicon.texts()),
            shared: shared.clone(),
        }
    }
    /// Another one for the same graph.
    pub fn fork(&self) -> Self {
        Self::new(&self.shared)
    }
    /// The matches that are left, with their calculated values. Those with a value that is
    /// refused go to `later`, if that is given.
    async fn apply(
        &mut self,
        steps: &[Calculation<Id>],
        matches: &Table,
        mut later: Option<&mut Table>,
    ) -> io::Result<Table> {
        // bounded: the operands of one finite rule.
        let mut operands = Vec::new();
        for calculation in steps {
            calculation
                .expression()
                .visit(&mut |slot| operands.push(*slot));
        }
        let texts = self.shared.handle.0.env.budget.texts();
        let size = (texts / operands.len().max(1)).max(1);
        let mut left = Table::new(matches.width());
        let mut group = Table::new(matches.width());
        for (row, place) in matches.rows().zip(1..) {
            group.push(row);
            if group.len() == size || place == matches.len() {
                let later = later.as_deref_mut();
                let calculated = self.group(steps, &operands, &group, later).await?;
                for row in calculated.rows() {
                    left.push(row);
                }
                group.clear();
            }
        }
        Ok(left)
    }
    async fn group(
        &mut self,
        steps: &[Calculation<Id>],
        operands: &[Slot<Id>],
        matches: &Table,
        mut later: Option<&mut Table>,
    ) -> io::Result<Table> {
        // Variables that are not set yet have the smallest identifier, which is no term.
        let mut wanted: Vec<_> = operands
            .iter()
            .flat_map(|slot| matches.rows().map(|row| slot.value(row)))
            .filter(|term| *term != Id::MIN)
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let mut terms = Terms::with_capacity(wanted.len());
        self.read(wanted, &mut terms).await?;
        let mut matches = matches.clone();
        for calculation in steps {
            matches = match calculation {
                Calculation::Keep(condition) => self.kept(condition, &matches, &terms),
                Calculation::Set(variable, value) => {
                    let can_wait = later.is_some();
                    let values = self.values(value, &matches, &mut terms, can_wait).await?;
                    let mut left = Table::new(matches.width());
                    for (row, value) in matches.rows().zip(values) {
                        match (value, later.as_deref_mut()) {
                            (Outcome::Value(value), _) => left.push(row)[*variable] = value,
                            (Outcome::Refused, Some(later)) => {
                                later.push(row);
                            }
                            _ => {}
                        }
                    }
                    left
                }
                Calculation::Meet(known, value) => {
                    let values = self.values(value, &matches, &mut terms, false).await?;
                    let mut left = Table::new(matches.width());
                    for (row, value) in matches.rows().zip(values) {
                        if matches!(value, Outcome::Value(value) if value == known.value(row)) {
                            left.push(row);
                        }
                    }
                    left
                }
            };
        }
        Ok(matches)
    }
    pub fn lexicon(&self) -> &Lexicon {
        &self.shared.handle.0.lexicon
    }
    pub const fn evaluator(&mut self) -> &mut Evaluator {
        &mut self.evaluator
    }
    /// What some triple terms consist of, in the terms that the graph has for that.
    pub async fn parts_of(&self, terms: &[Id]) -> io::Result<Vec<[Id; 3]>> {
        let mut parts = self.lexicon().components_of(terms).await?;
        self.shared
            .standing
            .replace(parts.as_flattened_mut())
            .await?;
        Ok(parts)
    }
    /// Some terms, each given once.
    pub async fn terms(&mut self, wanted: Vec<Id>) -> io::Result<Terms> {
        let mut terms = Terms::with_capacity(wanted.len());
        self.read(wanted, &mut terms).await?;
        Ok(terms)
    }
    /// The identifiers of terms: those that the graph has for them.
    pub async fn enter(&self, terms: impl Iterator<Item = &Term>) -> io::Result<Vec<Id>> {
        self.entered(terms, false).await
    }
    /// The same for calculated terms, which the graph gets.
    pub async fn enter_calculated(
        &self,
        terms: impl Iterator<Item = &Term>,
    ) -> io::Result<Vec<Id>> {
        self.entered(terms, true).await
    }
    async fn entered(
        &self,
        terms: impl Iterator<Item = &Term>,
        are_calculated: bool,
    ) -> io::Result<Vec<Id>> {
        let lexicon = &self.shared.handle.0.lexicon;
        let mut batch: Batch = lexicon.batch();
        // bounded: the given terms.
        let mut places = Vec::new();
        for term in terms {
            let term = EncodedTerm::new(&term.borrowed(), BlankLabels::Kept, lexicon.limits())?;
            places.push(batch.encoded(&term)?);
        }
        let mut found = lexicon.resolve(&[batch.seal()]).await?.remove(0);
        let standing = &self.shared.standing;
        match are_calculated {
            true => standing.replace_calculated(&mut found).await?,
            false => standing.replace(&mut found).await?,
        }
        let places = places.into_iter();
        Ok(places.map(|place| found[place as usize]).collect())
    }
    async fn read(&mut self, wanted: Vec<Id>, terms: &mut Terms) -> io::Result<()> {
        self.reader.fetch(wanted.iter().copied()).await?;
        for id in wanted {
            let text = self.reader.get(id).await?;
            terms.insert(id, self.shared.handle.syntax().owned(text)?);
        }
        Ok(())
    }
    /// The matches for which a condition is true.
    fn kept(&mut self, condition: &Expression<Slot<Id>>, matches: &Table, terms: &Terms) -> Table {
        let variables = condition.variables();
        // Many matches differ in other variables only.
        // bounded: one for each of the given matches.
        let mut known: HashMap<Vec<Id>, bool> = HashMap::new();
        let mut left = Table::new(matches.width());
        for row in matches.rows() {
            let values = variables.iter().map(|variable| row[*variable]).collect();
            let is_true = *known.entry(values).or_insert_with(|| {
                let truth = self
                    .evaluator
                    .truth(condition, &|slot: &Slot<Id>| Some(&terms[&slot.value(row)]));
                truth == Some(true)
            });
            if is_true {
                left.push(row);
            }
        }
        left
    }
    /// The value of an expression for each match, if it has one. Without `can_wait`, a value
    /// that is refused ends the run.
    async fn values(
        &mut self,
        expression: &Expression<Slot<Id>>,
        matches: &Table,
        terms: &mut Terms,
        can_wait: bool,
    ) -> io::Result<Vec<Outcome<Id>>> {
        let variables = expression.variables();
        // bounded: one for each of the given matches.
        let mut known: HashMap<Vec<Id>, Outcome<u32>> = HashMap::new();
        let mut places = Vec::with_capacity(matches.len());
        let lexicon = &self.shared.handle.0.lexicon;
        let mut batch: Batch = lexicon.batch();
        for row in matches.rows() {
            let values: Vec<_> = variables.iter().map(|variable| row[*variable]).collect();
            if let Some(place) = known.get(&values) {
                places.push(*place);
                continue;
            }
            let value = self.evaluator.value(expression, &|slot: &Slot<Id>| {
                Some(&terms[&slot.value(row)])
            });
            let place = match value {
                Some(value) => {
                    let limits = lexicon.limits();
                    let term = EncodedTerm::new(&value.borrowed(), BlankLabels::Kept, limits);
                    Outcome::of(term.and_then(|term| batch.encoded(&term)), can_wait)?
                }
                None => Outcome::Nothing,
            };
            known.insert(values, place);
            places.push(place);
        }
        let mut found = lexicon.resolve(&[batch.seal()]).await?.remove(0);
        self.shared.standing.replace_calculated(&mut found).await?;
        let mut new = found.clone();
        new.sort_unstable();
        new.dedup();
        new.retain(|term| !terms.contains_key(term));
        self.reader.fetch(new.iter().copied()).await?;
        for id in new {
            let text = self.reader.get(id).await?;
            let term = self.shared.handle.syntax().owned(text);
            if let Outcome::Value(term) = Outcome::of(term, can_wait)? {
                terms.insert(id, term);
            }
        }
        let outcomes = places.into_iter().map(|place| match place {
            // Without its term, nothing can read it.
            Outcome::Value(place) => match found[place as usize] {
                id if terms.contains_key(&id) => Outcome::Value(id),
                _ => Outcome::Refused,
            },
            Outcome::Nothing => Outcome::Nothing,
            Outcome::Refused => Outcome::Refused,
        });
        Ok(outcomes.collect())
    }
}
impl Worker {
    /// Take some steps for each of the matches. Those without a value go. Those with a value
    /// that the store refuses go to `later`, or end the run if there is none.
    pub(super) async fn calculate(
        &mut self,
        steps: &[Calculation<Id>],
        matches: &mut Table,
        later: Option<&mut Table>,
    ) -> io::Result<()> {
        if steps.is_empty() || matches.len() == 0 {
            return Ok(());
        }
        let calculator = self.calculator.as_mut();
        let calculator = calculator.ok_or_else(|| {
            io::Error::other("a round with calculations has nothing to calculate with")
        })?;
        // Each of them takes far longer than a row that is only read.
        const COST: usize = 16;
        let cost = COST * steps.len() * matches.len();
        self.pace.passed(cost as u64).await?;
        *matches = calculator.apply(steps, matches, later).await?;
        Ok(())
    }
}
