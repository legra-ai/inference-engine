//! Queries of the specifications, and random ones against another SPARQL engine that runs once
//! for each start.
mod construct;
mod depth;
mod drafts;
mod equality;
mod filters;
mod functions;
mod generated_construct;
mod generated_select;
mod generator;
mod groups;
mod languages;
mod large;
mod measure;
mod order;
mod random;
mod reference;
mod steps;
mod sub_select;

use super::{
    query::{PreparedQuery, Solutions, Statements},
    unsupported::UnsupportedQuery,
};
use crate::{
    engine::{
        Settings,
        id::Id,
        store::{
            Graph, Handle,
            validation::tests::{Triple, load, text, triples},
        },
    },
    sparql_syntax::{
        ParseOptions, Variable,
        query::{Prebound, Query, QueryError},
    },
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::num::NonZeroUsize;

/// A solution: the place of the start, and the texts of the terms.
pub(super) type Solution = (usize, Vec<Option<String>>);

/// So little memory that all rows go to disk.
fn tight() -> Settings {
    Settings {
        memory: Some(1 << 20),
        workers: NonZeroUsize::new(2),
        ..Settings::default()
    }
}
/// Statements, and what queries over them have in common.
struct Data {
    storage: Handle,
    statements: Statements,
}
impl Data {
    async fn load(settings: Settings, triples: &[Triple]) -> Self {
        let storage = load(settings, &[(None, triples)]).await;
        let mut graph = storage.next_graph(None).await.unwrap().unwrap();
        Self::of(storage, &mut graph).await
    }
    async fn of(storage: Handle, graph: &mut Graph) -> Self {
        let (view, _) = graph.view().await.unwrap();
        let statements = Statements::of(graph, &view).await.unwrap();
        Self {
            storage,
            statements,
        }
    }
    async fn starts(&self, columns: usize, starts: &[Vec<Term>]) -> super::starts::Starts {
        let mut all = self.statements.starts(columns);
        for values in starts {
            let values = self.statements.identifiers(values).await.unwrap();
            all.push(&values).await.unwrap();
        }
        all
    }
    async fn select(
        &self,
        query: &PreparedQuery,
        columns: usize,
        starts: &[Vec<Term>],
    ) -> Vec<Solution> {
        let starts = self.starts(columns, starts).await;
        let found = Solutions::of(query, &self.statements, starts).await;
        self.texts(found.unwrap()).await
    }
    async fn ask(&self, query: &PreparedQuery, columns: usize, starts: &[Vec<Term>]) -> Vec<usize> {
        let starts = self.starts(columns, starts).await;
        let found = Solutions::answered(query, &self.statements, starts).await;
        let found = self.texts(found.unwrap()).await;
        found.into_iter().map(|(place, _)| place).collect()
    }
    /// The triples, each with its place in the template.
    async fn construct(
        &self,
        query: &PreparedQuery,
        columns: usize,
        starts: &[Vec<Term>],
    ) -> Vec<(usize, [String; 3])> {
        let starts = self.starts(columns, starts).await;
        let found = Solutions::constructed(query, &self.statements, starts).await;
        let triples = self.texts(found.unwrap()).await.into_iter();
        let whole = |terms: Vec<Option<String>>| terms.into_iter().flatten().collect::<Vec<_>>();
        triples
            .map(|(place, terms)| (place, whole(terms).try_into().unwrap()))
            .collect()
    }
    async fn texts(&self, solutions: Solutions) -> Vec<Solution> {
        let mut rows = solutions.read();
        let mut found = Vec::new();
        while let Some(block) = rows.next().await.unwrap() {
            let block: Vec<Vec<u64>> = block.map(<[u64]>::to_vec).collect();
            for row in block {
                let mut texts = Vec::new();
                for value in &row[1..] {
                    texts.push(match value {
                        0 => None,
                        value => {
                            let id = Id::from_number(*value);
                            Some(self.storage.0.lexicon.text(id).await.unwrap())
                        }
                    });
                }
                found.push((row[0] as usize, texts));
            }
        }
        assert_eq!(found.len() as u64, solutions.count());
        found
    }
}
fn prepared(query: &str, prebound: &Prebound) -> Result<PreparedQuery, UnsupportedQuery> {
    prepared_rule(query, prebound, 0)
}
fn prepared_rule(
    query: &str,
    prebound: &Prebound,
    rule: usize,
) -> Result<PreparedQuery, UnsupportedQuery> {
    let query = read(query, prebound).unwrap_or_else(|error| panic!("{error}"));
    PreparedQuery::of_rule(&query, prebound, rule)
}
fn read(query: &str, prebound: &Prebound) -> Result<Query, QueryError> {
    let options = ParseOptions::default();
    let namespaces = [
        ("", "http://example.org/"),
        ("ex", "http://example.org/"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
        ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ];
    let namespaces =
        namespaces.map(|(name, iri)| (name, Iri::parse_owned(iri.to_owned()).unwrap()));
    let prefixes = namespaces.iter().map(|(name, iri)| (*name, iri));
    Query::read(query, &options, prefixes, prebound)
}
fn variables(names: &[&str]) -> Vec<Variable> {
    let names = names.iter();
    names
        .map(|name| Variable::new((*name).to_owned()))
        .collect()
}
/// The object of `:x :x term`, as Turtle has it.
fn node(turtle: &str) -> Term {
    let [[_, _, object]] = triples(&format!(":x :x {turtle} .")).try_into().unwrap();
    object
}
