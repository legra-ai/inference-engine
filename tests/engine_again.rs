//! An engine that runs many times gives each time what a new one gives.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader};
use inference_engine::{
    engine::{Collected, Engine, ResultSink, RuleSet, RunEnd, SameAs},
    reasoning::RuleBlock,
    sparql_rl::{self, ExecutableRuleSet, ParseOptions, RuleLimits},
};
use rdf_reasoning::{RdfSelectedDatatype, XsdDatatype};
use rdf_structural_model::Quad;
use std::num::{NonZeroU64, NonZeroUsize};

const PREFIXES: [(&str, &str); 4] = [
    ("rdf:", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("rdfs:", "http://www.w3.org/2000/01/rdf-schema#"),
    ("owl:", "http://www.w3.org/2002/07/owl#"),
    ("xsd:", "http://www.w3.org/2001/XMLSchema#"),
];
/// Graphs that need different rules: none, equality, lists, datatypes, and a contradiction.
const GRAPHS: [&str; 6] = [
    "",
    "<urn:a> rdf:type <urn:C>\n<urn:C> rdfs:subClassOf <urn:D>",
    "<urn:a> owl:sameAs <urn:b>\n<urn:a> <urn:p> <urn:c>\n<urn:b> rdf:type <urn:C>",
    "<urn:C> owl:intersectionOf _:l\n_:l rdf:first <urn:D>\n_:l rdf:rest _:m\n\
     _:m rdf:first <urn:E>\n_:m rdf:rest rdf:nil\n<urn:a> rdf:type <urn:D>\n\
     <urn:a> rdf:type <urn:E>",
    "<urn:p> rdfs:range xsd:integer\n<urn:a> <urn:p> \"01\"^^xsd:integer\n\
     <urn:a> <urn:q> \"abc\"^^xsd:integer",
    "<urn:C> owl:disjointWith <urn:D>\n<urn:a> rdf:type <urn:C>\n<urn:a> rdf:type <urn:D>\n\
     <urn:a> owl:sameAs <urn:b>\n<urn:a> owl:differentFrom <urn:b>",
];

fn quads(graph: &str) -> Vec<Quad> {
    let mut text = graph.to_owned();
    for (prefix, iri) in PREFIXES {
        for before in [" ", "^^", "\n"] {
            let short = format!("{before}{prefix}");
            let mut parts = text.split(&short);
            let mut long = parts.next().unwrap().to_owned();
            for part in parts {
                let end = part.find([' ', '\n']).unwrap_or(part.len());
                long += &format!("{before}<{iri}{}>{}", &part[..end], &part[end..]);
            }
            text = long;
        }
    }
    let lines = text.lines().map(|line| format!("{line} .\n"));
    Reader::new().quads(&lines.collect::<String>())
}
fn rules(text: &str) -> ExecutableRuleSet {
    let limits = RuleLimits::standard();
    let rules = sparql_rl::RuleSet::parse(text, &ParseOptions::default(), &limits).unwrap();
    rules.check(&limits).unwrap().executable(&limits).unwrap()
}
/// The end of a run, its facts and its findings.
async fn result(engine: &Engine, graph: &str) -> [Vec<String>; 3] {
    let mut found = Collected::default();
    let end = engine.run(Batches::new(&quads(graph), 2), &mut found).await;
    // Tasks deliver facts in any order.
    let mut facts: Vec<_> = found.facts.iter().map(|fact| format!("{fact:?}")).collect();
    facts.sort();
    let findings = found.findings.iter().map(|one| format!("{one:?}"));
    [vec![format!("{end:?}")], facts, findings.collect()]
}
/// Every kind of choice, made anew each time.
fn engines() -> Vec<(&'static str, Engine)> {
    let set = |set| Engine::new().rule_sets([set]);
    vec![
        ("owl2-rl", Engine::new()),
        ("rdfs", set(RuleSet::Rdfs)),
        ("subclass", set(RuleSet::Block(RuleBlock::RdfsSubclass))),
        ("equality", set(RuleSet::Block(RuleBlock::OwlEquality))),
        ("no named rules", Engine::new().rule_sets([])),
        (
            "rules",
            Engine::new().rules(rules(
                "PREFIX : <urn:> RULE { ?x :new ?y } WHERE { ?x a ?y NOT { ?x :p ?z } }",
            )),
        ),
        ("axioms", Engine::new().include_axioms()),
        ("findings", Engine::new().findings_only()),
    ]
}

#[tokio::test]
async fn later_runs_give_what_a_new_engine_gives() {
    for (place, (name, engine)) in engines().into_iter().enumerate() {
        for graph in GRAPHS.iter().chain(GRAPHS.iter().rev()) {
            let new = &engines()[place].1;
            let expected = result(new, graph).await;
            assert_eq!(result(&engine, graph).await, expected, "{name}: {graph}");
        }
    }
}
#[tokio::test]
async fn runs_at_the_same_time_give_the_same() {
    for (place, (name, engine)) in engines().into_iter().enumerate() {
        let engine = engine.workers(NonZeroUsize::new(2).unwrap());
        // The first use of the rules is among them.
        let [a, b, c, d, e, f] = GRAPHS.map(|graph| result(&engine, graph));
        let (a, b, c, d, e, f) = tokio::join!(a, b, c, d, e, f);
        for (graph, found) in GRAPHS.iter().zip([a, b, c, d, e, f]) {
            let expected = result(&engines()[place].1, graph).await;
            assert_eq!(found, expected, "{name}: {graph}");
        }
    }
}

/// Fails at the first facts.
struct Full;
impl ResultSink for Full {
    type Error = std::fmt::Error;
    async fn facts(&mut self, _: Vec<Quad>) -> Result<(), Self::Error> {
        Err(std::fmt::Error)
    }
    async fn finding(&mut self, _: inference_engine::engine::Finding) -> Result<(), Self::Error> {
        Err(std::fmt::Error)
    }
}
#[tokio::test]
async fn a_run_that_fails_or_ends_at_a_limit_leaves_nothing() {
    let two = NonZeroU64::new(2).unwrap();
    let engine = Engine::new();
    // They share what is prepared, and this one runs first.
    let limited = engine.clone().max_inferred(two);
    let statements = quads(GRAPHS[2]);
    let mut found = Collected::default();
    let end = limited.run(Batches::new(&statements, 9), &mut found).await;
    assert!(matches!(end, Ok(RunEnd::Limit(..))), "{end:?}");
    let failed = engine.run(Batches::new(&statements, 9), &mut Full).await;
    assert!(failed.is_err());
    for graph in GRAPHS {
        let expected = result(&Engine::new(), graph).await;
        assert_eq!(result(&engine, graph).await, expected, "{graph}");
        let expected = result(&Engine::new().max_inferred(two), graph).await;
        assert_eq!(result(&limited, graph).await[0], expected[0], "{graph}");
    }
}
#[tokio::test]
async fn a_clone_with_other_choices_has_the_rules_of_these() {
    type Change = fn(Engine) -> Engine;
    let changes: [(&str, Change); 6] = [
        ("sets", |engine| engine.rule_sets([RuleSet::Rdfs])),
        ("less", |engine| {
            engine.rule_sets([RuleSet::Block(RuleBlock::OwlRelational)])
        }),
        ("datatypes", |engine| {
            engine.ignore_datatypes([RdfSelectedDatatype::Xsd(XsdDatatype::Integer)])
        }),
        ("same", |engine| engine.same_as(SameAs::Expanded)),
        ("rules", |engine| {
            engine.rules(rules("RULE { ?x <urn:new> ?y } WHERE { ?x a ?y }"))
        }),
        ("axioms", Engine::include_axioms),
    ];
    let first = Engine::new();
    for graph in GRAPHS {
        result(&first, graph).await;
    }
    for (name, change) in changes {
        let clone = change(first.clone());
        for graph in GRAPHS {
            let expected = result(&change(Engine::new()), graph).await;
            assert_eq!(result(&clone, graph).await, expected, "{name}: {graph}");
            let expected = result(&Engine::new(), graph).await;
            assert_eq!(result(&first, graph).await, expected, "{name}: {graph}");
        }
    }
}
