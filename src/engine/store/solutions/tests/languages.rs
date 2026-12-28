//! Functions on languages and directions, for each kind of term, as another SPARQL engine has them.
use super::{Data, generator::Element, prepared, reference::Reference, triples};
use crate::{engine::Settings, shacl::tests::PREFIXES, sparql_syntax::query::Prebound};

const TERMS: [&str; 9] = [
    "\"a\"",
    "\"en\"",
    "\"ltr\"",
    "\"a\"@en",
    "\"a\"@en--ltr",
    "\"a\"@ar--rtl",
    "1",
    ":a",
    "_:b",
];
const VALUES: [&str; 14] = [
    "langMatches(?t, \"EN\")",
    "langMatches(\"en-GB\", ?t)",
    "langMatches(LANG(?t), \"*\")",
    "LANG(?t)",
    "LANGDIR(?t)",
    "hasLANG(?t)",
    "!hasLANG(?t)",
    "hasLANGDIR(?t)",
    "!hasLANGDIR(?t)",
    "STRLANGDIR(?t, \"en\", \"ltr\")",
    "STRLANGDIR(\"x\", ?t, \"rtl\")",
    "STRLANGDIR(\"x\", \"en\", ?t)",
    "DATATYPE(STRLANGDIR(STR(?t), \"en\", \"rtl\"))",
    "COALESCE(STRLANGDIR(STR(?t), \"en\", \"LTR\"), \"none\")",
];

#[tokio::test]
async fn languages_and_directions_are_those_of_another_engine() {
    let lines = TERMS.iter().enumerate();
    let turtle: String = lines
        .map(|(place, term)| format!(":n{place} :p {term} .\n"))
        .collect();
    let loaded = Data::load(Settings::default(), &triples(&turtle)).await;
    let reference = Reference::new(&format!("{PREFIXES}{turtle}"));
    let read = || Element::Triples("?s :p ?t . ".to_owned(), vec!["?s :p ?t . ".to_owned()]);
    for value in VALUES {
        for (part, text) in [
            (
                Element::Bind(value.to_owned(), "?v".to_owned()),
                format!("BIND({value} AS ?v)"),
            ),
            (
                Element::Filter(value.to_owned(), None),
                format!("FILTER({value})"),
            ),
        ] {
            let query = format!("SELECT ?s ?v {{ ?s :p ?t . {text} }}");
            let plan = prepared(&query, &Prebound::default());
            let plan = plan.unwrap_or_else(|error| panic!("{error}: {query}"));
            let mut found = loaded.select(&plan, 0, &[Vec::new()]).await;
            let head = ("SELECT ?s ?v", "");
            let mut expected = reference.select(head, &[read(), part], &[], &[Vec::new()]);
            found.sort();
            expected.sort();
            assert_eq!(found, expected, "{query}");
        }
    }
}
