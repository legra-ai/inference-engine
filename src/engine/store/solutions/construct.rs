use super::{
    bag::Source,
    evaluation::Evaluation,
    plan::{Constant, Node},
    query::{PreparedQuery, Solutions, Statements},
    rows::RowSession,
    starts::Starts,
};
use crate::engine::id::Id;
use std::io;

impl Solutions {
    /// The triples of a `CONSTRUCT`, for all starts together and each once. A row has the place
    /// of the triple in the template, and its three terms.
    ///
    /// A triple is left out where a variable in it has no value, and where RDF does not allow
    /// one, as with a literal for a subject. A blank node of the template is another one for each
    /// solution, also if two are equal.
    pub async fn constructed(
        query: &PreparedQuery,
        statements: &Statements,
        starts: Starts,
    ) -> io::Result<Self> {
        let PreparedQuery(plan) = query;
        let (mut evaluation, frame) = Evaluation::start(plan, statements, starts).await?;
        let (projected, template) = (plan.select.projected(), &plan.template);
        let mut found = evaluation
            .select(&frame, &plan.select, &projected, false)
            .await?;
        // The template has them too, also where the query dropped them.
        found.certain.extend(&frame.given);
        let mut needed = template.read();
        for (value, _) in &template.calculated {
            needed.append(&mut value.mentioned());
        }
        for (value, slot) in &template.calculated {
            let bound = evaluation.bind(&frame, found, value, *slot, &needed);
            found = Box::pin(bound).await?;
        }
        let env = evaluation.env.clone();
        let found = frame.provide(&env, found, &template.read()).await?;
        let mut session = RowSession::distinct(&env, 4);
        for (place, triple) in template.triples.iter().enumerate() {
            let terms = triple.map(|node| match node {
                Node::Constant(Constant(at)) => Source::Value(evaluation.terms[at]),
                Node::Slot(slot) => found.place(slot).map_or(Source::Value(0), Source::Left),
            });
            let is_triple = |row: &[u64]| {
                let terms = terms.map(|source| source.alone(row));
                terms.iter().all(|term| *term != 0) && Id::are_rdf(&terms.map(Id::from_number))
            };
            let [subject, predicate, object] = terms;
            let sources = [Source::Value(place as u64), subject, predicate, object];
            found.copy_to(&mut session, &sources, is_triple).await?;
        }
        Ok(Self {
            rows: session.finish().await?,
            columns: 4,
            before: 0,
        })
    }
}
