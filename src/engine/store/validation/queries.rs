//! Constraints that are SPARQL queries. Each runs once for all nodes that it is asked about.
use super::{
    Output,
    answers::{Answer, Answers},
    failure::Cause,
    only_true::{OnlyTrue, PlannedList},
    output::{Applied, Asked, QueriedRow, Rows},
    pass::Pass,
    places::Places,
    prepared::Prepared,
    shape_use::ShapeUse,
};
use crate::{
    engine::{
        id::{Id, TermClass},
        store::{
            Env,
            solutions::{SolutionReader, Solutions, Starts, Statements},
            tasks::Tasks,
        },
    },
    shacl::{QueryConstraint, QueryKind, Shape, vocabulary as v},
    sparql_syntax::Variable,
};
use rdf_structural_model::{Literal, Term};
use sort_governor::ColumnCursor;
use std::{io, sync::Arc};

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
    pub shape: usize,
    place: usize,
    pub constraint: QueryConstraint,
    prepared: Prepared,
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
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        self.prepared.terms()
    }
    /// Those of a shape at its place among others.
    pub fn of(shape: &Shape, place: usize) -> impl Iterator<Item = io::Result<Self>> {
        let first = shape.constraints().len();
        let queries = shape.queries().iter().enumerate();
        queries.map(move |(index, constraint)| {
            let prepared = Prepared::new(constraint)?;
            let column = |name: &str| prepared.column(name);
            let source = |variable: &Variable| {
                let mut constants = constraint.prebound.constants.iter();
                let constant = constants.find(|(name, _)| name == variable);
                let source = match (constant, variable.name()) {
                    (Some((_, value)), _) => Source::Constant(value.clone()),
                    (None, "this") => Source::Focus,
                    (None, "value") if constraint.body.kind() != QueryKind::Solutions => {
                        Source::Value
                    }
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
    /// The nodes that a query starts with: the focus node, and the value node if it has one.
    /// `None` if nobody asks.
    async fn starts(
        &self,
        query: &PlannedQuery,
        statements: &Statements,
    ) -> io::Result<Option<Starts>> {
        let columns = match query.constraint.body.kind() {
            QueryKind::Solutions => 1,
            QueryKind::Values | QueryKind::Expression | QueryKind::NodeShapes => 2,
        };
        let mut starts = statements.starts(columns);
        let mut is_empty = true;
        let mut rows = self.cursor(query);
        while let Some(rows) = rows.next().await? {
            for [_, _, focus, value, _] in rows {
                is_empty = false;
                let ids = [*focus, *value].map(Id::from_number);
                starts.push(&ids[..columns]).await?;
            }
        }
        Ok((!is_empty).then_some(starts))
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
        if let Prepared::NodeShapes(nodes) = &query.prepared {
            let mut answers = Answers::new(&self, statements, query);
            self.other_shapes(query, nodes, question.cursor(query), &mut answers)
                .await?;
            let found = answers.finish().await?;
            return self.report_answers(query, question.shape, &found).await;
        }
        let Some(starts) = question.starts(query, statements).await? else {
            return Ok(());
        };
        let places = Places::new(question.cursor(query));
        let mut answers = Answers::new(&self, statements, query);
        match (&query.prepared, query.constraint.body.kind()) {
            (Prepared::Query(prepared), QueryKind::Solutions) => {
                let found = Solutions::of(prepared, statements, starts).await?;
                self.solutions(query, found.read(), places, &mut answers)
                    .await?;
            }
            (Prepared::Query(prepared), _) => {
                let found = Solutions::answered(prepared, statements, starts).await?;
                Self::others(Yes::Answers(Box::new(found.read())), places, &mut answers).await?;
            }
            (Prepared::NodeShapes(_), _) => unreachable!("they are done"),
            (Prepared::Expression(list), _) => {
                let yes = self.only_true(list, query, &question, statements).await?;
                Self::others(Yes::Lists(Box::new(yes)), places, &mut answers).await?;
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
        mut places: Places<5>,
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
                    let cause = Cause::Constraint(query.place);
                    return Err(self.failure(query.shape, cause, focus).await);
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
    /// Run the queries of an expression, and find the values for which it gives one `true`.
    async fn only_true(
        &self,
        list: &PlannedList,
        query: &PlannedQuery,
        question: &Question,
        statements: &Statements,
    ) -> io::Result<OnlyTrue<'_>> {
        for failure in &list.failures {
            let Some(starts) = question.starts(query, statements).await? else {
                break;
            };
            if let Some(place) = failure.first(statements, starts).await? {
                let row = Places::new(question.cursor(query)).at(place).await?;
                let row = row.ok_or_else(|| io::Error::other("a failure belongs to no node"))?;
                let cause = failure.cause(v::EXPRESSION);
                return Err(self.failure(query.shape, cause, row[2]).await);
            }
        }
        let mut found = list.session(&self.env);
        for (part, prepared) in &list.parts {
            let Some(starts) = question.starts(query, statements).await? else {
                break;
            };
            let results = Solutions::of(prepared, statements, starts).await?;
            let mut results = results.read();
            while let Some(rows) = results.next().await? {
                // No term has the number 0.
                let rows = rows.filter(|row| row[1] != 0);
                // bounded: one block of rows.
                let rows: Vec<_> = rows.map(|row| [row[0], *part, row[1]]).collect();
                found.extend(&rows).await?;
            }
        }
        let found = found.finish().await?;
        Ok(OnlyTrue::new(&found, &self.plan.truth))
    }
    /// Each value for which the query does not say yes is a result.
    async fn others(
        mut yes: Yes<'_>,
        mut places: Places<5>,
        answers: &mut Answers<'_>,
    ) -> io::Result<()> {
        let mut place = 0;
        loop {
            let block = yes.next().await?;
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
/// The places of the nodes for which the answer is yes. They only go up.
enum Yes<'p> {
    Answers(Box<SolutionReader>),
    Lists(Box<OnlyTrue<'p>>),
}
impl Yes<'_> {
    // bounded: one block of rows, copied since others are read in between.
    async fn next(&mut self) -> io::Result<Option<Vec<u64>>> {
        match self {
            Self::Answers(rows) => {
                let rows = rows.next().await?;
                Ok(rows.map(|rows| rows.map(|row| row[0]).collect()))
            }
            Self::Lists(rows) => rows.next().await,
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
