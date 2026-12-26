use super::{ComputedKind, ElementKind, PathVariable, Prebound, Query, QueryError};
use crate::sparql_syntax::{
    ParseOptions, Path as Steps, Repetition, SyntaxError, SyntaxErrorReason as Reason, TriplesItem,
    Variable,
};
use std::{fs, path::Path};

fn read(text: &str) -> Result<Query, SyntaxError> {
    match with(text, &Prebound::default()) {
        Ok(query) => Ok(query),
        Err(QueryError::Syntax(error)) => Err(error),
        Err(other) => panic!("no values were given: {other}"),
    }
}
fn with(text: &str, prebound: &Prebound) -> Result<Query, QueryError> {
    let options = ParseOptions {
        base: Some(iri_rfc3987::Iri::parse_owned("http://example.org/".to_owned()).unwrap()),
        ..ParseOptions::default()
    };
    Query::read(text, &options, [], prebound)
}
fn reason(text: &str) -> Reason {
    read(text).unwrap_err().reason().clone()
}

#[test]
fn triples_around_a_filter_are_one_pattern() {
    let query = read("ASK { ?a <p> _:b . FILTER(?a > 1) _:b <q>/<r>* ?c }").unwrap();
    let kinds: Vec<_> = query.select.pattern.elements.iter().collect();
    assert!(
        matches!(&kinds[0].kind, ElementKind::Triples(all) if all.len() == 2
        && matches!(all[1], TriplesItem::Path(_)))
    );
    assert_eq!(kinds.len(), 2);
    let query = read("ASK { ?a <p> ?b . OPTIONAL { ?a <q> ?c } ?b <p> ?d }").unwrap();
    assert_eq!(query.select.pattern.elements.len(), 3);
}
#[test]
fn parts_of_expressions_are_separate() {
    let text = "SELECT (COUNT(DISTINCT ?x) + SUM(?y * 2) AS ?n) { ?x <p> ?y \
                FILTER(NOT EXISTS { ?x <q> ?z FILTER(EXISTS { ?z <r> ?y }) } || ?y > 1) }";
    let query = read(text).unwrap();
    let super::Projection::Some(all) = &query.select.projection else {
        panic!("not every variable")
    };
    let sum = all[0].value.as_ref().unwrap();
    assert_eq!(sum.computed.len(), 2);
    let ElementKind::Filter(filter) = &query.select.pattern.elements[1].kind else {
        panic!("a filter")
    };
    assert!(matches!(&filter.computed[..], [one] if matches!(one.kind, ComputedKind::Exists(_))));
}
#[test]
fn rules_that_are_no_grammar() {
    let twice = |name: &str| Reason::AssignedTwice(name.to_owned());
    assert_eq!(reason("ASK { ?x <p> ?y BIND(1 AS ?x) }"), twice("?x"));
    assert_eq!(reason("SELECT (1 AS ?x) { ?x <p> ?y }"), twice("?x"));
    assert_eq!(reason("SELECT (1 AS ?x) (2 AS ?x) { }"), twice("?x"));
    assert_eq!(reason("ASK { VALUES (?x ?x) { } }"), twice("?x"));
    let ungrouped = Reason::Ungrouped("?y".to_owned());
    assert_eq!(
        reason("SELECT ?y { ?x <p> ?y } GROUP BY ?x"),
        ungrouped.clone()
    );
    assert_eq!(
        reason("SELECT ?y (COUNT(*) AS ?n) { ?x <p> ?y }"),
        ungrouped
    );
    for (text, name) in [
        ("SELECT (1 AS ?z) { ?x <p> ?z } GROUP BY ?z", "?z"),
        ("SELECT (1 AS ?z) { } GROUP BY (2 AS ?z)", "?z"),
        (
            "SELECT ?x (COUNT(*) AS ?c) { ?x <p> ?y } GROUP BY ?x VALUES ?c { 1 }",
            "?c",
        ),
    ] {
        assert_eq!(reason(text), twice(name), "{text}");
    }
    read("SELECT (1 AS ?z) { ?x <p> ?z } GROUP BY ?x").unwrap();
    read("SELECT ?x ?v (STR(?v) AS ?w) { ?x <p> ?y } GROUP BY ?x VALUES ?v { 1 }").unwrap();
    for subject in ["1", "<<(<s> <p> <o>)>>"] {
        for text in ["VALUES ?x { TERM }", "BIND(TERM AS ?x)"] {
            let term = format!("<<({subject} <p> <o>)>>");
            let text = format!("ASK {{ {} }}", text.replace("TERM", &term));
            assert!(matches!(reason(&text), Reason::Unexpected { .. }), "{text}");
        }
    }
    assert_eq!(
        reason("SELECT * { ?x <p> ?y } GROUP BY ?x"),
        Reason::StarWithGroups
    );
    assert_eq!(
        reason("ASK { _:a <p> ?x OPTIONAL { _:a <q> ?y } }"),
        Reason::SharedBlankNode("_:a".to_owned())
    );
    assert_eq!(
        reason("ASK { ?x <p> ?y FILTER(COUNT(*) > 1) }"),
        Reason::MisplacedAggregate
    );
    assert_eq!(
        reason("SELECT (SUM(COUNT(?x)) AS ?n) { ?x <p> ?y }"),
        Reason::MisplacedAggregate
    );
    assert_eq!(
        reason("ASK { VALUES (?x ?y) { (1) } }"),
        Reason::RowLength {
            expected: 2,
            found: 1
        }
    );
    assert_eq!(
        reason("ASK { SERVICE <s> { } }"),
        Reason::NotSupported("SERVICE".to_owned())
    );
}
#[test]
fn deep_queries_are_refused() {
    let deep = |open: &str, close: &str, levels: usize| {
        format!("ASK {{ {} {} }}", open.repeat(levels), close.repeat(levels))
    };
    for (open, close) in [
        ("{ ", "} "),
        ("OPTIONAL { ", "} "),
        ("{ SELECT * { ", "} } "),
        ("FILTER EXISTS { ", "} "),
        ("FILTER (1 = 1 && NOT EXISTS { ", "}) "),
        ("{ SELECT (1 AS ?x) { } HAVING (EXISTS { ", "}) } "),
    ] {
        read(&deep(open, close, 10)).unwrap();
        for levels in [40, 5_000] {
            let found = reason(&deep(open, close, levels));
            assert!(matches!(found, Reason::NestedTooDeep { .. }), "{found}");
        }
    }
}
#[test]
fn values_from_outside() {
    let variable = |name: &str| Variable::new(name.to_owned());
    let prebound = Prebound {
        columns: vec![variable("this")],
        constants: vec![(
            variable("lang"),
            rdf_structural_model::Term::Literal(rdf_structural_model::Literal::string("de")),
        )],
        unbound: vec![variable("flags")],
        ..Prebound::default()
    };
    for text in [
        "SELECT $this (1 AS ?x) { $this <p> ?y FILTER(?y = $lang) }",
        "SELECT $this (COUNT(?x) AS ?n) { $this <p> ?x } GROUP BY $this",
        "SELECT ?x { { SELECT ?x { ?x <p> $this } } VALUES ?x { 1 } }",
    ] {
        with(text, &prebound).unwrap();
    }
    for (text, name) in [
        ("ASK { ?x <p> ?y { BIND(1 AS $this) } }", "this"),
        ("ASK { { SELECT (1 AS ?lang) { } } }", "lang"),
        ("ASK { FILTER EXISTS { VALUES $this { 1 } } }", "this"),
        ("SELECT ?x { ?x <p> ?y } VALUES ?lang { 1 }", "lang"),
        ("ASK { BIND(1 AS ?flags) }", "flags"),
        ("SELECT (1 AS ?x) { } GROUP BY (2 AS $this)", "this"),
    ] {
        let found = with(text, &prebound).unwrap_err();
        let is_it =
            matches!(&found, QueryError::Prebound { variable, .. } if variable.name() == name);
        assert!(is_it, "{text}: {found}");
    }
    let minus = "ASK { $this <p> ?x MINUS { ?x <q> ?y } }";
    let refusal = with(minus, &prebound).unwrap_err();
    assert!(matches!(refusal, QueryError::Minus(_)));
    assert_eq!(refusal.position().column(), 20);
    with(minus, &Prebound::default()).unwrap();
    let query = with("SELECT ?y (1 AS ?x) { $this <p> ?y }", &prebound).unwrap();
    let names: Vec<_> = query.columns().unwrap().map(Variable::name).collect();
    assert_eq!(names, ["y", "x"]);
    assert!(with("ASK { }", &prebound).unwrap().columns().is_none());
}
#[test]
fn a_path_from_outside() {
    let iri = |text: &str| iri_rfc3987::Iri::parse_owned(text.to_owned()).unwrap();
    let step = Steps::Predicate(iri("urn:p"));
    let of = |path: Steps| Prebound {
        path: PathVariable::Path(path),
        ..Prebound::default()
    };
    let text = "ASK { $this $PATH ?x ; <q> ?y }";
    let one = with(text, &of(step.clone())).unwrap();
    assert_eq!(
        one,
        with("ASK { $this <urn:p> ?x ; <q> ?y }", &Prebound::default()).unwrap()
    );
    let many = Steps::Repeated(Box::new(step), Repetition::OneOrMore);
    let many = with(text, &of(many)).unwrap();
    assert_eq!(
        many,
        with("ASK { $this <urn:p>+ ?x ; <q> ?y }", &Prebound::default()).unwrap()
    );
}
#[test]
fn a_path_only_as_a_predicate() {
    let of = |path: PathVariable| Prebound {
        path,
        ..Prebound::default()
    };
    let step = Steps::Predicate(iri_rfc3987::Iri::parse_owned("urn:p".to_owned()).unwrap());
    let pattern = "SELECT ?x { ?x $PATH ?y }";
    for text in [
        "SELECT ?PATH { ?x <p> ?y }",
        "ASK { ?PATH <p> ?y }",
        "ASK { ?x <p> ?PATH }",
        "ASK { ?x <p> ?y FILTER(BOUND(?PATH)) }",
        "ASK { ?x <p> <<( <s> ?PATH <o> )>> }",
        "ASK { BIND(1 AS ?PATH) }",
        "ASK { } GROUP BY ?PATH",
    ] {
        with(text, &of(PathVariable::Ordinary)).unwrap();
        for special in [PathVariable::Predicate, PathVariable::Path(step.clone())] {
            with(pattern, &of(special.clone())).unwrap();
            let Err(QueryError::Syntax(error)) = with(text, &of(special)) else {
                panic!("{text} was read")
            };
            assert_eq!(*error.reason(), Reason::PathVariable, "{text}");
        }
    }
    assert_eq!(
        with(pattern, &of(PathVariable::Predicate)).unwrap(),
        read(pattern).unwrap()
    );
}
/// Reads the files of a copy of the W3C tests, whose place an environment variable gives.
#[test]
#[ignore = "needs a copy of the W3C tests"]
fn w3c_syntax() {
    fn visit(folder: &Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, files);
            } else if path.extension().is_some_and(|end| end == "rq") {
                files.push(path);
            }
        }
    }
    let root = std::env::var("SPARQL_TESTS").unwrap();
    let mut files = Vec::new();
    visit(Path::new(&root), &mut files);
    files.sort();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let result = read(&text).map_or_else(|error| error.to_string(), |_| "ok".to_owned());
        println!("{}\t{result}", file.display());
    }
}
