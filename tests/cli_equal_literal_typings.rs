//! Which datatypes a literal is in depends on its value, and not on which of the literals with
//! that value stands for the others.
#![cfg(feature = "cli")]
use std::process::{Command, Stdio};

/// Two conditions of rules that nothing in the data meets.
fn asks(number: &str) -> String {
    format!("RULE {{ ?x :asked :b }} WHERE {{ ?x :none {number} }}")
}
const LESS: &str = "RULE { ?x :q ?y } WHERE { ?x :n ?z SET(?y := ?z - 1) }";
/// Whoever has a `:q` in this datatype is in `:R`.
fn some_in(datatype: &str) -> String {
    format!(":R a owl:Restriction ; owl:onProperty :q ; owl:someValuesFrom xsd:{datatype} .")
}
const TURTLE: &str = "@prefix : <http://example.org/> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n";
const MEMBER: &str = "<http://example.org/a> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                      <http://example.org/R> .";

/// Runs with one worker, with several, and with little memory.
const MACHINES: [&str; 3] = ["--workers 1", "--workers 8", "--workers 8 --max-memory 1"];

/// The facts, and whether a value was outside a datatype. Both ways to run agree about that.
#[track_caller]
fn run(
    data: &str,
    files: &[(&str, &str)],
    arguments: &str,
    machines: &[&str],
) -> (Vec<String>, bool) {
    let mut all = vec![("d.ttl", data)];
    all.extend(files);
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in all {
        let prefixes = if name.ends_with(".srl") {
            "PREFIX : <http://example.org/>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n"
        } else {
            TURTLE
        };
        std::fs::write(folder.path().join(name), format!("{prefixes}{text}")).unwrap();
    }
    let mut found = Vec::new();
    for machine in machines {
        let run = |more: &str| {
            let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
                .current_dir(folder.path())
                .args(format!("d.ttl --no-metadata {machine} {arguments}{more}").split(' '))
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let errors = String::from_utf8(output.stderr).unwrap();
            (output.status.code(), output.stdout, errors)
        };
        let (status, facts, notes) = run("");
        assert_ne!(status, Some(2), "{notes}");
        let is_outside = notes.contains("Value outside its datatype");
        let (status, _, errors) = run(" --strict");
        let is_refused = errors.contains("does not contain its value");
        assert_eq!(status, Some(i32::from(is_refused)), "{errors}");
        assert_eq!(
            is_outside, is_refused,
            "{data} {arguments}: {notes}{errors}"
        );
        let facts = String::from_utf8(facts).unwrap();
        let mut facts: Vec<_> = facts.lines().map(str::to_owned).collect();
        facts.sort();
        found.push((facts, is_outside));
    }
    assert!(found.windows(2).all(|two| two[0] == two[1]), "{data}");
    found.swap_remove(0)
}
/// Whether `:a` is in `:R`, and whether a value is outside a datatype.
#[track_caller]
fn assert_member(data: &str, rules: &str, more: &str, expected: (bool, bool)) {
    let arguments = format!("--emit inferred --rules owl2-rl,r.srl{more}");
    let (facts, is_outside) = run(data, &[("r.srl", rules)], &arguments, &MACHINES[1..2]);
    let found = (facts.iter().any(|fact| fact == MEMBER), is_outside);
    assert_eq!(found, expected, "{data} {rules}{more}");
}

#[test]
fn a_literal_of_a_condition_takes_no_datatype_from_its_equals() {
    // The value and one with the same value, and datatypes with that value.
    for (stated, asked, datatypes) in [
        (
            "1",
            "1.0",
            &["integer", "decimal", "byte", "nonNegativeInteger"][..],
        ),
        ("1", "01", &["integer", "decimal"]),
        ("1.0", "1", &["integer", "decimal"]),
        ("1.5", "1.50", &["decimal"]),
        ("true", "\"1\"^^xsd:boolean", &["boolean"]),
        ("1", "\"1\"^^xsd:byte", &["integer", "decimal"]),
    ] {
        for datatype in datatypes {
            let data = format!(":a :q {stated} . {}", some_in(datatype));
            assert_member(&data, &asks(asked), "", (true, false));
        }
    }
    // The same on other machines.
    let data = format!(":a :q 1 . {}", some_in("integer"));
    let arguments = "--emit inferred --rules owl2-rl,r.srl";
    let (facts, is_outside) = run(&data, &[("r.srl", &asks("1.0"))], arguments, &MACHINES);
    assert!(!is_outside && facts.iter().any(|fact| fact == MEMBER));
    // A rule that adds the value.
    let adds = format!("{} RULE {{ ?x :q 1 }} WHERE {{ ?x a :C }}", asks("1.0"));
    let data = format!(":a a :C . {}", some_in("integer"));
    assert_member(&data, &adds, "", (true, false));
}
#[test]
fn a_calculated_value_is_in_the_datatypes_of_the_value() {
    for other in ["1.0", "01"] {
        let data = format!(":a :n 2 ; :m {other} . {}", some_in("integer"));
        assert_member(&data, LESS, "", (true, false));
        let asked = format!("{LESS} {}", asks(other));
        assert_member(&data, &asked, "", (true, false));
    }
}
#[test]
fn a_value_that_a_datatype_lacks_is_found_whatever_stands_for_it() {
    for (stated, asked, range) in [
        ("1.5", "1.50", "integer"),
        ("1.50", "1.5", "integer"),
        ("1", "1.0", "string"),
        ("-1", "-1.0", "nonNegativeInteger"),
        ("300", "300.0", "byte"),
        ("\"1\"^^xsd:float", "1.0", "decimal"),
    ] {
        let data = format!(":a :q {stated} . :q rdfs:range xsd:{range} .");
        for asked in [asked, "7"] {
            assert_member(&data, &asks(asked), "", (false, true));
        }
    }
    // A name that stands for the number is in a datatype without it.
    let data = ":a :q 1 . :x owl:sameAs 1 ; a xsd:string .";
    assert_member(data, &asks("1.0"), "", (false, true));
}
#[test]
fn the_policy_tells_which_literals_have_one_value() {
    let float = "\"1\"^^xsd:float";
    let exact = " --numeric-identity exact-number";
    for (more, asked, range, is_outside) in [
        // The same number, which is then in the datatypes of all its literals.
        (exact, float, "integer", false),
        (exact, float, "float", false),
        (exact, float, "string", true),
        ("", float, "integer", false),
        ("", float, "float", true),
        (" --numeric-identity xsd-strict", "01", "integer", false),
        (" --numeric-identity xsd-strict", "01", "decimal", false),
        (" --numeric-identity xsd-strict", "1.0", "string", true),
    ] {
        let data = format!(":a :q 1 . :q rdfs:range xsd:{range} .");
        assert_member(&data, &asks(asked), more, (false, is_outside));
    }
}
#[test]
fn a_datatype_without_values_is_left_alone() {
    // The datatype is not known, so nothing is known about its literals either.
    let data = ":a :q \"1\"^^:mine , 1 . :p rdfs:range :mine . :b :p \"1\"^^:mine .";
    assert_member(data, &asks("1.0"), "", (false, false));
}
#[test]
fn a_literal_that_is_no_value_stays_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let data = format!("{TURTLE}:a :q \"one\"^^xsd:integer , 1 .");
    let rule = format!("PREFIX : <http://example.org/>\n{}", asks("1.0"));
    std::fs::write(folder.path().join("d.ttl"), data).unwrap();
    std::fs::write(folder.path().join("r.srl"), rule).unwrap();
    for (more, status) in [(None, 0), (Some("--strict"), 1)] {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(folder.path())
            .args(["d.ttl", "--rules", "owl2-rl,r.srl"])
            .args(more)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(status), "{errors}");
        assert!(errors.contains("\"one\""), "{errors}");
    }
}
#[test]
fn the_output_has_the_spelling_of_the_data() {
    let rules = format!(
        "{} RULE {{ ?x :copy ?v }} WHERE {{ ?x :q ?v }}",
        asks("1.0")
    );
    let one = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>";
    let rule = "[ a sh:SPARQLRule ; sh:construct
        'CONSTRUCT { $this <http://example.org/copy> ?v } WHERE { $this <http://example.org/q> ?v }' ]";
    let shapes = format!(
        ":S sh:targetSubjectsOf :q ; sh:rule {rule} ;
            sh:property [ sh:path :none ; sh:in ( 1.0 01 ) ] ."
    );
    for same_as in ["linked", "compact"] {
        for profile in ["rdfs", "owl-equality", "owl2-rl"] {
            for (source, file) in [("r.srl", &rules), ("s.ttl", &shapes)] {
                let input = match source {
                    "r.srl" => format!("--rules {profile},r.srl"),
                    _ => format!("--rules {profile} --shapes s.ttl --shapes-on inferred"),
                };
                let form = match profile {
                    "rdfs" => String::new(),
                    _ => format!(" --same-as {same_as}"),
                };
                let (facts, is_outside) = run(
                    ":a :q 1 .",
                    &[(source, file)],
                    &format!("{input}{form}"),
                    &MACHINES,
                );
                assert!(!is_outside, "{input}{form}");
                for property in ["q", "copy"] {
                    let start = format!("<http://example.org/a> <http://example.org/{property}> ");
                    let values: Vec<_> = facts
                        .iter()
                        .filter_map(|fact| fact.strip_prefix(&start))
                        .collect();
                    assert_eq!(values, [format!("{one} .")], "{input}{form}");
                }
            }
        }
    }
}
