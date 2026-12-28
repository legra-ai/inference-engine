use super::{
    super::{
        derive::{Calculating, Calculator},
        graph::Graph,
        relation::View,
        run::Run,
    },
    bag::{Bag, Source},
    evaluation::Evaluation,
    frame::{Frame, Given},
    plan::{Constant, Plan},
    rows::{RowCursor, RowSession, Rows},
    slot::{Slot, Slots},
    starts::Starts,
    unsupported::UnsupportedQuery,
};
use crate::{
    engine::{datatypes::Mentions, id::Id},
    shacl::Borrowed as _,
    sparql_syntax::{
        Variable,
        query::{Prebound, Query},
    },
};
use rdf_structural_model::Term;
use std::{collections::HashMap, io, ops::Range, sync::Arc};

/// A query that can be evaluated.
#[derive(Debug)]
pub(crate) struct PreparedQuery(pub(super) Plan);
impl PreparedQuery {
    /// Refuse what the evaluation does not have yet, before anything runs. `prebound` is what
    /// the query was read with.
    pub fn new(query: &Query, prebound: &Prebound) -> Result<Self, UnsupportedQuery> {
        Plan::of(query, prebound, None).map(Self)
    }
    /// The query of a rule with this number, which its new blank nodes belong to.
    pub fn of_rule(
        query: &Query,
        prebound: &Prebound,
        rule: usize,
    ) -> Result<Self, UnsupportedQuery> {
        Plan::of(query, prebound, Some(rule)).map(Self)
    }
    /// Whether it asks what the input alone has.
    pub const fn reads_input(&self) -> bool {
        self.0.reads_input
    }
    /// The terms that its patterns name.
    pub(in crate::engine::store) fn terms(&self) -> &[Term] {
        &self.0.terms
    }
    /// The datatypes that its terms mention, and that calculated values can have without that.
    pub fn mentions(&self) -> Mentions {
        let Self(plan) = self;
        let named = plan.terms.iter().map(|term| Mentions::of(&term.borrowed()));
        let calculated = plan.datatypes.iter().map(|name| Mentions::of_xsd(name));
        named
            .chain(calculated)
            .fold(Mentions::default(), Mentions::with)
    }
    /// The variables of the solutions, in the order of their columns. None for `ASK`.
    pub fn variables(&self) -> impl Iterator<Item = &Variable> {
        self.0
            .select
            .projection
            .iter()
            .map(|(variable, _)| variable)
    }
}

/// The statements that queries read: a graph as it was at one moment.
///
/// Where a run makes terms equal, a graph has one name for them. The terms of a query and those
/// from outside stand for that name, so `:a` finds the statements of `:b` after `:a owl:sameAs
/// :b`, and `5` those of `05`.
pub(crate) struct Statements {
    calculating: Calculating,
    // bounded: the runs of a view.
    runs: Vec<Arc<Run>>,
    /// Those of the input alone, if the rules of the run ask for them.
    // bounded: as the others.
    input: Option<Vec<Arc<Run>>>,
}
impl Statements {
    pub async fn of(graph: &mut Graph, view: &View) -> io::Result<Self> {
        Ok(Self {
            calculating: graph.calculating_always(view).await?,
            runs: view.runs(),
            input: view.input().map(View::runs),
        })
    }
    /// The identifiers of terms, such as the values of starts. No statement has to have them.
    pub async fn identifiers(&self, terms: &[Term]) -> io::Result<Vec<Id>> {
        Calculator::new(&self.calculating).enter(terms.iter()).await
    }
    pub fn starts(&self, columns: usize) -> Starts {
        Starts::new(self.calculating.env(), columns)
    }
}

/// The solutions of a query that ran once for each start (SHACL 1.2 SPARQL Extensions,
/// "Pre-binding of Variables in SPARQL Queries"). All starts are evaluated together.
///
/// The texts of the store have every term of them, also one that the query made, for as long as
/// the store lives. Such a term is in no statement, so no count or output of facts has it.
///
/// They are in the order of the starts, and within one start in that of `ORDER BY`. Where it
/// does not decide, and for `LIMIT` and `OFFSET` without it, the [order of all
/// terms](crate::expressions::TermOrder) does. SPARQL leaves this open, so other engines can
/// have others. Two runs over the same data have the same solutions there, except where they
/// depend on blank nodes that rules made, as these get other labels in each run.
pub(crate) struct Solutions {
    pub(super) rows: Rows,
    pub(super) columns: usize,
    /// The columns before that of the start, which nobody gets to see.
    pub(super) before: usize,
}
impl Solutions {
    /// The solutions of a `SELECT`.
    pub async fn of(
        query: &PreparedQuery,
        statements: &Statements,
        starts: Starts,
    ) -> io::Result<Self> {
        let PreparedQuery(plan) = query;
        let (mut evaluation, frame) = Evaluation::start(plan, statements, starts).await?;
        let projected = plan.select.projected();
        let found = evaluation
            .select(&frame, &plan.select, &projected, true)
            .await?;
        let env = &evaluation.env;
        let found = frame.provide(env, found, &projected).await?;
        let found = frame.per_start(env, found).await?;
        let before = found.has(Slot::Row).then_some(Slot::Row);
        let slots = before.into_iter().chain([Slot::Start]);
        let slots = slots.chain(plan.select.projection.iter().map(|(_, slot)| *slot));
        let sources: Vec<Source> = found.sources(&slots.collect::<Vec<_>>());
        let mut session = RowSession::new(env, sources.len());
        found.copy_to(&mut session, &sources, |_| true).await?;
        Ok(Self {
            rows: session.finish().await?,
            columns: sources.len(),
            before: usize::from(before.is_some()),
        })
    }
    /// The places of the starts for which an `ASK` is true, once each. A row has nothing else.
    pub async fn answered(
        query: &PreparedQuery,
        statements: &Statements,
        starts: Starts,
    ) -> io::Result<Self> {
        let PreparedQuery(plan) = query;
        let (mut evaluation, frame) = Evaluation::start(plan, statements, starts).await?;
        let found = evaluation
            .select(&frame, &plan.select, &Slots::new(), false)
            .await?;
        let Bag { rows, .. } = evaluation.answers(&frame, &found).await?;
        Ok(Self {
            rows,
            columns: 1,
            before: 0,
        })
    }
    #[cfg(test)]
    pub fn count(&self) -> u64 {
        self.rows.count()
    }
    /// The rows in the order of the starts.
    pub fn read(&self) -> SolutionReader {
        SolutionReader {
            rows: self.rows.cursor(),
            columns: self.before..self.columns,
        }
    }
}
/// Reads solutions in blocks. A row has the place of the start, and then an identifier for each
/// variable, or 0 for one without a value.
pub(crate) struct SolutionReader {
    rows: RowCursor,
    columns: Range<usize>,
}
impl SolutionReader {
    /// The next rows. `None` at the end.
    pub async fn next(&mut self) -> io::Result<Option<impl Iterator<Item = &[u64]>>> {
        let columns = self.columns.clone();
        let block = self.rows.next().await?;
        Ok(block.map(|block| block.rows().map(move |row| &row[columns.clone()])))
    }
}
impl Evaluation {
    pub(super) async fn start(
        plan: &Plan,
        statements: &Statements,
        starts: Starts,
    ) -> io::Result<(Self, Arc<Frame>)> {
        let calculator = Calculator::new(&statements.calculating);
        let terms = calculator.enter(plan.terms.iter()).await?;
        let terms: Vec<_> = terms.into_iter().map(Id::number).collect();
        // bounded: by the text of one query.
        let named: Vec<_> = plan.properties.iter().cloned().map(Term::Iri).collect();
        let named = calculator.enter(named.iter()).await?;
        let mut frame = Frame::new(starts.finish(&plan.columns).await?);
        for slot in &plan.columns {
            frame.give(*slot, Given::Patterns, None);
        }
        for (slot, Constant(place)) in &plan.fixed {
            frame.give(*slot, Given::Patterns, Some(terms[*place]));
        }
        let evaluation = Self {
            env: statements.calculating.env().clone(),
            runs: statements.runs.clone(),
            input: statements.input.clone(),
            terms: terms.into(),
            properties: plan
                .properties
                .iter()
                .cloned()
                .zip(named)
                .collect::<HashMap<_, _>>()
                .into(),
            calculator,
        };
        Ok((evaluation, Arc::new(frame)))
    }
}
