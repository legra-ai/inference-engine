use super::{InferenceRules, Purpose};
use crate::{
    reasoning::Layer,
    shacl::{ShapeError, ShapeProblem, tests::graph},
    sparql_rl::RuleLimits,
};

fn read_as(evaluates_all: bool, shape: &str, query: &str) -> Result<InferenceRules, ShapeError> {
    let text = format!(
        ": a sh:ShapesGraph ; sh:declare
             [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ],
             [ sh:prefix \"sh\" ; sh:namespace \"http://www.w3.org/ns/shacl#\"^^xsd:anyURI ] .
         {shape} :R a sh:SPARQLRule ; sh:construct \"CONSTRUCT {query}\" ."
    );
    let mut graph = graph(&text);
    graph.evaluates_all = evaluates_all;
    let rules = InferenceRules::read(&graph, Purpose::Inference, &RuleLimits::standard())?;
    Ok(rules.unwrap())
}
fn read(shape: &str, query: &str) -> Result<InferenceRules, ShapeError> {
    read_as(false, shape, query)
}
const SHAPE: &str = ":S sh:targetClass :C ; sh:rule :R .";

#[test]
fn only_what_becomes_no_rules_is_evaluated() {
    for (query, evaluated, rules) in [
        ("{ $this :q ?y } { $this :p ?y }", 0, 2),
        (
            "{ $this :q ?y } { $this :p ?y OPTIONAL { ?y :p ?z } }",
            1,
            1,
        ),
        // One for each triple of the template.
        (
            "{ $this :q ?y ; :r 1 } { { $this :p ?y } UNION { ?y :p $this } }",
            1,
            2,
        ),
        (
            "{ $this :q ?y } { { SELECT * { $this :p ?y } LIMIT 1 } }",
            1,
            1,
        ),
        ("{ ?x :q ?y } { ?x :p ?y } ORDER BY ?y OFFSET 2", 1, 1),
        ("{ ?x :q ?y } { SELECT * { ?x :p ?y } }", 1, 1),
        // What the input states is the same in each round, so no order matters.
        (
            "{ $this :p ?z } { $this :p ?y . ?y :p ?z \
                FILTER NOT EXISTS { GRAPH <urn:graph:base> { ?z :p $this } } }",
            0,
            2,
        ),
        // The template needs a value that nothing gives.
        ("{ ?x :q ?none } { ?x :p ?y }", 1, 1),
    ] {
        let read = read(SHAPE, query).unwrap();
        assert_eq!(read.queries.len(), evaluated, "{query}");
        let [layer] = read.program.layers() else {
            panic!("there is one layer");
        };
        let found: usize = layer.programs().map(|program| program.rules()).sum();
        assert_eq!(found, rules, "{query}");
        let in_steps = matches!(layer, Layer::InSteps { .. });
        assert_eq!(in_steps, evaluated > 0, "{query}");
        // Its target nodes are those of a condition.
        assert_eq!(read.conditions.is_some(), evaluated > 0);
    }
    let global = read("", "{ ?x :q ?y } { ?x :p ?y MINUS { ?y :p ?x } }").unwrap();
    assert!(global.conditions.is_none() && global.queries[0].starts.is_none());
}
#[test]
fn what_takes_more_time_is_what_the_guide_says() {
    for (pattern, is_evaluated) in [
        ("?x :p ?y OPTIONAL { ?y :q ?z }", true),
        ("{ ?x :p ?y } UNION { ?y :q ?x }", true),
        ("?x :p ?y MINUS { ?y :q ?x }", true),
        ("?x :p ?y VALUES ?y { 1 2 }", true),
        ("?x :p ?y FILTER EXISTS { ?y :q ?x }", true),
        ("?x :p ?y FILTER NOT EXISTS { ?y :q ?x }", false),
        (
            "?x :p ?y FILTER NOT EXISTS { ?y :q ?z FILTER (?z > 1) }",
            false,
        ),
        (
            "?x :p ?y FILTER NOT EXISTS { ?y :q ?z OPTIONAL { ?z :p ?u } }",
            true,
        ),
        ("?x :p ?y { SELECT ?x { ?x :q ?z } }", true),
        ("?x :p ?y { SELECT DISTINCT ?x { ?x :q ?z } }", false),
        (
            "SELECT ?x (COUNT(?z) AS ?y) { ?x :q ?z } GROUP BY ?x",
            false,
        ),
        ("SELECT ?x (SUM(?z) AS ?y) { ?x :q ?z } GROUP BY ?x", false),
        ("SELECT ?x (MAX(?z) AS ?y) { ?x :q ?z } GROUP BY ?x", false),
        ("SELECT ?x (AVG(?z) AS ?y) { ?x :q ?z } GROUP BY ?x", true),
        (
            "SELECT ?x (SAMPLE(?z) AS ?y) { ?x :q ?z } GROUP BY ?x",
            true,
        ),
        (
            "SELECT ?x (GROUP_CONCAT(?z) AS ?y) { ?x :q ?z } GROUP BY ?x",
            true,
        ),
        (
            "SELECT ?x (COUNT(?z) AS ?y) { ?x :q ?z } GROUP BY ?x HAVING (COUNT(?z) > 1)",
            true,
        ),
        ("?x (:p|:q) ?y", false),
        ("?x (:p|^:q) ?y", true),
        ("?x (:p|^:q)+ ?y", false),
    ] {
        let query = match pattern.starts_with("SELECT") {
            true => format!("{{ ?x :r ?y }} {{ {{ {pattern} }} }}"),
            false => format!("{{ ?x :r ?y }} {{ {pattern} }}"),
        };
        let read = read("", &query).unwrap();
        assert_eq!(!read.queries.is_empty(), is_evaluated, "{query}");
    }
}
#[test]
fn the_tests_of_both_ways_have_two() {
    let query = "{ $this :q ?y } { $this :p ?y }";
    let count = |evaluates_all| read_as(evaluates_all, SHAPE, query).unwrap().queries.len();
    assert_eq!([false, true].map(count), [0, 1]);
}
#[test]
fn a_query_can_make_temporary_facts() {
    let query = "{ [] sh:tempTriple true } { { ?x :p ?y } UNION { ?x :q ?y } }";
    assert!(!read(SHAPE, query).unwrap().program.drafts().is_empty());
    // A property that the query finds can be it, too.
    let open = "{ ?x ?y 1 } { { ?x :p ?y } UNION { ?x :q ?y } }";
    assert!(!read(SHAPE, open).unwrap().program.drafts().is_empty());
}
#[test]
fn what_neither_way_can_run_is_refused_by_name() {
    for (query, reason) in [
        ("{ $this :q ?y } { GRAPH ?g { $this :p ?y } }", "GRAPH"),
        ("{ $this :q ?y } { BIND(NOW() AS ?y) }", "NOW"),
        ("{ $this :q ?y } { BIND(RAND() AS ?y) }", "RAND"),
        (
            "{ $this :q ?y } { BIND(UUID() AS ?y) OPTIONAL { ?x :p ?z } }",
            "UUID",
        ),
        (
            "{ $this :q ?y } { BIND(STRUUID() AS ?y) OPTIONAL { ?x :p ?z } }",
            "STRUUID",
        ),
        ("{ $this :q ?y } { BIND(BNODE(STR(?x)) AS ?y) }", "BNODE"),
        ("{ $this :q ?y } { BIND(SHA256(STR(?x)) AS ?y) }", "SHA256"),
        ("{ $this :q ?y } { SERVICE :s { $this :p ?y } }", "SERVICE"),
        // These cannot have a value for `$this`.
        (
            "{ $this :q ?y } { $this :p ?y MINUS { ?y :p $this } }",
            "MINUS",
        ),
        ("{ $this :q 1 } { VALUES $this { :a } }", "?this"),
        ("{ $this :q 1 } { OPTIONAL { BIND(:a AS $this) } }", "?this"),
    ] {
        let error = read(SHAPE, query).unwrap_err();
        assert_eq!(
            error.property().as_str(),
            "http://www.w3.org/ns/shacl#construct"
        );
        let text = error.to_string();
        assert!(
            text.contains(reason) && text.contains("line"),
            "{query}: {text}"
        );
    }
    let error = read(SHAPE, "{ $this :q }").unwrap_err();
    assert!(matches!(error.problem(), ShapeProblem::Constraint(_)));
}
#[test]
fn another_processor_does_not_evaluate_queries() {
    let set = ":Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :R .";
    let error = read(set, "{ ?x :q ?y } { ?x :p ?y OPTIONAL { ?y :p ?z } }").unwrap_err();
    assert!(error.to_string().contains("OPTIONAL"), "{error}");
}
#[test]
fn a_variable_of_the_template_that_nothing_binds_is_told() {
    let query = "{ $this :q ?nmae ; :r ?name , ?minus , ?z } \
                 { $this :p ?name OPTIONAL { ?name :p ?z } MINUS { ?minus :p ?name } }";
    let of_shape = query.replace("MINUS", "FILTER NOT EXISTS");
    for (shape, query) in [("", query), (SHAPE, of_shape.as_str())] {
        let read = read(shape, query).unwrap();
        let told = read.unmade.iter().map(|one| one.variable.name());
        assert_eq!(told.collect::<Vec<_>>(), ["minus", "nmae"]);
        assert_eq!(
            read.unmade[1].message(),
            "rule <http://example.org/R>: ?nmae is in the template, but no pattern gives it a \
             value, so its triple is never made"
        );
    }
    for good in [
        "{ :a :q ?y } { { :a :p ?y } UNION { ?y :p :a } }",
        "{ $this :q ?y } { $this :p ?z BIND (STRLEN(?z) + 1 AS ?y) MINUS { $this :p 1 } }",
        "{ :a :q ?y } { OPTIONAL { $this :p ?z } } VALUES ?y { 1 2 }",
        "{ $this :q ?n } { { SELECT $this (AVG(?y) AS ?n) { $this :p ?y } GROUP BY $this } }",
    ] {
        assert!(read("", good).unwrap().unmade.is_empty(), "{good}");
    }
    // Only the keys are left of a group.
    let read = read("", "{ $this :q ?y } { $this :p ?y } GROUP BY $this").unwrap();
    assert_eq!(read.unmade.len(), 1);
}
/// A parameter that a rule has no value for is no variable of the query.
#[test]
fn a_query_gives_a_missing_parameter_no_value() {
    let read = |pattern: &str| {
        let text = format!(
            ": a sh:ShapesGraph ; sh:declare
                 [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] .
             :T a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ;
                 sh:parameter [ sh:path :label ; sh:optional true ] ;
                 sh:construct \"CONSTRUCT {{ $this :q ?y ; :r ?label }} {{ {pattern} }}\" .
             :S sh:targetClass :C ; sh:rule [ a :T ] ."
        );
        InferenceRules::read(&graph(&text), Purpose::Inference, &RuleLimits::standard())
    };
    let rules = read("$this :p ?y OPTIONAL { ?y :p ?z }").unwrap().unwrap();
    assert!(rules.queries.len() == 1 && rules.unmade.is_empty());
    let error = read("$this :p ?y OPTIONAL { BIND (1 AS ?label) }").unwrap_err();
    assert!(error.to_string().contains("?label"), "{error}");
}
