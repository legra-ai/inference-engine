//! Runs that check data against shapes with constraints that are SPARQL queries.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
: sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] .
";
const COMPONENT: &str = ":Most a sh:ConstraintComponent ;
    sh:parameter [ sh:path :most ], [ sh:path :unit ; sh:optional true ] ;
    sh:validator [ sh:ask \"ASK { FILTER ($value <= $most) }\" ;
                   sh:message \"{$value} is more than {$most}.\" ] .
";

fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    folder
}
fn run(folder: &Path, args: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// The focus node, value, severity and message of each result, in order.
fn results(output: &Output) -> Vec<String> {
    let mut results = BTreeMap::<&str, BTreeMap<&str, String>>::new();
    for line in std::str::from_utf8(&output.stdout).unwrap().lines() {
        let Some((statement, _)) = line.rsplit_once(" <urn:uuid:") else {
            continue;
        };
        let mut parts = statement.splitn(3, ' ');
        let [subject, property, object] = [(); 3].map(|()| parts.next().unwrap());
        let name = property.trim_end_matches('>').rsplit(['#', '/']).next();
        let object = object
            .replace("http://e.org/", "")
            .replace("http://www.w3.org/ns/shacl#", "")
            .replace("^^<http://www.w3.org/2001/XMLSchema#integer>", "");
        let result = results.entry(subject).or_default();
        result.insert(name.unwrap(), object);
    }
    let mut lines: Vec<_> = results
        .values()
        .filter(|result| result.contains_key("focusNode"))
        .map(|result| {
            let names = ["focusNode", "value", "resultSeverity", "resultMessage"];
            names
                .map(|name| result.get(name).map_or("-", |text| text))
                .join(" ")
        })
        .collect();
    lines.sort_unstable();
    lines
}

#[test]
fn queries_check_nodes_and_values() {
    let shapes = format!(
        "{COMPONENT}:S sh:targetSubjectsOf :size ; sh:property [ sh:path :size ; :most 5 ] ;
           sh:sparql [ sh:prefixes : ; sh:severity sh:Warning ;
             sh:select \"SELECT $this ?value ?n WHERE {{ $this :next ?value . ?value :size ?n FILTER (?n > 7) }}\" ;
             sh:message \"{{$this}} is next to {{?value}} of size {{?n}}.\" ] ."
    );
    let data = ":a :size 3 ; :next :b, :c . :b :size 6 . :c :size 8, 9 .";
    let folder = folder(&[("data.ttl", data), ("shapes.ttl", &shapes)]);
    let expected = [
        // Each solution is a result, so that a value can be there twice.
        "<a> <c> <Warning> \"<a> is next to <c> of size 8.\"",
        "<a> <c> <Warning> \"<a> is next to <c> of size 9.\"",
        "<b> \"6\" <Violation> \"6 is more than 5.\"",
        "<c> \"8\" <Violation> \"8 is more than 5.\"",
        "<c> \"9\" <Violation> \"9 is more than 5.\"",
    ];
    for args in [
        "check data.ttl shapes.ttl",
        "check data.ttl --shapes shapes.ttl",
        "check data.ttl shapes.ttl --workers 1 --max-memory 1",
        "check data.ttl shapes.ttl --shapes-on inferred",
    ] {
        let output = run(folder.path(), args);
        assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
        assert_eq!(results(&output), expected, "{args}");
    }
}

#[test]
fn nested_shapes_can_have_queries() {
    let shapes = format!(
        "{COMPONENT}:Small sh:property [ sh:path :size ; :most 5 ] .
         :S sh:targetSubjectsOf :size ; sh:not :Small ; sh:message \"It is small.\" ."
    );
    let folder = folder(&[
        ("data.ttl", ":a :size 3 . :b :size 6 ."),
        ("shapes.ttl", &shapes),
    ]);
    let output = run(folder.path(), "check data.ttl shapes.ttl");
    assert_eq!(
        results(&output),
        ["<a> <a> <Violation> \"It is small.\""],
        "{}",
        errors(&output)
    );
}

#[test]
fn equal_nodes_have_each_others_statements() {
    let shapes = ":S sh:targetNode :a ; sh:sparql [ sh:prefixes : ; sh:message \"It is large.\" ;
        sh:select \"SELECT $this WHERE { $this :size ?n FILTER (?n > 5) }\" ] .";
    let data = ":a owl:sameAs :b . :b :size 6 .";
    let folder = folder(&[("data.ttl", data), ("shapes.ttl", shapes)]);
    let inferred = run(
        folder.path(),
        "check data.ttl shapes.ttl --shapes-on inferred",
    );
    assert_eq!(
        results(&inferred),
        ["<a> <a> <Violation> \"It is large.\""],
        "{}",
        errors(&inferred)
    );
    let stated = run(folder.path(), "check data.ttl shapes.ttl");
    assert_eq!(results(&stated), [""; 0], "{}", errors(&stated));
}

/// A query can say that there is no answer. Then a report would be of no use.
#[test]
fn a_query_that_fails_ends_a_check() {
    let shapes = ":S sh:targetSubjectsOf :size ; sh:sparql :Query .
        :Query sh:prefixes : ;
          sh:select \"SELECT $this ?failure WHERE { $this :size ?n BIND (?n > 5 AS ?failure) }\" .";
    let folder = folder(&[
        ("good.ttl", ":a :size 3 ."),
        ("bad.ttl", ":a :size 3 . :b :size 6 ."),
        ("shapes.ttl", shapes),
    ]);
    let reason = "SPARQL constraint <http://e.org/Query>: sh:select says with ?failure that it \
                  fails for <http://e.org/b>";
    for (args, status) in [
        ("check bad.ttl shapes.ttl", 2),
        ("check bad.ttl --shapes shapes.ttl", 2),
        // The status of any normal run that breaks off.
        ("bad.ttl --shapes shapes.ttl", 1),
    ] {
        let output = run(folder.path(), args);
        assert_eq!(output.status.code(), Some(status), "{args}");
        assert!(errors(&output).contains(reason), "{}", errors(&output));
    }
    let output = run(folder.path(), "bad.ttl shapes.ttl");
    assert_eq!(output.status.code(), Some(0), "{}", errors(&output));
    assert!(errors(&output).contains(reason), "{}", errors(&output));
    let found = results(&output);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("<Warning>"), "{found:?}");
    // It is a solution, whatever the value for the failure is.
    let output = run(folder.path(), "check good.ttl shapes.ttl");
    assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
}

#[test]
fn a_component_without_an_effect_is_reported() {
    let shapes = format!("{COMPONENT}:S sh:targetNode :a ; :unit \"cm\" .");
    let folder = folder(&[("shapes.ttl", &shapes)]);
    let output = run(folder.path(), "check shapes.ttl");
    assert_eq!(output.status.code(), Some(0), "{}", errors(&output));
    let message = "The constraint component <http://e.org/Most> has no effect for shape \
                   <http://e.org/S>, as there is no value for its parameter <http://e.org/most>.";
    assert!(errors(&output).contains(message), "{}", errors(&output));
    let message = message.replace("http://e.org/", "");
    assert_eq!(
        results(&output),
        [format!("<S> <Most> <Info> \"{message}\"")]
    );
}

#[test]
fn conditions_of_rules_can_have_queries() {
    let rules = ":S sh:targetSubjectsOf :size ; sh:rule [ a sh:TripleRule ;
          sh:subject sh:this ; sh:predicate :is ; sh:object :Large ; sh:condition [ sh:sparql [
            sh:prefixes : ; sh:select \"SELECT $this WHERE { $this :size ?n FILTER (?n < 5) }\"
          ] ] ] .";
    let folder = folder(&[
        ("data.ttl", ":a :size 3 . :b :size 6 ."),
        ("rules.ttl", rules),
    ]);
    let output = run(
        folder.path(),
        "data.ttl rules.ttl --emit inferred --no-metadata",
    );
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let large: Vec<_> = text
        .lines()
        .filter(|line| line.contains("<http://e.org/Large>") && !line.contains("rdf-s"))
        .collect();
    assert_eq!(
        large,
        ["<http://e.org/b> <http://e.org/is> <http://e.org/Large> ."],
        "{}",
        errors(&output)
    );
}
