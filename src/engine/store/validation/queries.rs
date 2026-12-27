//! Constraints that are SPARQL queries. Each runs once for all nodes that it is asked about.
use super::{
    Output,
    answers::{Answer, Answers},
    output::{Applied, Asked, QueriedRow, Rows},
    pass::Pass,
    plan::ShapeUse,
};
use crate::{
    engine::{
        id::{Id, TermClass},
        store::{
            Env,
            solutions::{PreparedQuery, SolutionReader, Solutions},
            tasks::Tasks,
            texts::TextReader,
        },
    },
    shacl::{QueryConstraint, QueryKind, Shape, ShapeError, Shapes},
    sparql_syntax::Variable,
};
use rdf_structural_model::{Literal, Term};
use sort_governor::ColumnCursor;
use std::{error::Error, fmt, io, sync::Arc};

/// A query says that the constraint has no result, neither a good nor a bad one.
#[derive(Debug)]
pub(super) struct QueryFailure {
    shape: usize,
    /// The place of the constraint.
    place: usize,
    /// In N-Triples syntax.
    focus: String,
}
impl QueryFailure {
    pub fn error(self, shapes: &Shapes) -> ShapeError {
        ShapeError::of_query(shapes, self.shape, self.place, self.focus)
    }
}
impl fmt::Display for QueryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the query of a SPARQL constraint fails for {}",
            self.focus
        )
    }
}
impl Error for QueryFailure {}

/// Where a variable of a message has its value.
#[derive(Clone, Debug)]
pub(super) enum Source {
    /// A column of the solutions.
    Column(usize),
    Focus,
    Value,
    /// The value that the shape has for a parameter.
    Constant(Term),
}
/// A constraint that is ready to run.
#[derive(Debug)]
pub(super) struct PlannedQuery {
    shape: usize,
    place: usize,
    pub constraint: QueryConstraint,
    prepared: PreparedQuery,
    /// Whether the shape is about the values of a path.
    has_path: bool,
    /// The columns of the solutions with a meaning. The first one has the place of the start.
    value: Option<usize>,
    path: Option<usize>,
    message: Option<usize>,
    failure: Option<usize>,
    /// For the variables of the messages.
    // bounded: written out in the shapes graph.
    pub sources: Vec<(Variable, Source)>,
}
impl PlannedQuery {
    /// The terms that its patterns name.
    pub fn terms(&self) -> &[Term] {
        self.prepared.terms()
    }
    /// Those of a shape at its place among others.
    pub fn of(shape: &Shape, place: usize) -> impl Iterator<Item = io::Result<Self>> {
        let first = shape.constraints().len();
        let queries = shape.queries().iter().enumerate();
        queries.map(move |(index, constraint)| {
            let prepared = PreparedQuery::new(&constraint.query, &constraint.prebound);
            let prepared = prepared.map_err(io::Error::other)?;
            let column = |name: &str| {
                let mut variables = prepared.variables();
                let place = variables.position(|variable| variable.name() == name)?;
                Some(place + 1)
            };
            let source = |variable: &Variable| {
                let mut constants = constraint.prebound.constants.iter();
                let constant = constants.find(|(name, _)| name == variable);
                let source = match (constant, variable.name()) {
                    (Some((_, value)), _) => Source::Constant(value.clone()),
                    (None, "this") => Source::Focus,
                    (None, "value") if constraint.kind == QueryKind::Values => Source::Value,
                    (None, name) => Source::Column(column(name)?),
                };
                Some((variable.clone(), source))
            };
            let messages = constraint.messages.iter();
            let variables = messages.flat_map(|message| message.variables());
            Ok(Self {
                shape: place,
                place: first + index,
                has_path: shape.path().is_some(),
                value: column("value"),
                path: column("path"),
                message: column("message"),
                failure: column("failure"),
                sources: variables.filter_map(source).collect(),
                constraint: constraint.clone(),
                prepared,
            })
        })
    }
}
/// The nodes that one use of a shape asks a query about.
struct Question {
    /// The place among the queries of the plan.
    query: usize,
    shape: ShapeUse,
    rows: Rows<5>,
}
impl Question {
    fn cursor(&self, query: &PlannedQuery) -> ColumnCursor<QueriedRow, 5, Env> {
        let (shape, place) = (self.shape.number(), query.place as u64);
        self.rows
            .range([shape, place, 0, 0, 0]..[shape, place + 1, 0, 0, 0])
    }
}
/// The rows of a question by their places, which only go up.
struct Places {
    rows: ColumnCursor<QueriedRow, 5, Env>,
    // bounded: one block of rows.
    block: Vec<QueriedRow>,
    /// The place of the first row of the block.
    first: u64,
}
impl Places {
    async fn at(&mut self, place: u64) -> io::Result<Option<QueriedRow>> {
        loop {
            if let Some(row) = self.block.get((place - self.first) as usize) {
                return Ok(Some(*row));
            }
            self.first += self.block.len() as u64;
            self.block.clear();
            match self.rows.next().await? {
                Some(rows) => self.block.extend(rows),
                None => return Ok(None),
            }
        }
    }
}
impl Pass {
    /// Run the queries for the nodes and values that shapes ask about.
    pub async fn answer_queries(self: &Arc<Self>) -> io::Result<()> {
        let rows = Output::take(&self.output.queried).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let uses = [ShapeUse::reporting, ShapeUse::deciding];
        let questions = self.plan.queries.iter().enumerate();
        let questions = questions.flat_map(|(place, query)| {
            uses.map(|of| Question {
                query: place,
                shape: of(query.shape),
                rows: rows.clone(),
            })
        });
        // bounded: by the constraints of the shapes.
        let questions = questions.collect::<Vec<_>>().into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), questions, |question| {
            self.clone().answer_query(question)
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn answer_query(self: Arc<Self>, question: Question) -> io::Result<()> {
        let query = &self.plan.queries[question.query];
        let statements = self.statements.as_ref();
        let statements = statements.ok_or_else(|| io::Error::other("no query was expected"))?;
        let columns = match query.constraint.kind {
            QueryKind::Solutions => 1,
            QueryKind::Values => 2,
        };
        let mut starts = statements.starts(columns);
        let mut is_empty = true;
        let mut rows = question.cursor(query);
        while let Some(rows) = rows.next().await? {
            for [_, _, focus, value, _] in rows {
                is_empty = false;
                let ids = [*focus, *value].map(Id::from_number);
                starts.push(&ids[..columns]).await?;
            }
        }
        if is_empty {
            return Ok(());
        }
        let places = Places {
            rows: question.cursor(query),
            block: Vec::new(),
            first: 0,
        };
        let mut answers = Answers::new(&self, statements, query);
        match query.constraint.kind {
            QueryKind::Solutions => {
                let found = Solutions::of(&query.prepared, statements, starts).await?;
                self.solutions(query, found.read(), places, &mut answers)
                    .await?;
            }
            QueryKind::Values => {
                let found = Solutions::answered(&query.prepared, statements, starts).await?;
                Self::others(found.read(), places, &mut answers).await?;
            }
        }
        let found = answers.finish().await?;
        self.report_answers(query, question.shape, &found).await
    }
    /// Each solution is a result.
    async fn solutions(
        &self,
        query: &PlannedQuery,
        mut solutions: SolutionReader,
        mut places: Places,
        answers: &mut Answers<'_>,
    ) -> io::Result<()> {
        let truths = answers.truths().await?;
        let is_iri = |id: &u64| {
            let class = Id::from_number(*id).class();
            matches!(class, TermClass::Iri | TermClass::ContainerIri)
        };
        while let Some(rows) = solutions.next().await? {
            // bounded: one block of rows, copied since others are read in between.
            let rows: Vec<Vec<u64>> = rows.map(<[u64]>::to_vec).collect();
            for row in rows {
                let Some([_, _, focus, _, times]) = places.at(row[0]).await? else {
                    return Err(io::Error::other("a solution belongs to no node"));
                };
                // No term has the number 0.
                let term = |column: Option<usize>| column.map(|c| row[c]).filter(|id| *id != 0);
                if term(query.failure).is_some_and(|id| truths.contains(&id)) {
                    let mut reader = TextReader::new(&self.texts);
                    return Err(io::Error::other(QueryFailure {
                        shape: query.shape,
                        place: query.place,
                        focus: reader.get(Id::from_number(focus)).await?.to_owned(),
                    }));
                }
                let itself = if query.has_path { 0 } else { focus };
                let is_literal = |id: &u64| Id::from_number(*id).class().is_literal();
                let answer = Answer {
                    focus,
                    property: term(query.path).filter(is_iri).unwrap_or(0),
                    value: term(query.value).unwrap_or(itself),
                    message: term(query.message).filter(is_literal).unwrap_or(0),
                    times,
                };
                answers.add(answer, &row).await?;
            }
        }
        Ok(())
    }
    /// Each value for which the query does not say yes is a result.
    async fn others(
        mut yes: SolutionReader,
        mut places: Places,
        answers: &mut Answers<'_>,
    ) -> io::Result<()> {
        let mut place = 0;
        loop {
            let block = yes.next().await?;
            // bounded: one block of rows, copied since others are read in between.
            let block: Option<Vec<u64>> = block.map(|rows| rows.map(|row| row[0]).collect());
            let is_end = block.is_none();
            // After the last yes, all others are a no.
            for until in block.unwrap_or_else(|| vec![u64::MAX]) {
                while place < until {
                    let Some([_, _, focus, value, times]) = places.at(place).await? else {
                        return Ok(());
                    };
                    place += 1;
                    let answer = Answer {
                        focus,
                        property: 0,
                        value,
                        message: 0,
                        times,
                    };
                    answers.add(answer, &[]).await?;
                }
                place = until.saturating_add(1);
            }
            if is_end {
                return Ok(());
            }
        }
    }
    /// Equal answers are one result that is there several times.
    async fn report_answers(
        &self,
        query: &PlannedQuery,
        shape: ShapeUse,
        answers: &Rows<5>,
    ) -> io::Result<()> {
        let mut found = self.found();
        let mut last: Option<([u64; 4], u64)> = None;
        let mut rows = answers.cursor();
        loop {
            let block = rows.next().await?;
            let is_end = block.is_none();
            for [focus, property, value, message, times] in block.into_iter().flatten() {
                let next = [*focus, *property, *value, *message];
                match &mut last {
                    Some((known, count)) if *known == next => *count = count.saturating_add(*times),
                    _ => {
                        if let Some(before) = last.replace((next, *times)) {
                            query.report(shape, before, &mut found);
                        }
                    }
                }
            }
            if is_end {
                if let Some(before) = last.take() {
                    query.report(shape, before, &mut found);
                }
                return found.finish(&self.output).await;
            }
            found.hand_over(&self.output).await?;
        }
    }
}
impl PlannedQuery {
    fn report(
        &self,
        shape: ShapeUse,
        ([focus, property, value, message], times): ([u64; 4], u64),
        found: &mut super::output::Found<'_>,
    ) {
        let asked = Asked {
            shape,
            place: self.place as u64,
            node: Applied { focus, times },
        };
        found.violated_with(asked, [property, value, message]);
    }
    /// The literals that say that a constraint failed.
    pub fn truths() -> [Term; 2] {
        ["true", "1"].map(|text| {
            let datatype = "http://www.w3.org/2001/XMLSchema#boolean".parse();
            let literal = Literal::typed(text, datatype.expect("it is an IRI"));
            Term::literal(literal.expect("it has no language"))
        })
    }
}
