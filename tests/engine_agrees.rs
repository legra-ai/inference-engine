//! The engine as a library finds and derives what the command does.
#![cfg(feature = "cli")]
mod consistency_support;
mod engine_support;
mod naive;
mod owl_support;
mod same_as_support;
use consistency_support::contradictions;
use engine_support::{Batches, Reader, Reported, command, written};
use inference_engine::engine::{
    Collected, Engine, FindingKind, HiddenTerms, ProblemKind, RuleSet, RunEnd, SameAs, Severity,
};
use rdf_structural_model::{GraphName, Quad, Subject};
use std::{
    collections::{BTreeSet, HashSet},
    num::NonZeroUsize,
    path::Path,
};

const VALUES: &str = r#"<urn:a> <urn:p> "abc"^^<http://www.w3.org/2001/XMLSchema#integer> .
<urn:b> <urn:q> "300"^^<http://www.w3.org/2001/XMLSchema#integer> <urn:g> .
<urn:q> <http://www.w3.org/2000/01/rdf-schema#range> <http://www.w3.org/2001/XMLSchema#byte> <urn:g> .
<urn:x> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2001/XMLSchema#byte> .
<urn:x> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2001/XMLSchema#string> .
_:n <http://www.w3.org/2002/07/owl#hasSelf> _:m _:g .
_:n <http://www.w3.org/2002/07/owl#sameAs> <urn:n> _:g .
_:n <urn:says> <<( _:m <urn:p> <<( _:m <urn:p> "1"^^<http://www.w3.org/2001/XMLSchema#int> )>> )>> _:g .
"#;
/// Statements that make terms equal without showing both, and a literal in a triple term.
const HIDDEN: &str = r#"<urn:mail> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2002/07/owl#InverseFunctionalProperty> .
<urn:a> <urn:mail> <urn:v> .
<urn:b> <urn:mail> <urn:v> .
<urn:a> <http://www.w3.org/2002/07/owl#differentFrom> <urn:b> .
<urn:a> <urn:says> <<( <urn:x> <urn:p> "old"^^<http://www.w3.org/2001/XMLSchema#integer> )>> .
"#;
const RULES: [&str; 4] = ["owl2-rl", "rdfs", "owl-equality", "owl-consistency"];

fn engine(rules: &str) -> Engine {
    Engine::new().rule_sets([rules.parse::<RuleSet>().unwrap()])
}
async fn run(engine: &Engine, quads: &[Quad], size: usize) -> (RunEnd, Collected) {
    let mut results = Collected::default();
    let end = engine.run(Batches::new(quads, size), &mut results).await;
    (end.unwrap(), results)
}

/// Compare one input with the command, and return the kinds of the findings.
async fn compare(directory: &Path, text: &str) -> BTreeSet<String> {
    std::fs::write(directory.join("d.nq"), text).unwrap();
    let reader = Reader::new();
    let quads = reader.quads(text);
    let stated: HashSet<_> = quads.iter().cloned().collect();
    let mut kinds = BTreeSet::new();
    for rules in RULES {
        let options = ["--rules", rules, "d.nq"];
        let checked = command(directory, &[&["check"], &options[..]].concat());
        let expected = Reported::all(&written(&checked), &reader);
        let inferred = ["-q", "--no-metadata", "--emit", "inferred"];
        let inferred = command(directory, &[&inferred, &options[..]].concat());
        let inferred: HashSet<_> = reader.quads(&written(&inferred)).into_iter().collect();

        for (engine, size) in [
            (engine(rules).workers(NonZeroUsize::MIN), 1),
            (engine(rules), 1_000),
            // The least memory that there is.
            (
                engine(rules)
                    .memory(1)
                    .workers(NonZeroUsize::new(3).unwrap()),
                7,
            ),
        ] {
            let (end, results) = run(&engine, &quads, size).await;
            let found: Vec<_> = results.findings.iter().map(Reported::from).collect();
            assert_eq!(found, expected, "{rules} {size}");
            let facts: HashSet<_> = results.facts.iter().cloned().collect();
            assert_eq!(facts.len(), results.facts.len(), "a fact comes twice");
            assert_eq!(facts, inferred, "{rules} {size}");

            assert!(matches!(end, RunEnd::Complete(_)));
            assert_eq!(end.is_clean(), checked.status.success());
            let counts = end.counts();
            assert_eq!(counts.statements, stated.len() as u64);
            assert_eq!(counts.facts, facts.len() as u64);
            let count = |severity| {
                let findings = results.findings.iter();
                findings.filter(|f| f.kind.severity() == severity).count() as u64
            };
            assert_eq!(counts.violations, count(Severity::Violation));
            assert_eq!(counts.information, count(Severity::Information));

            for finding in &results.findings {
                kinds.insert(finding.kind.iri().to_owned());
                let Some(statement) = &finding.statement else {
                    continue;
                };
                let quad = Quad::new(statement.triple.clone(), finding.graph.clone());
                assert_eq!(statement.is_stated, stated.contains(&quad), "{finding:?}");
                let [subject, value] = [&finding.focus, finding.value.as_ref().unwrap()];
                let subject = Subject::try_from(subject.clone()).unwrap();
                assert_eq!(subject, *statement.triple.subject());
                assert_eq!(value, statement.triple.object());
            }
            if size == 7 {
                let (_, only) = run(&engine.findings_only(), &quads, size).await;
                assert!(only.facts.is_empty());
                assert_eq!(only.findings, results.findings);
            }
        }
    }
    kinds
}

#[tokio::test]
async fn a_run_has_the_facts_and_the_findings_of_the_command() {
    let directory = tempfile::tempdir().unwrap();
    let mut kinds = compare(directory.path(), VALUES).await;
    for seed in 0..2 {
        let graph = contradictions(seed).text() + VALUES;
        kinds.extend(compare(directory.path(), &graph).await);
    }
    assert!(kinds.len() >= 7, "{kinds:?}");
}

#[tokio::test]
async fn terms_that_a_statement_hides_are_values_of_the_finding() {
    let directory = tempfile::tempdir().unwrap();
    let kinds = compare(directory.path(), HIDDEN).await;
    // The rules of RDFS and of consistency do not use the property, which is a finding too.
    let expected = [
        ProblemKind::IllTypedLiteral.iri(),
        ProblemKind::EqualButStatedDifferent.iri(),
        FindingKind::WithoutEffect.iri(),
    ];
    assert_eq!(kinds, expected.map(str::to_owned).into());
    let reader = Reader::new();
    let (_, results) = run(&engine("owl2-rl"), &reader.quads(HIDDEN), 9).await;
    let hidden: Vec<_> = results.findings.iter().map(|f| f.hidden.clone()).collect();
    let [a, b] = ["<urn:a>", "<urn:b>"].map(|name| reader.term(name));
    let old = reader.term("\"old\"^^<http://www.w3.org/2001/XMLSchema#integer>");
    let expected = [HiddenTerms::Literal(old), HiddenTerms::Equal([a, b])];
    assert_eq!(hidden, expected.map(Some));
}

#[tokio::test]
async fn a_run_without_statements_has_what_holds_in_every_graph() {
    let (end, results) = run(&Engine::new(), &[], 1).await;
    assert!(end.is_clean() && results.facts.is_empty() && results.findings.is_empty());
    let (_, results) = run(&Engine::new().include_axioms(), &[], 1).await;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("d.nq"), "").unwrap();
    let options = ["-q", "--no-metadata", "--include-axioms", "d.nq"];
    let expected = written(&command(directory.path(), &options));
    assert_eq!(results.facts.len(), expected.lines().count());
    assert!(
        results
            .facts
            .iter()
            .all(|f| *f.graph() == GraphName::Default)
    );
}

#[tokio::test]
async fn equal_terms_are_as_the_caller_wants() {
    let same =
        "<urn:a> <http://www.w3.org/2002/07/owl#sameAs> <urn:b> .\n<urn:a> <urn:p> <urn:c> .\n";
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("d.nq"), same).unwrap();
    let reader = Reader::new();
    for (name, same_as) in [
        ("linked", SameAs::Linked),
        ("compact", SameAs::Compact),
        ("expanded", SameAs::Expanded),
    ] {
        let options = [
            "-q",
            "--no-metadata",
            "--emit",
            "inferred",
            "--same-as",
            name,
            "d.nq",
        ];
        let expected = reader.quads(&written(&command(directory.path(), &options)));
        let (_, results) = run(&Engine::new().same_as(same_as), &reader.quads(same), 1).await;
        let [found, expected]: [HashSet<_>; 2] =
            [results.facts, expected].map(|facts| facts.into_iter().collect());
        assert_eq!(found, expected, "{name}");
    }
}
