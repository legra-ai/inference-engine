//! Facts and findings only have spellings of values that the graph has, and not one that a rule
//! or shape only asks for.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    process::{Command, Stdio},
};

const DATA: &str = ":a :q 1 . :q rdfs:subPropertyOf :p .";
/// Spellings of 1 that come before `1` in the order of the text, and after it.
const OTHERS: [&str; 3] = ["01", "1.0", "1.00"];
const FORMS: [&str; 3] = ["linked", "compact", "expanded"];
const NAMES: &str = "PREFIX : <http://e/>
PREFIX owl: <http://www.w3.org/2002/07/owl#>
PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n";
const SHACL: &str = "PREFIX sh: <http://www.w3.org/ns/shacl#>
PREFIX shnex: <http://www.w3.org/ns/shacl-node-expr#>\n";

/// What asks for the value: conditions of rules, constraints and expressions.
fn questions(number: &str) -> Vec<(&'static str, String)> {
    let rule = |body: &str| ("r.srl", format!("RULE {{ ?x :r ?v }} WHERE {{ {body} }}"));
    let shape = |parts: String| ("s.ttl", format!(":S sh:targetSubjectsOf :q ; {parts} ."));
    let query = "?this <http://e/q> ?v";
    let query = |more: &str| {
        let text = format!("CONSTRUCT {{ {query} }} WHERE {{ {query} {more} }}");
        shape(format!(
            "sh:rule [ a sh:SPARQLRule ; sh:construct '''{}''' ]",
            text.replace("?this", "$this").replacen("/q>", "/r>", 1)
        ))
    };
    vec![
        rule(&format!("?x :q ?v . ?x :q {number}")),
        rule(&format!("?x :q ?v FILTER(?v = {number})")),
        rule(&format!("?x :q ?v . NOT {{ ?x :none {number} }}")),
        shape(format!("sh:property [ sh:path :q ; sh:in ( {number} ) ]")),
        shape(format!("sh:property [ sh:path :q ; sh:hasValue {number} ]")),
        shape(format!(
            "sh:property [ sh:path :none ; sh:values [ shnex:pathValues :q ] ; sh:in ( {number} ) ]"
        )),
        query(&format!(". $this <http://e/q> {number}")),
        query(&format!("FILTER(?v = {number})")),
    ]
}
struct Outcome {
    status: Option<i32>,
    facts: BTreeSet<String>,
    errors: String,
}
fn run(data: &str, (name, text): (&str, &str), more: &str) -> Outcome {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("d.ttl"), format!("{NAMES}{data}")).unwrap();
    let shacl = if name == "s.ttl" { SHACL } else { "" };
    std::fs::write(folder.path().join(name), format!("{NAMES}{shacl}{text}")).unwrap();
    let input = match name {
        "r.srl" => "--rules owl2-rl,r.srl",
        _ => "--rules owl2-rl --shapes s.ttl --shapes-on inferred",
    };
    let arguments = format!("d.ttl {input} --no-metadata --max-rounds 50 {more}");
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder.path())
        .args(arguments.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let facts = String::from_utf8(output.stdout).unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_ne!(output.status.code(), Some(2), "{text}: {errors}");
    assert!(!errors.contains("inference-engine: reading"), "{errors}");
    Outcome {
        status: output.status.code(),
        facts: facts.lines().map(short).collect(),
        errors: short(&errors),
    }
}
fn short(text: &str) -> String {
    let text = text.replace("^^<http://www.w3.org/2001/XMLSchema#", "^^<");
    text.replace("<http://e/", "<:")
}
/// The values of `:a` for a property, as they are written.
fn values(outcome: &Outcome, property: &str) -> Vec<String> {
    let start = format!("<:a> <:{property}> ");
    let facts = outcome.facts.iter();
    let values = facts.filter_map(|fact| fact.strip_prefix(&start)?.strip_suffix(" ."));
    values.map(str::to_owned).collect()
}

#[test]
fn a_question_adds_no_spelling() {
    for number in OTHERS {
        for (name, text) in questions(number) {
            for form in FORMS {
                let found = run(DATA, (name, &text), &format!("--same-as {form}"));
                for property in ["q", "p"] {
                    let values = values(&found, property);
                    assert_eq!(values, ["\"1\"^^<integer>"], "{property} {form} {text}");
                }
                let asks_all = text.contains("?v");
                let copied = values(&found, "r");
                let expected = if asks_all {
                    &["\"1\"^^<integer>"][..]
                } else {
                    &[]
                };
                assert_eq!(copied, expected, "{form} {text}");
            }
        }
    }
}
#[test]
fn a_spelling_that_a_rule_writes_stays() {
    // The rule writes it: as it is, or as a result.
    for (rule, expected) in [
        ("RULE { ?x :r 01 } WHERE { ?x :q ?v }", "\"01\"^^<integer>"),
        (
            "RULE { ?x :r 1.0 } WHERE { ?x :s ?v }",
            "\"1.0\"^^<decimal>",
        ),
        (
            "RULE { ?x :r ?w } WHERE { ?x :s ?v SET(?w := ?v - 1) }",
            "\"1\"^^<integer>",
        ),
    ] {
        // Another rule asks for the same value.
        for asked in ["01", "1.0", "1"] {
            let rules = format!("{rule} RULE {{ ?x :t :b }} WHERE {{ ?x :none {asked} }}");
            for form in FORMS {
                let more = format!("--same-as {form}");
                let found = run(":a :s 2 ; :q 2 .", ("r.srl", &rules), &more);
                assert_eq!(values(&found, "r"), [expected], "{form} {rules}");
            }
        }
    }
    // Both spellings are in the graph then. A rule that is never applied adds none.
    for (body, form, expected) in [
        (
            "?x :q ?v",
            "expanded",
            &["\"01\"^^<integer>", "\"1\"^^<integer>"][..],
        ),
        ("?x :q ?v", "linked", &["\"01\"^^<integer>"]),
        ("?x :none ?v", "expanded", &["\"1\"^^<integer>"]),
        ("?x :none ?v", "linked", &["\"1\"^^<integer>"]),
    ] {
        let rule = format!("RULE {{ ?x :r 01 }} WHERE {{ {body} }}");
        let found = run(DATA, ("r.srl", &rule), &format!("--same-as {form}"));
        assert_eq!(values(&found, "p"), expected, "{form} {rule}");
    }
    // A fact that comes with the rules is one of the graph.
    let found = run(DATA, ("r.srl", "DATA { :b :q 01 }"), "--same-as linked");
    assert_eq!(values(&found, "p"), ["\"01\"^^<integer>"]);
}
#[test]
fn a_conclusion_that_the_graph_has_already_adds_its_spelling() {
    let rule = "RULE { ?x :q 01 } WHERE { ?x :q 1 }";
    for more in [
        "",
        "--no-provenance",
        "--strict",
        "--strict --no-provenance",
    ] {
        for (form, expected) in [
            ("expanded", &["\"01\"^^<integer>", "\"1\"^^<integer>"][..]),
            ("linked", &["\"01\"^^<integer>"]),
        ] {
            let found = run(DATA, ("r.srl", rule), &format!("--same-as {form} {more}"));
            assert_eq!(values(&found, "p"), expected, "{form} {more}");
        }
    }
}
/// A SHACL rule. It can mark its conclusion as temporary.
fn shacl_rule(name: &str, fact: &str, body: &str, is_temporary: bool) -> String {
    let rdf = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    let mark = format!(
        "_:r <{rdf}reifies> <<( {fact} )>> . _:r <http://www.w3.org/ns/shacl#tempTriple> true ."
    );
    let mark = if is_temporary { &mark } else { "" };
    let query = format!("CONSTRUCT {{ {fact} . {mark} }} WHERE {{ {body} }}");
    format!(":{name} a sh:SPARQLRule ; sh:construct '''PREFIX : <http://e/> {query}''' . ")
}
#[test]
fn a_conclusion_that_is_gone_adds_no_spelling() {
    let one = &["\"1\"^^<integer>"][..];
    let both = &["\"01\"^^<integer>", "\"1\"^^<integer>"][..];
    let hidden = || shacl_rule("Hidden", "?x :t 01", "?x :q ?v", true);
    let copy = shacl_rule("Copy", "?x :r ?v", "?x :q ?v", false);
    let given = ":a :q 1 .";
    let expects = ":S sh:targetSubjectsOf :q ; sh:property [ sh:path :t ; sh:defaultValue 01 ] ;
        sh:rule [ a sh:SPARQLRule ; sh:expectedPredicate :t ;
        sh:construct '''CONSTRUCT { $this <http://e/r> ?v } WHERE { $this <http://e/q> ?v ;
        <http://e/t> ?w }''' ] . ";
    for (data, rules, expected) in [
        // It is temporary, and another rule shows the value.
        (given, hidden() + &copy, one),
        // The graph gets the other spelling only later, from a rule that reads the fact.
        (
            ":a :q :c .",
            hidden() + &shacl_rule("Later", "?x :r 1", "?x :t ?v", false),
            one,
        ),
        // Shapes expect it.
        (given, expects.to_owned(), one),
        // Another conclusion with it stays.
        (
            given,
            hidden() + &copy + &shacl_rule("Stays", "?x :u 01", "?x :q ?v", false),
            both,
        ),
        // The input has it, too.
        (":a :q 1 . :b :s 01 .", hidden() + &copy, both),
    ] {
        for more in ["", "--workers 1 --max-memory 1"] {
            let more = format!("--same-as expanded {more}");
            let found = run(data, ("s.ttl", &rules), &more);
            assert!(values(&found, "t").is_empty(), "{rules}");
            assert_eq!(values(&found, "r"), expected, "{rules}: {}", found.errors);
        }
    }
    // The input has it only in a triple term, into which a rule looks. It is also there if no
    // conclusion with it is gone.
    let data = ":a :q 1 . :x rdf:reifies <<( :a :z 01 )>> .";
    let looks = shacl_rule(
        "Looks",
        "?s :r ?o",
        "?x <http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies> <<( ?s :z ?o )>>",
        false,
    );
    for rules in [looks.clone(), hidden() + &looks] {
        let found = run(data, ("s.ttl", &rules), "--same-as expanded");
        assert_eq!(values(&found, "r"), both, "{rules}");
    }
    // A later fact makes it wrong, so the graph is derived again without the rules.
    let rule = "RULE { ?x :r 01 } WHERE { ?x :q ?v . NOT { ?x :p ?w } }";
    for form in FORMS {
        let found = run(DATA, ("r.srl", rule), &format!("--same-as {form}"));
        assert!(values(&found, "r").is_empty(), "{form}");
        assert_eq!(values(&found, "p"), one, "{form}");
    }
}
#[test]
fn a_finding_has_the_spelling_of_the_data() {
    for (number, others) in [("1", ["01", "1.0"]), ("1.5", ["01.5", "1.50"])] {
        let data = format!(":a :q {number} . :q rdfs:range xsd:string .");
        for other in others {
            for (name, text) in questions(other) {
                let written = run(&data, (name, &text), "--same-as linked");
                let line = format!("Value outside its datatype: <:a> <:q> \"{number}\"^^");
                assert!(written.errors.contains(&line), "{text}: {}", written.errors);
                let strict = run(&data, (name, &text), "--strict");
                assert_eq!(strict.status, Some(1), "{text}: {}", strict.errors);
                let start = format!("inconsistent: \"{number}\"^^");
                assert!(strict.errors.contains(&start), "{text}: {}", strict.errors);
            }
        }
    }
}
#[test]
fn two_spellings_of_the_data_give_the_same_choice_each_time() {
    let data = ":b :q 1.0 . :a :q 1 . :q rdfs:subPropertyOf :p ; rdfs:range xsd:string .";
    for asked in ["01", "1.00"] {
        let rule = format!("RULE {{ ?x :r ?v }} WHERE {{ ?x :q ?v . ?x :q {asked} }}");
        for form in FORMS {
            let machines = ["--workers 1", "--workers 8", "--workers 8 --max-memory 1"];
            let found = machines.map(|machine| {
                let more = format!("--same-as {form} {machine}");
                let found = run(data, ("r.srl", &rule), &more);
                let finding = found
                    .errors
                    .lines()
                    .find(|line| line.starts_with("- Value"));
                (finding.map(str::to_owned), found.facts)
            });
            assert!(found.windows(2).all(|two| two[0] == two[1]), "{form}");
            let [(finding, facts), ..] = found;
            assert!(finding.unwrap().contains("\"1\"^^<integer>"), "{form}");
            let asked = format!("\"{asked}\"");
            assert!(!facts.iter().any(|fact| fact.contains(&asked)), "{form}");
            let is_shown = facts.contains("<:b> <:p> \"1\"^^<integer> .");
            assert!(is_shown, "{form}: {facts:?}");
        }
    }
}
