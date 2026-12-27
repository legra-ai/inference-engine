//! The other side of the comparison: another SPARQL engine, which runs once for each start.
use super::{
    Solution,
    generator::{Element, Writer},
    text,
};
use crate::shacl::tests::term;
use oxigraph::{
    model::{GraphName, Quad},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use oxttl::TurtleParser;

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
            let (names, values) = (names.join(" "), start.join(" "));
            let values = format!("VALUES ({names}) {{ ({values}) }} ");
            let values = (!start.is_empty()).then_some(values.as_str());
            let mut query = format!(
                "PREFIX : <http://example.org/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#> \
                 {head} "
            );
            let writer = Writer {
                values,
                has_alternatives: false,
            };
            writer.group(pattern, &mut query);
            query.push_str(tail);
            let parsed = SparqlEvaluator::new()
                .without_optimizations()
                .parse_query(&query);
            let parsed = parsed.unwrap_or_else(|error| panic!("{error}: {query}"));
            let QueryResults::Solutions(solutions) =
                parsed.on_store(&self.store).execute().unwrap()
            else {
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
