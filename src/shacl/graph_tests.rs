//! Which subjects have an object.
use super::{
    tests::{graph, iri},
    vocabulary as v,
};
use rdf_structural_model::Term;

fn node(name: &str) -> Term {
    iri(&format!("http://example.org/{name}"))
}
fn assert_owners(turtle: &str, properties: &[&str], object: &str, expected: &[&str]) {
    let graph = graph(turtle);
    let object = node(object);
    let owners: Vec<_> = graph.owners(properties, &object).cloned().collect();
    let expected: Vec<_> = expected.iter().map(|name| node(name)).collect();
    assert_eq!(owners, expected, "{object:?}");
}

/// An error names the first subject, wherever its statement is.
#[test]
fn owners_are_in_the_order_of_the_graph() {
    let turtle = ":A a sh:NodeShape . :B sh:rule :R , :R , :Q . :C sh:rule :Q . :A sh:rule :R .
        :D sh:hasRule :R . :D sh:sparql :R .";
    assert_owners(turtle, &[v::RULE], "R", &["A", "B"]);
    assert_owners(turtle, &[v::RULE], "Q", &["B", "C"]);
    assert_owners(turtle, &[v::RULE], "A", &[]);
}
#[test]
fn owners_with_several_properties_come_once() {
    let turtle = ":A sh:validator :V . :B sh:nodeValidator :V ; sh:validator :V ; sh:rule :V .";
    assert_owners(turtle, &v::VALIDATORS, "V", &["A", "B"]);
}
