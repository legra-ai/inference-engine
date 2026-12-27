//! The engine as a library leaves expected and temporary facts of SHACL rules out.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader};
use inference_engine::engine::{Collected, Engine, EngineError, FindingKind, RuleSet, RunEnd};
use rdf_structural_model::Quad;
use std::{collections::BTreeSet, convert::Infallible};

const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const REIFIES: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies>";
const SH: &str = "http://www.w3.org/ns/shacl#";

fn rule(name: &str, query: &str) -> String {
    format!("<urn:{name}> {TYPE} <{SH}SPARQLRule> .\n<urn:{name}> <{SH}construct> \"{query}\" .\n")
}
/// The text of a node is expected, a step from it is temporary, and both have a consequence.
fn rules() -> String {
    let shape = format!(
        "<urn:S> <{SH}targetClass> <urn:C> .\n<urn:S> <{SH}property> _:text .\n\
         _:text <{SH}path> <urn:text> .\n_:text <{SH}values> _:call .\n\
         _:call <http://www.w3.org/ns/sparql#str> _:name .\n\
         _:name <http://www.w3.org/ns/shacl-node-expr#pathValues> <urn:name> .\n\
         <urn:Text> <{SH}expectedPredicate> <urn:text> .\n"
    );
    let text = "CONSTRUCT { ?x <urn:saw> ?y } { ?x <urn:text> ?y }";
    let step = format!(
        "CONSTRUCT {{ ?x <urn:step> ?x . _:r {REIFIES} <<( ?x <urn:step> ?x )>> . \
         _:r <{SH}tempTriple> true }} {{ ?x <urn:name> ?y }}"
    );
    let done = "CONSTRUCT { ?x <urn:done> ?y } { ?x <urn:step> ?y }";
    [
        shape,
        rule("Text", text),
        rule("Step", &step),
        rule("Done", done),
    ]
    .concat()
}
type Ended = Result<RunEnd, EngineError<Infallible, Infallible>>;
async fn run(engine: &Engine, quads: &[Quad]) -> (Ended, Collected) {
    let mut results = Collected::default();
    let end = engine.run(Batches::new(quads, 5), &mut results).await;
    (end, results)
}
fn engine(rules: &[RuleSet]) -> Engine {
    Engine::new().rule_sets(rules.iter().copied())
}
fn own(quads: &[Quad]) -> BTreeSet<(String, String)> {
    let rows = quads.iter().map(|quad| {
        let predicate = quad.triple().predicate().to_string();
        (predicate, format!("{:?}", quad.graph()))
    });
    rows.filter(|(predicate, _)| predicate.starts_with("urn:"))
        .collect()
}

#[tokio::test]
async fn each_graph_has_only_what_stays() {
    let reader = Reader::new();
    let data = format!(
        "<urn:a> {TYPE} <urn:C> .\n<urn:a> <urn:name> <urn:b> .\n\
         <urn:c> {TYPE} <urn:C> <urn:g> .\n<urn:c> <urn:name> \"d\" <urn:g> .\n\
         <urn:e> <urn:other> <urn:f> <urn:h> .\n"
    );
    let quads = reader.quads(&[data, rules()].concat());
    for sets in [&[][..], &[RuleSet::Rdfs], &[RuleSet::Owl2Rl]] {
        for workers in [1, 4] {
            let engine = engine(sets).workers(workers.try_into().unwrap());
            let (end, results) = run(&engine, &quads).await;
            let end = end.unwrap();
            // No validation can use `sh:values` yet, and nothing else is to be said.
            let mut findings = results.findings.iter();
            assert!(findings.all(|finding| finding.kind == FindingKind::UnusedShapes));
            let found = own(&results.facts);
            let names: Vec<_> = found.iter().map(|(name, _)| name.as_str()).collect();
            // Two facts in each of two graphs.
            assert_eq!(names, ["urn:done", "urn:done", "urn:saw", "urn:saw"]);
            if sets.is_empty() {
                assert_eq!(results.facts.len(), 4, "{:?}", results.facts);
                assert_eq!(end.counts().facts, 4);
            }
        }
    }
}

#[tokio::test]
async fn a_check_does_not_mention_them() {
    let reader = Reader::new();
    let data = format!(
        "<urn:a> {TYPE} <urn:C> .\n<urn:a> <urn:name> <urn:b> .\n\
         <urn:G> <{SH}entailment> <{SH}RulesEntailment> .\n\
         <urn:step> <http://www.w3.org/2002/07/owl#propertyDisjointWith> <urn:never> .\n\
         <urn:a> <urn:never> <urn:a> .\n"
    );
    let step = rules().split_once("<urn:Step>").unwrap().1.to_owned();
    let quads = reader.quads(&format!("{data}<urn:Step>{step}"));
    let (end, results) = run(&engine(&[RuleSet::Owl2Rl]).findings_only(), &quads).await;
    assert!(end.unwrap().is_clean(), "{:?}", results.findings);
    // Without the mark, the same fact is a contradiction.
    let kept = step.replace("tempTriple", "other");
    let quads = reader.quads(&format!("{data}<urn:Step>{kept}"));
    let (end, results) = run(&engine(&[RuleSet::Owl2Rl]).findings_only(), &quads).await;
    assert!(!end.unwrap().is_clean());
    let mut kinds = results.findings.iter().map(|finding| &finding.kind);
    assert!(kinds.any(|kind| matches!(kind, FindingKind::Problem(_))));
}

#[tokio::test]
async fn a_function_without_a_result_is_an_error() {
    let reader = Reader::new();
    let data = format!(
        "<urn:a> {TYPE} <urn:C> <urn:g> .\n<urn:a> <urn:name> \"b\" <urn:g> .\n\
         <urn:a> <urn:name> \"c\" <urn:g> .\n"
    );
    let quads = reader.quads(&[data, rules()].concat());
    for sets in [&[][..], &[RuleSet::Rdfs]] {
        let (end, _) = run(&engine(sets), &quads).await;
        let message = end.unwrap_err().to_string();
        for part in ["http://www.w3.org/ns/sparql#str", "<urn:a>", "<urn:g>"] {
            assert!(message.contains(part), "{message}");
        }
    }
}

/// `<urn:a>` has no `<urn:K>` at first, and RDFS then finds that it has.
fn contradicted() -> String {
    let not = "CONSTRUCT { ?x <urn:q> ?y } { ?x <urn:p> ?y FILTER NOT EXISTS { ?x a <urn:K> } }";
    let data = "<urn:a> <urn:p> <urn:b> .\n<urn:a> <urn:name> <urn:c> .\n\
        <urn:q> <http://www.w3.org/2000/01/rdf-schema#domain> <urn:K> .\n";
    rule("Not", not) + data
}
fn ordered(rules: &[&str]) -> String {
    let start =
        format!("<urn:Set> {TYPE} <{SH}RuleSet> .\n<urn:Set> <{SH}ruleProcessor> \"SRL\" .\n");
    let of = |rule: &&str| format!("<urn:Set> <{SH}hasRule> <urn:{rule}> .\n");
    start + &rules.iter().map(of).collect::<String>()
}
/// The predicates of the facts about `<urn:a>`, and whether there is a finding of this kind.
async fn found(text: &str, kind: FindingKind) -> (BTreeSet<String>, bool) {
    let quads = Reader::new().quads(text);
    let (end, results) = run(&engine(&[RuleSet::Rdfs]), &quads).await;
    assert!(matches!(end, Ok(RunEnd::Complete(_))), "{end:?}");
    let names = own(&results.facts).into_iter().map(|(name, _)| name);
    let has_kind = results.findings.iter().any(|finding| finding.kind == kind);
    (names.collect(), has_kind)
}

#[tokio::test]
async fn a_contradicted_not_lets_no_temporary_fact_through() {
    let set = |all: &[&str]| {
        all.iter()
            .map(|one| (*one).to_owned())
            .collect::<BTreeSet<_>>()
    };
    let step = rules().split_once("<urn:Step>").unwrap().1.to_owned();
    let step = format!("<urn:Step>{step}");
    // In the order of SHACL a conclusion stays, whatever becomes of its `NOT`.
    let text = contradicted() + &step;
    let expected = (set(&["urn:done", "urn:q"]), false);
    assert_eq!(found(&text, FindingKind::OverturnedRule).await, expected);
    // Other rules cannot join a rule set that gives up such conclusions, so none runs.
    let text = contradicted() + &step + &ordered(&["Not"]);
    let nothing = (set(&[]), true);
    assert_eq!(found(&text, FindingKind::UnusedRules).await, nothing);
    // Nor can they be in it.
    let text = contradicted() + &step + &ordered(&["Not", "Step", "Done"]);
    assert_eq!(found(&text, FindingKind::UnusedRules).await, nothing);
    // Such a rule set has no temporary facts. A mark that it finds in the data is one more
    // fact, and goes with all others when the graph is derived again without the rules.
    let step = step.replace(&format!("<{SH}tempTriple>"), "?mark");
    let step = step.replace(
        "{ ?x <urn:name> ?y }",
        "{ GRAPH <urn:graph:base> { ?x <urn:name> ?y . ?mark <urn:is> <urn:mark> } }",
    );
    let mark = format!("<{SH}tempTriple> <urn:is> <urn:mark> .\n");
    let text = contradicted() + &step + &mark + &ordered(&["Not", "Step", "Done"]);
    assert_eq!(found(&text, FindingKind::OverturnedRule).await, nothing);
}
