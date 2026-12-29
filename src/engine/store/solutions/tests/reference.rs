//! The other side of the comparison: another SPARQL engine, which runs once for each start.
use super::{
    Solution,
    generator::{Element, Writer},
    text,
};
use crate::shacl::tests::term;
use oxigraph::{
    model::{GraphName, Quad, Term},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use oxttl::TurtleParser;
use std::collections::BTreeSet;

pub(super) struct Reference {
    store: Store,
}
impl Reference {
    pub fn new(turtle: &str) -> Self {
        let store = Store::new().unwrap();
        for triple in TurtleParser::new().for_slice(turtle) {
            let triple = triple.unwrap();
            let quad = Quad::new(
                triple.subject,
                triple.predicate,
                triple.object,
                GraphName::DefaultGraph,
            );
            store.insert(&quad).unwrap();
        }
        Self { store }
    }
    /// The query with the values of a start in it.
    fn query(
        (head, tail): (&str, &str),
        pattern: &[Element],
        names: &[&str],
        start: &[&str],
    ) -> String {
        let values = start.join(" ");
        let values = format!("VALUES ({}) {{ ({values}) }} ", names.join(" "));
        let values = (!start.is_empty()).then_some(values.as_str());
        let writer = Writer {
            values,
            constants: names.iter().copied().zip(start.iter().copied()).collect(),
            has_alternatives: false,
        };
        let mut query = format!(
            "PREFIX : <http://example.org/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#> {} ",
            writer.text(head)
        );
        writer.group(pattern, &mut query);
        query.push_str(&writer.text(tail));
        query
    }
    fn run(&self, query: &str) -> QueryResults<'_> {
        let parsed = SparqlEvaluator::new()
            .without_optimizations()
            .parse_query(query);
        let parsed = parsed.unwrap_or_else(|error| panic!("{error}: {query}"));
        parsed.on_store(&self.store).execute().unwrap()
    }
    /// The triples of a `CONSTRUCT` for all starts together.
    pub fn construct(
        &self,
        head: (&str, &str),
        pattern: &[Element],
        names: &[&str],
        starts: &[Vec<&str>],
    ) -> BTreeSet<[String; 3]> {
        let mut found = BTreeSet::new();
        for start in starts {
            let QueryResults::Graph(triples) = self.run(&Self::query(head, pattern, names, start))
            else {
                panic!("a CONSTRUCT")
            };
            found.extend(triples.map(|triple| {
                let triple = triple.unwrap();
                let subject = Term::from(triple.subject);
                [subject, triple.predicate.into(), triple.object].map(|one| text(&term(one)))
            }));
        }
        found
    }
    /// The solutions of a pattern for each start. `names` have the values.
    pub fn select(
        &self,
        (head, tail): (&str, &str),
        pattern: &[Element],
        names: &[&str],
        starts: &[Vec<&str>],
    ) -> Vec<Solution> {
        let mut found = Vec::new();
        for (place, start) in starts.iter().enumerate() {
            let query = Self::query((head, tail), pattern, names, start);
            let QueryResults::Solutions(solutions) = self.run(&query) else {
                panic!("a SELECT")
            };
            for solution in solutions {
                let solution = solution.unwrap();
                let values = solution.values().iter();
                let values = values.map(|value| Some(text(&term(value.clone()?))));
                found.push((place, values.collect()));
            }
        }
        found
    }
}
