//! What queries found, with the messages of each result.
use super::{
    Output,
    output::Rows,
    pass::Pass,
    queries::{PlannedQuery, Source},
};
use crate::engine::{
    id::Id,
    store::{Env, solutions::Statements, texts::TextReader},
};
use rdf_structural_model::Term;
use sort_governor::ColumnSession;
use std::{collections::HashMap, io};

/// A result of a query. A number is 0 if there is no such term.
#[derive(Clone, Copy, Debug)]
pub(super) struct Answer {
    pub focus: u64,
    /// In place of the path of the shape.
    pub property: u64,
    pub value: u64,
    pub message: u64,
    /// How often the shape is applied to the focus node.
    pub times: u64,
}
/// Collects the results of one query.
pub(super) struct Answers<'p> {
    pass: &'p Pass,
    statements: &'p Statements,
    query: &'p PlannedQuery,
    /// Whether results need messages with their own values.
    is_filled: bool,
    session: ColumnSession<[u64; 5], 5, Env>,
    /// Those without a message, with the values for it.
    // bounded: `Output::TOGETHER`, as is the other one.
    waiting: Vec<(Answer, Vec<u64>)>,
    ready: Vec<[u64; 5]>,
    reader: TextReader,
}
impl<'p> Answers<'p> {
    pub fn new(pass: &'p Pass, statements: &'p Statements, query: &'p PlannedQuery) -> Self {
        Self {
            pass,
            statements,
            query,
            is_filled: query.constraint.has_values_in_messages(),
            session: pass.env.sort_all(),
            waiting: Vec::new(),
            ready: Vec::new(),
            reader: TextReader::new(&pass.texts),
        }
    }
    /// The identifiers of true.
    pub async fn truths(&self) -> io::Result<Vec<u64>> {
        let ids = self.statements.identifiers(&PlannedQuery::truths()).await?;
        Ok(ids.into_iter().map(Id::number).collect())
    }
    /// Add one with the solution that it comes from.
    pub async fn add(&mut self, answer: Answer, solution: &[u64]) -> io::Result<()> {
        if self.is_filled && answer.message == 0 {
            let values = self.query.sources.iter().map(|(_, source)| match source {
                Source::Column(column) => solution[*column],
                Source::Focus => answer.focus,
                Source::Value => answer.value,
                Source::Constant(_) => 0,
            });
            self.waiting.push((answer, values.collect()));
        } else {
            self.ready.push(answer.row());
        }
        if self.waiting.len() + self.ready.len() >= Output::TOGETHER {
            self.settle().await?;
        }
        Ok(())
    }
    async fn settle(&mut self) -> io::Result<()> {
        if !self.waiting.is_empty() {
            self.fill().await?;
        }
        self.session.extend(&self.ready).await?;
        self.ready.clear();
        Ok(())
    }
    /// Write the messages of those that wait for one.
    async fn fill(&mut self) -> io::Result<()> {
        let mut waiting = std::mem::take(&mut self.waiting);
        if let Some(spellings) = &self.pass.output.spellings {
            let values = waiting.iter_mut().flat_map(|(_, values)| values);
            spellings.replace(values).await?;
        }
        // bounded: the variables of the messages of `Output::TOGETHER` results.
        let mut ids: Vec<_> = waiting.iter().flat_map(|(_, values)| values).collect();
        ids.sort_unstable();
        ids.dedup();
        let ids = ids.into_iter().filter(|id| **id != 0);
        let ids: Vec<_> = ids.map(|id| Id::from_number(*id)).collect();
        self.reader.fetch(ids.iter().copied()).await?;
        let mut terms: HashMap<u64, Term> = HashMap::with_capacity(ids.len());
        for id in ids {
            let text = self.reader.get(id).await?;
            terms.insert(id.number(), self.pass.storage.syntax().owned(text)?);
        }
        let sources = &self.query.sources;
        let messages = waiting.iter().map(|(_, values)| {
            let filled = self.query.constraint.filled(|variable| {
                let place = sources.iter().position(|(name, _)| name == variable)?;
                match &sources[place].1 {
                    Source::Constant(value) => Some(value),
                    _ => terms.get(&values[place]),
                }
            });
            Term::literal(filled)
        });
        let messages: Vec<_> = messages.collect();
        let messages = self.statements.identifiers(&messages).await?;
        let filled = waiting.into_iter().zip(messages);
        let filled = filled.map(|((mut answer, _), message)| {
            answer.message = message.number();
            answer.row()
        });
        self.ready.extend(filled);
        Ok(())
    }
    /// All of them, sorted. Equal ones are there as often as they were added.
    pub async fn finish(mut self) -> io::Result<Rows<5>> {
        self.settle().await?;
        Ok(self.session.finish().await?)
    }
}
impl Answer {
    const fn row(self) -> [u64; 5] {
        let Self {
            focus,
            property,
            value,
            message,
            times,
        } = self;
        [focus, property, value, message, times]
    }
}
