//! Shapes that others refer to and that nothing is stated about (ADR 0028).
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader, command, written};
use inference_engine::engine::{Collected, Engine, FindingDetails, FindingKind, RuleSet, RunEnd};
use rdf_structural_model::Term;

const PREFIXES: &str = "@prefix : <http://example.org/> .
@prefix more: <http://example.org/more#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";
const NOTHING: &str = "about which the shapes graph says nothing";

/// The exit status of a check, its report and its messages.
fn check(turtle: &str) -> (i32, String, String) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("d.ttl"), format!("{PREFIXES}{turtle}")).unwrap();
    let output = command(folder.path(), &["check", "--rules", "none", "d.ttl"]);
    let errors = String::from_utf8(output.stderr).unwrap();
    let report = String::from_utf8(output.stdout).unwrap();
    (output.status.code().unwrap(), report, errors)
}
fn conforms(report: &str) -> bool {
    report.contains("<http://www.w3.org/ns/shacl#conforms> \"true\"")
}

/// The vocabulary DASH has such a shape. It says nothing about most data.
#[test]
fn a_missing_property_shape_matters_once_a_node_needs_it() {
    let shapes = ":Script a sh:NodeShape, rdfs:Class ; sh:property more:exports .
        :S sh:targetNode :a ; sh:nodeKind sh:IRI . ";
    let (status, report, errors) = check(shapes);
    assert_eq!(status, 0, "{errors}");
    assert!(conforms(&report), "{report}");
    for text in [&report, &errors] {
        assert_eq!(text.matches(NOTHING).count(), 1, "{text}");
        assert!(text.contains("The name may be misspelled, or a vocabulary is missing."));
    }
    let name = "<http://example.org/more#exports>";
    assert!(report.contains(&format!("<http://www.w3.org/ns/shacl#value> {name}")));

    let nested = ":T sh:targetNode :b ; sh:property [ sh:path :p ; sh:node :Script ] . :b :p :c .";
    for (more, node) in [
        (":c a :Script .", "c"),
        (nested, "c"),
        (":c sh:shape :Script .", "c"),
    ] {
        let (status, _, errors) = check(&format!("{shapes}{more}"));
        assert_eq!(status, 2, "{more}: {errors}");
        let told = format!(
            "shape <http://example.org/Script>: sh:property names {name}, {NOTHING}, so \
             <http://example.org/{node}> cannot be checked."
        );
        assert!(errors.contains(&told), "{more}: {errors}");
    }
}

/// The facts that a run without other rules adds to its input, or why it fails.
fn infer(turtle: &str) -> Result<String, String> {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("d.ttl"), format!("{PREFIXES}{turtle}")).unwrap();
    let output = command(folder.path(), &["--rules", "none", "d.ttl"]);
    let errors = String::from_utf8(output.stderr).unwrap();
    match output.status.success() {
        true => Ok(String::from_utf8(output.stdout).unwrap()),
        false => Err(errors),
    }
}
/// A rule with a condition, for `:a` and `:b`.
fn rule(condition: &str) -> String {
    format!(
        ":S sh:targetNode :a, :b ; sh:rule [ a sh:TripleRule ; sh:condition {condition} ;
            sh:subject sh:this ; sh:predicate :is ; sh:object :good ] . :a :p :b . "
    )
}

/// Conditions and targets are looked at before the results, each in a way of its own.
#[test]
fn a_condition_needs_the_missing_property_shape_too() {
    let incomplete = ":Script sh:property more:exports . ";
    let told = "shape <http://example.org/Script>: sh:property names";
    for (more, asks) in [
        (
            ":S sh:targetNode :a ; sh:condition :Script ; sh:nodeKind sh:IRI .",
            "a shape",
        ),
        (
            ":S sh:targetWhere :Script ; sh:nodeKind sh:IRI . :a :p :b .",
            "a target",
        ),
    ] {
        let (status, _, errors) = check(&format!("{incomplete}{more}"));
        assert_eq!(status, 2, "{asks}: {errors}");
        assert!(errors.contains(told), "{asks}: {errors}");
    }
    let errors = infer(&format!("{incomplete}{}", rule(":Script"))).unwrap_err();
    assert!(errors.contains(told), "{errors}");
}

/// A name that is wrong there does not leave out nodes but takes all.
#[test]
fn a_missing_condition_leaves_out_no_node() {
    let shapes = ":S sh:targetWhere :M ; sh:nodeKind sh:Literal . :a :p :b .";
    let (status, report, errors) = check(shapes);
    assert_eq!(status, 1, "{errors}");
    for node in ["a", "b"] {
        let focus = format!("#focusNode> <http://example.org/{node}>");
        assert!(report.contains(&focus), "{node}: {report}");
    }
    assert!(
        errors.contains("so this shape is for all nodes of the data"),
        "{errors}"
    );

    let shapes = ":S sh:targetNode :a ; sh:condition :M ; sh:nodeKind sh:Literal .";
    let (status, _, errors) = check(shapes);
    assert_eq!(status, 1, "{errors}");
    assert!(
        errors.contains("so this condition leaves out no node"),
        "{errors}"
    );

    // A rule would infer facts about all nodes, so it is not used, and the report says why.
    let facts = infer(&rule(":M")).unwrap();
    assert!(
        !facts.contains("<http://example.org/a> <http://example.org/is>"),
        "{facts}"
    );
    assert!(
        facts.contains("No SHACL rule of the input was used"),
        "{facts}"
    );
    assert!(!facts.contains("leaves out no node"), "{facts}");
    let facts = infer(&format!("{} :M sh:nodeKind sh:IRI .", rule(":M"))).unwrap();
    for node in ["a", "b"] {
        let fact = format!("<http://example.org/{node}> <http://example.org/is>");
        assert!(facts.contains(&fact), "{node}: {facts}");
    }
}

#[test]
fn a_statement_that_is_off_for_some_nodes_is_needed_for_all() {
    let shapes = ":S sh:targetNode :a ; sh:nodeKind sh:IRI ; sh:property :M . :a :off true .
        [] rdf:reifies <<( :S sh:property :M )>> ;
            sh:deactivated [ <http://www.w3.org/ns/shacl-node-expr#pathValues> :off ] .";
    let (status, _, errors) = check(shapes);
    assert_eq!(status, 2, "{errors}");
    assert!(errors.contains(NOTHING), "{errors}");
}

#[test]
fn an_import_that_is_not_there_is_the_likely_reason() {
    let shapes = ":S sh:targetNode :a ; sh:node more:Shape .
        :O owl:imports <http://example.org/more>, <http://example.org/other> . ";
    let told = "It may be in <http://example.org/more>, which is imported and was not loaded.";
    let (status, report, _) = check(shapes);
    assert_eq!(status, 0);
    assert!(report.contains(told), "{report}");
    // It is there, so the name is likely to be wrong.
    let loaded = "<http://example.org/more> rdfs:label \"More\" .";
    let (_, report, _) = check(&format!("{shapes}{loaded}"));
    assert!(
        !report.contains(told) && report.contains("misspelled"),
        "{report}"
    );
}

/// For SHACL it is a shape without constraints, so that the result does not change.
#[test]
fn any_reference_to_a_missing_shape_has_a_note() {
    for reference in [
        "sh:node :M",
        "sh:and ( :M )",
        "sh:or ( [ sh:nodeKind sh:Literal ] :M )",
        "sh:xone ( [ sh:nodeKind sh:Literal ] :M )",
        "sh:property [ sh:path :p ; sh:someValue :M ]",
        "sh:property [ sh:path :p ; sh:qualifiedValueShape :M ; sh:qualifiedMinCount 1 ]",
    ] {
        let shapes = format!(":S sh:targetNode :a ; {reference} . :a :p :b .");
        let (status, report, errors) = check(&shapes);
        assert_eq!(status, 0, "{reference}: {errors}");
        assert!(conforms(&report), "{reference}: {report}");
        assert_eq!(report.matches(NOTHING).count(), 1, "{reference}: {report}");
        assert!(report.contains("Every node conforms to it"), "{reference}");
        // Any statement will do, also in another graph.
        let (_, report, _) = check(&format!("{shapes} :M rdfs:label \"M\" ."));
        assert!(!report.contains(NOTHING), "{reference}: {report}");
    }
    let (status, report, _) = check(":S sh:targetNode :a ; sh:not :M .");
    assert_eq!((status, report.matches(NOTHING).count()), (1, 1));
}

#[test]
fn what_cannot_wait_is_refused_at_once() {
    let reason = "sh:property needs a shape with sh:path";
    for shapes in [
        // Somebody describes it, and not as a property shape.
        ":S sh:property :T . :T rdfs:label \"T\" .",
        // Nobody else can describe a blank node.
        ":S sh:property [] .",
        // Any class can allow properties, whether or not a node reaches the shape.
        ":S sh:property more:exports . :T sh:targetNode :a ; sh:closed sh:ByTypes .",
    ] {
        let (status, _, errors) = check(shapes);
        assert_eq!(status, 2, "{shapes}: {errors}");
        assert!(errors.contains(reason), "{shapes}: {errors}");
    }
}

#[test]
fn a_deactivated_reference_needs_nothing() {
    let shapes = ":S sh:targetNode :a ; sh:nodeKind sh:IRI ; sh:property :M .
        [] rdf:reifies <<( :S sh:property :M )>> ; sh:deactivated true .";
    let (status, report, errors) = check(shapes);
    assert_eq!(status, 0, "{errors}");
    assert!(!report.contains(NOTHING), "{report}");
}

/// Whether such a shape decides depends on those next to it, of which one is missing.
#[test]
fn a_missing_sibling_matters_too() {
    let shapes = ":Parent sh:property :Q, :M .
        :Q sh:path :p ; sh:qualifiedValueShape [ sh:nodeKind sh:IRI ] ; sh:qualifiedMinCount 1 ;
            sh:qualifiedValueShapesDisjoint true ; sh:targetNode :a . :a :p :b .";
    let (status, _, errors) = check(shapes);
    assert_eq!(status, 2, "{errors}");
    assert!(errors.contains(NOTHING), "{errors}");
}

#[tokio::test]
async fn the_library_tells_it_too() {
    let folder = tempfile::tempdir().unwrap();
    let text = format!("{PREFIXES}:S sh:property :M ; sh:nodeKind sh:IRI . :a :p :b .");
    std::fs::write(folder.path().join("d.ttl"), text).unwrap();
    let copy = [
        "--rules",
        "none",
        "--no-metadata",
        "--emit",
        "asserted",
        "d.ttl",
    ];
    let quads = Reader::new().quads(&written(&command(folder.path(), &copy)));
    let engine = || {
        Engine::new()
            .rule_sets(Vec::<RuleSet>::new())
            .findings_only()
    };
    let mut results = Collected::default();
    let end = engine().run(Batches::new(&quads, 2), &mut results).await;
    assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
    let [finding] = &results.findings[..] else {
        panic!("{:?}", results.findings);
    };
    assert_eq!(finding.kind, FindingKind::WithoutEffect);
    assert!(matches!(finding.details, FindingDetails::IgnoredProperty));
    let missing = "http://example.org/M".parse().unwrap();
    assert_eq!(finding.value, Some(Term::iri(missing)));
}
