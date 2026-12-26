//! What the shapes of a run see: what is stated, or also what is inferred.
#![cfg(feature = "cli")]
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";
const RDFS: &str = "[] sh:entailment <http://www.w3.org/ns/entailment/RDFS> .";
const OWL: &str = "[] sh:entailment <http://www.w3.org/ns/owl-profile/RL> .";
const DATA: &str = ":owner rdfs:range :Person . :house :owner :building . :building a :Building .";
const SHAPE: &str = ":S sh:targetSubjectsOf :owner ;
    sh:property [ sh:path :owner ; sh:class :Person ; sh:message \"no person\" ] .";
const SAID: &str = "the shapes see inferred facts too, as sh:entailment asks for it";

struct Case(TempDir);
impl Case {
    fn new(data: &str, shapes: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in [("data.ttl", data), ("shapes.ttl", shapes)] {
            std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
        }
        Self(folder)
    }
    fn run(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(self.0.path())
            .args(args.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// The exit status of a check with these arguments, and what it says.
    fn check(&self, args: &str) -> (i32, String) {
        let output = self.run(&format!("check {args}"));
        let said = String::from_utf8(output.stderr).unwrap();
        (output.status.code().unwrap(), said)
    }
}

#[test]
fn inference_can_hide_a_mistake() {
    let case = Case::new(DATA, SHAPE);
    for (args, status) in [
        ("", 1),
        ("--shapes-on stated", 1),
        ("--shapes-on inferred", 0),
        ("--shapes-on inferred --rules rdfs", 0),
        ("--shapes-on inferred --rules rdfs-core", 0),
        // These have no rule for the range of a property.
        ("--shapes-on inferred --rules owl-equality", 1),
        ("--shapes-on inferred --workers 1 --max-memory 1", 0),
    ] {
        for files in ["data.ttl shapes.ttl", "data.ttl --shapes shapes.ttl"] {
            let (found, said) = case.check(&format!("{files} {args}"));
            assert_eq!(found, status, "{args}: {said}");
            let seen = if args.contains("inferred") {
                "stated and inferred"
            } else {
                "stated"
            };
            let line = format!("checked against the {seen} facts");
            assert!(said.contains(&line), "{args}: {said}");
            assert!(!said.contains(SAID));
            // A normal run has the same report.
            let normal = case.run(&format!("{files} {args}"));
            assert!(normal.status.success());
            let text = String::from_utf8(normal.stdout).unwrap();
            assert_eq!(
                text.contains("shacl#ValidationResult>"),
                status == 1,
                "{args}"
            );
        }
    }
}

#[test]
fn a_shapes_graph_can_ask_for_inference() {
    for (entailment, args, status) in [
        (RDFS, "", 0),
        (RDFS, "--rules rdfs", 0),
        (RDFS, "--shapes-on inferred", 0),
        (OWL, "", 0),
        (OWL, "--rules owl2-rl", 0),
    ] {
        let case = Case::new(DATA, &format!("{SHAPE} {entailment}"));
        for files in ["data.ttl shapes.ttl", "data.ttl --shapes shapes.ttl"] {
            let (found, said) = case.check(&format!("{files} {args}"));
            assert_eq!(found, status, "{args}: {said}");
            let is_told = !args.contains("--shapes-on");
            assert_eq!(said.contains(SAID), is_told, "{said}");
            assert_eq!(case.check(&format!("{files} {args} --quiet")).1, "");
        }
    }
}

#[test]
fn shapes_are_not_used_without_the_inference_that_they_need() {
    for (entailment, args, reason) in [
        (
            RDFS,
            "--rules rdfs-core",
            "asks for RDFS, and the rules of this run are not that",
        ),
        (
            OWL,
            "--rules rdfs",
            "asks for OWL 2 RL, and the rules of this run are not that",
        ),
        (
            OWL,
            "--ignore-datatype xsd:integer",
            "asks for OWL 2 RL, and the rules of this run are not that",
        ),
        (
            RDFS,
            "--shapes-on stated",
            "asks for RDFS, and the shapes are to see only what is stated",
        ),
        (
            "[] sh:entailment <http://www.w3.org/ns/entailment/OWL-Direct> .",
            "",
            "sh:entailment is not supported yet",
        ),
    ] {
        let case = Case::new(DATA, &format!("{SHAPE} {entailment}"));
        for files in ["data.ttl shapes.ttl", "data.ttl --shapes shapes.ttl"] {
            let (status, said) = case.check(&format!("{files} {args}"));
            assert_eq!(status, 2, "{args}: {said}");
            assert!(said.contains(reason), "{said}");
        }
        // A normal run goes on, without the shapes among its inputs.
        let normal = case.run(&format!("data.ttl shapes.ttl {args}"));
        assert!(normal.status.success());
        let said = String::from_utf8(normal.stderr).unwrap();
        assert!(said.contains(reason), "{said}");
    }
}

/// Of equal terms, the inferred facts have only one.
#[test]
fn equal_terms_are_one_node() {
    let data = ":a owl:sameAs :b . :b owl:sameAs :c . :a :p :x . :c :q 1 . :x owl:sameAs :y .";
    for (shape, stated) in [
        (
            ":S sh:targetNode :b ; sh:property [ sh:path :p ; sh:minCount 1 ] .",
            1,
        ),
        (
            ":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:hasValue :y ] .",
            1,
        ),
        (
            ":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:in ( :y ) ] .",
            1,
        ),
        (
            ":S sh:targetSubjectsOf :p ; sh:property [ sh:path :q ; sh:minCount 1 ] .",
            1,
        ),
        (
            ":S sh:targetNode :c ; sh:property [ sh:path [ sh:alternativePath ( :p :r ) ] ; sh:minCount 1 ] .",
            1,
        ),
    ] {
        let case = Case::new(data, shape);
        assert_eq!(case.check("data.ttl shapes.ttl").0, stated, "{shape}");
        for same_as in ["", "--same-as compact", "--same-as expanded"] {
            let output = case.run(&format!(
                "data.ttl shapes.ttl --shapes-on inferred {same_as}"
            ));
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(!text.contains("shacl#ValidationResult>"), "{shape}");
        }
        assert_eq!(
            case.check("data.ttl shapes.ttl --shapes-on inferred").0,
            0,
            "{shape}"
        );
    }
}

/// What holds in every graph is not said about the data.
#[test]
fn axioms_are_no_data() {
    let shape = ":S sh:targetClass <http://www.w3.org/1999/02/22-rdf-syntax-ns#Property> ;
        sh:property [ sh:path rdfs:label ; sh:minCount 1 ] .";
    let case = Case::new(":a :p :b . :p rdfs:label \"P\" .", shape);
    let (status, said) = case.check("data.ttl --shapes shapes.ttl --shapes-on inferred");
    assert_eq!(status, 0, "{said}");
}

/// Shapes that see inferred facts find what they find in the output of a run.
#[test]
fn the_output_of_a_run_has_the_same_results() {
    let data = "
        :parent rdfs:domain :Person ; rdfs:range :Person ; rdfs:subPropertyOf :relative .
        :Person rdfs:subClassOf :Agent . :relative a owl:SymmetricProperty .
        :a :parent :b . :b :parent :c ; :name \"B\" . :c :name \"C\", \"D\" . :d a :Agent .";
    let shapes = ":S sh:targetClass :Agent ; sh:closed true ;
            sh:ignoredProperties ( <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> :parent ) ;
            sh:property [ sh:path :name ; sh:minCount 1 ; sh:maxCount 1 ] ,
                [ sh:path [ sh:oneOrMorePath :relative ] ; sh:maxCount 2 ; sh:node :T ] .
        :T sh:property [ sh:path :parent ; sh:minCount 1 ] .";
    let case = Case::new(data, shapes);
    let results = |output: &Output| {
        let text = std::str::from_utf8(&output.stderr).unwrap();
        let mut found: Vec<_> = text.lines().filter(|line| line.starts_with("- ")).collect();
        found.sort_unstable();
        found
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>()
    };
    let inferred = case.run("check data.ttl --shapes shapes.ttl --shapes-on inferred");
    let written = case.run("data.ttl --emit all --no-metadata -o all.nt");
    assert!(written.status.success());
    let stated = case.run("check all.nt --shapes shapes.ttl --rules rdfs-core");
    assert!(results(&inferred).len() > 5, "{inferred:?}");
    assert_eq!(results(&inferred), results(&stated));
    // The run says what the shapes saw.
    let text = String::from_utf8(inferred.stdout).unwrap();
    assert!(text.contains("<urn:inference-engine:shapes-on:inferred>"));
}

/// A rule can turn out to be wrong once more is known. The graph then has what follows without
/// it, and that is what the shapes see.
#[test]
fn a_graph_that_is_derived_again_is_checked_once() {
    let data = ":a :p :b . :q rdfs:domain :Known .";
    let shapes = ":S sh:targetNode :a ; sh:nodeKind sh:Literal ;
        sh:property [ sh:path :q ; sh:minCount 1 ] .";
    let case = Case::new(data, shapes);
    let rule = "PREFIX : <http://e.org/> RULE { ?x :q ?y } WHERE { ?x :p ?y NOT { ?x a :Known } }";
    std::fs::write(case.0.path().join("rule.srl"), rule).unwrap();
    let args = "data.ttl --shapes shapes.ttl --shapes-on inferred --rules rdfs --rules rule.srl";
    let (status, said) = case.check(args);
    assert_eq!(status, 1);
    let of_shapes: Vec<_> = said
        .lines()
        .filter(|line| line.contains(" of a shape: "))
        .collect();
    assert_eq!(of_shapes.len(), 2, "{said}");
    assert!(
        said.contains("<http://e.org/q>: There is no value."),
        "{said}"
    );
}
