//! The triples that the queries of rules make (ADR 0026).
use super::{
    graph::Graph,
    run::KeySession,
    service::Handle,
    solutions::{PreparedQuery, Solutions, Statements},
    structures::Column,
    validation::ConformingNodes,
};
use crate::{
    engine::{datatypes::Mentions, id::Id},
    shacl::RuleQuery,
};
use std::io;

/// The queries of the rules of a run that no premises can say.
pub(crate) struct KnownQueries {
    // bounded: the rules of the shapes graph.
    queries: Vec<KnownQuery>,
    /// The datatypes of what they can make.
    pub mentions: Mentions,
}
struct KnownQuery {
    prepared: PreparedQuery,
    /// The condition with the nodes that it runs for. `None` if it runs once.
    starts: Option<usize>,
    /// For each triple of the template, which of its terms the rule reads.
    // bounded: written out in the query.
    open: Vec<[bool; 3]>,
}
/// A relation that a query fills: its place in the program, the query, and the triple of the
/// template.
pub(super) type Wanted = (usize, [usize; 2]);

impl KnownQueries {
    pub fn new(queries: &[RuleQuery]) -> io::Result<Self> {
        let known = queries.iter().map(|query| {
            Ok(KnownQuery {
                prepared: query.prepared().map_err(io::Error::other)?,
                starts: query.starts,
                open: query.open().collect(),
            })
        });
        let queries: Vec<_> = known.collect::<io::Result<_>>()?;
        let mentions = queries.iter().map(|query| query.prepared.mentions());
        Ok(Self {
            mentions: mentions.fold(Mentions::default(), Mentions::with),
            queries,
        })
    }
    fn get(&self, number: usize) -> io::Result<&KnownQuery> {
        let query = self.queries.get(number);
        query.ok_or_else(|| io::Error::other("the run does not know this query"))
    }
    pub(super) fn reads_input(&self) -> bool {
        self.queries
            .iter()
            .any(|query| query.prepared.reads_input())
    }
    /// The conditions whose nodes these relations need.
    pub(super) fn conditions<'a>(&'a self, wanted: &'a [Wanted]) -> impl Iterator<Item = usize> {
        let queries = wanted
            .iter()
            .filter_map(|(_, [query, _])| self.queries.get(*query));
        queries.filter_map(|query| query.starts)
    }
}
impl Handle {
    /// Let rules have these queries. Nothing was handed out yet.
    pub fn know_queries(&self, known: KnownQueries) -> io::Result<()> {
        let set = self.0.queries.set(known);
        set.map_err(|_| io::Error::other("a run has one set of queries"))
    }
}
impl Graph {
    /// The rows of the relations that queries fill. All of them read the same statements.
    pub(super) async fn make_triples(
        &mut self,
        known: &KnownQueries,
        wanted: &[Wanted],
        nodes: Option<&ConformingNodes>,
        statements: &Statements,
        keys: &mut KeySession,
    ) -> io::Result<()> {
        // bounded: the rules of the shapes graph.
        let mut numbers: Vec<_> = wanted.iter().map(|(_, [query, _])| *query).collect();
        numbers.sort_unstable();
        numbers.dedup();
        for number in numbers {
            let query = known.get(number)?;
            let mut starts = statements.starts(usize::from(query.starts.is_some()));
            if let Some(condition) = query.starts {
                let nodes = nodes.ok_or_else(|| io::Error::other("nobody looked for the nodes"))?;
                let mut nodes = nodes.of(condition);
                while let Some(rows) = nodes.next().await? {
                    for [_, node] in rows {
                        starts.push(&[Id::from_number(*node)]).await?;
                    }
                }
            } else {
                starts.push(&[]).await?;
            }
            let made = Solutions::constructed(&query.prepared, statements, starts);
            let mut made = Box::pin(made).await?.read();
            while let Some(rows) = made.next().await? {
                // bounded: one block of rows.
                let mut added = Vec::new();
                for row in rows {
                    let triple = row[0] as usize;
                    let relation = wanted.iter().find(|(_, one)| *one == [number, triple]);
                    let Some((relation, _)) = relation else {
                        continue;
                    };
                    let terms = row[1..].iter().zip(query.open[triple]);
                    let terms = terms.filter_map(|(term, is_open)| is_open.then_some(*term));
                    // bounded: three.
                    let terms: Vec<_> = terms.map(Id::from_number).collect();
                    added.extend(Column::rows(*relation, self.groups, &terms)?);
                    self.groups += 1;
                }
                keys.extend(&added).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
