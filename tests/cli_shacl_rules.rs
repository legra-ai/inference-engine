//! Runs with SHACL rules.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
const NAMES: &str = ":G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ;
    sh:namespace \"http://e.org/\" ] . ";
/// A rule by itself.
fn rule(name: &str, rest: &str, query: &str) -> String {
    format!(":{name} a sh:SPARQLRule {rest} ; sh:construct \"CONSTRUCT {query}\" . ")
}
fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let prefixes = if name.ends_with(".srl") {
            "PREFIX : <http://e.org/> "
        } else {
            PREFIXES
        };
        std::fs::write(folder.path().join(name), format!("{prefixes}{text}")).unwrap();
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
fn status(output: &Output) -> i32 {
    output.status.code().unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// The inferred statements in short, without those about terms of RDF, RDFS, OWL and SHACL.
fn inferred(folder: &Path, args: &str) -> BTreeSet<String> {
    let args = format!("{args} --emit inferred --no-metadata");
    let output = run(folder, &args);
    assert_eq!(status(&output), 0, "{args}: {}", errors(&output));
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let lines = text.lines().filter(|line| !line.contains("//www.w3.org/"));
    let short = |line: &str| {
        let line = line.strip_suffix(" .").unwrap();
        line.replace("<http://e.org/", "").replace('>', "")
    };
    lines.map(short).collect()
}
fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|one| (*one).to_owned()).collect()
}

#[test]
fn it_does_not_matter_where_the_rules_are() {
    let shape = ":S sh:targetClass :C ; sh:rule [ a sh:SPARQLRule ;
        sh:construct \"CONSTRUCT { $this :q ?y } WHERE { $this :p ?y }\" ] . ";
    let rules = [NAMES, shape, &rule("R", "", "{ ?a :r ?b } { ?a :q ?b }")].concat();
    let graph = format!(":rules {{ {rules} }}");
    let data = ":a a :C ; :p :b . :z :p :b .";
    let folder = folder(&[
        ("data.ttl", data),
        ("rules.ttl", &rules),
        ("rules.trig", &graph),
        ("all.ttl", &format!("{data}{rules}")),
    ]);
    for files in [
        "data.ttl rules.ttl",
        "all.ttl",
        "data.ttl rules.trig",
        "data.ttl --shapes rules.ttl",
        "data.ttl --shapes rules.trig",
        "data.ttl rules.ttl --shapes rules.ttl",
    ] {
        for options in [
            "--rules none",
            "--rules none --workers 1 --max-memory 1",
            "--rules owl-equality",
            "--rules rdfs",
            "",
        ] {
            let args = format!("{files} {options}");
            let found = inferred(folder.path(), &args);
            assert_eq!(found, set(&["a q b", "a r b"]), "{args}");
        }
    }
}

#[test]
fn a_target_class_has_the_instances_of_its_subclasses() {
    let rules = [
        NAMES,
        ":S sh:targetClass :C ; sh:rule :Mark . ",
        &rule("Mark", "", "{ $this :marked :yes } { }"),
        &rule("Below", "", "{ ?a rdfs:subClassOf ?b } { ?a :below ?b }"),
    ]
    .concat()
    .replace(
        "rdfs:subClassOf",
        "<http://www.w3.org/2000/01/rdf-schema#subClassOf>",
    );
    let data = ":a a :A . :d a :D . :e a :E . :x a :X . :A rdfs:subClassOf :B .
        :B rdfs:subClassOf :C . :D :below :A .";
    let folder = folder(&[
        ("data.ttl", data),
        ("rules.ttl", &rules),
        ("more.ttl", &format!("{rules} :E rdfs:subClassOf :C .")),
    ]);
    // Stated by the data, by the shapes, and inferred by a rule of the same run.
    let two = set(&["a marked yes", "d marked yes"]);
    let three = set(&["a marked yes", "d marked yes", "e marked yes"]);
    for options in ["--rules none", "--rules rdfs"] {
        for (files, expected) in [
            ("data.ttl rules.ttl", &two),
            ("data.ttl --shapes rules.ttl", &two),
            ("data.ttl --shapes more.ttl", &three),
            ("data.ttl more.ttl", &three),
        ] {
            let args = format!("{files} {options}");
            assert_eq!(inferred(folder.path(), &args), *expected, "{args}");
        }
    }
}

#[test]
fn each_graph_has_its_own_facts() {
    let base = "{ ?a :stated ?b } { GRAPH <urn:graph:base> { ?a :q ?b } }";
    let rules = [
        NAMES,
        &rule("R", "", "{ ?a :q ?c } { ?a :p ?b . ?b :p ?c }"),
        &rule("Base", "", base),
    ]
    .concat();
    let data = ":a :p :b . :a :q :z . :g { :b :p :c . :a :p :b } :h { :b :p :d . :b :q :d }";
    let folder = folder(&[("data.trig", data), ("rules.ttl", &rules)]);
    let found = inferred(folder.path(), "data.trig --shapes rules.ttl --rules none");
    let expected = set(&["a stated z", "a q c g", "b stated d h"]);
    assert_eq!(found, expected, "what is inferred is not in the base graph");
}

#[test]
fn a_layer_sees_only_the_layers_before_it() {
    let rules = [
        NAMES,
        &rule("One", "; sh:layer 1", "{ ?x :one true } { ?x :zero true }"),
        &rule(
            "Two",
            "; sh:layer 2.5",
            "{ ?x :two true ; :zero :late } { ?x :one true }",
        ),
        &rule("Zero", "", "{ ?x :zero true } { ?x :p ?y }"),
        &rule("Not", "", "{ ?x :wrong true } { ?x :two true }"),
        // The layers before a rule have all that they can have.
        &rule(
            "Path",
            "; sh:layer 1",
            "{ ?x :path ?z } { ?x :path ?y . ?y :path ?z }",
        ),
        &rule("First", "", "{ ?x :path ?y } { ?x :p ?y }"),
        &rule("End", "; sh:layer 2", "{ ?x :last true } { ?x :path :d }"),
    ]
    .concat();
    let folder = folder(&[
        ("data.ttl", ":a :p :b . :b :p :c . :c :p :d ."),
        ("rules.ttl", &rules),
    ]);
    let mut expected = BTreeSet::new();
    for x in ["a", "b", "c"] {
        for fact in [
            "zero late",
            "last true",
            "zero true",
            "one true",
            "two true",
        ] {
            expected.insert(format!("{x} {fact}"));
        }
    }
    for (x, all) in [("a", "bcd"), ("b", "cd"), ("c", "d")] {
        expected.extend(all.chars().map(|y| format!("{x} path {y}")));
    }
    for options in [
        "--rules none",
        "--rules rdfs",
        "",
        "--rules none --max-memory 1",
    ] {
        let args = format!("data.ttl --shapes rules.ttl --emit inferred --no-metadata {options}");
        let output = run(folder.path(), &args);
        let text = std::str::from_utf8(&output.stdout).unwrap();
        let text = text
            .replace("^^<http://www.w3.org/2001/XMLSchema#boolean>", "")
            .replace("\"true\"", "true")
            .replace("<http://e.org/", "")
            .replace("> .", "")
            .replace(" .\n", "\n")
            .replace('>', "");
        let found: BTreeSet<_> = text
            .lines()
            .filter(|line| !line.contains("//www.w3.org/"))
            .map(str::to_owned)
            .collect();
        assert_eq!(found, expected, "{options}");
    }
}

#[test]
fn a_later_layer_can_change_the_facts_for_the_other_rule_sets() {
    // The second layer makes two names equal, and the rule sets go on with that.
    let equal = "{ ?a <http://www.w3.org/2002/07/owl#sameAs> ?b } { ?a :r ?b }";
    let rules = [
        NAMES,
        &rule("One", "", "{ ?a :r ?b } { ?a :p ?b }"),
        &rule("Two", "; sh:layer 1", equal),
        &rule("Three", "; sh:layer 2", "{ ?a :s ?b } { ?a :t ?b }"),
    ]
    .concat();
    let folder = folder(&[
        ("data.ttl", ":a :p :b . :b :t :c . :c :u :d ."),
        ("rules.ttl", &rules),
    ]);
    for options in ["", "--rules owl-equality", "--rules rdfs,owl-equality"] {
        let args = format!("data.ttl --shapes rules.ttl --same-as expanded {options}");
        let found = inferred(folder.path(), &args);
        for fact in ["a t c", "a s c", "b s c", "b p b", "a r a"] {
            assert!(found.contains(fact), "{args}: {fact} in {found:?}");
        }
    }
}

#[test]
fn a_check_applies_the_rules_only_if_it_is_asked_to() {
    let rules = [
        NAMES,
        ":S sh:targetClass :C ; sh:rule :R ; sh:property [ sh:path :q ; sh:minCount 1 ] . ",
        &rule("R", "", "{ $this :q ?y } { $this :p ?y }"),
    ]
    .concat();
    let entailment = |what: &str| format!("{rules} :G sh:entailment {what} .");
    let folder = folder(&[
        ("data.ttl", ":a a :C ; :p :b ."),
        ("plain.ttl", &rules),
        ("rules.ttl", &entailment("sh:RulesEntailment")),
        (
            "set.ttl",
            &entailment(":Set . :Set a sh:RuleSet ; sh:hasRule :R"),
        ),
        ("other.ttl", &entailment("<urn:other>")),
    ]);
    for (shapes, code) in [("plain", 1), ("rules", 0), ("set", 0), ("other", 2)] {
        for among in ["", "--shapes "] {
            let args = format!("check data.ttl {among}{shapes}.ttl");
            let output = run(folder.path(), &args);
            assert_eq!(status(&output), code, "{args}: {}", errors(&output));
            let applied = errors(&output).contains("1 SHACL rule applied\n");
            assert_eq!(applied, code == 0, "{args}: {}", errors(&output));
        }
    }
}

#[test]
fn a_check_sees_what_rules_calculate() {
    // The input has none of these terms, or only as a part of the shapes.
    let shapes = [
        NAMES,
        ":G sh:entailment sh:RulesEntailment . :S sh:targetNode :a ;
           sh:property [ sh:path :name ; sh:hasValue \"A B\" ; sh:in (\"A B\" \"C\") ] ,
             [ sh:path :kind ; sh:class :New ] . ",
        &rule(
            "Name",
            "",
            "{ $x :name ?n } { ?x :p ?y BIND(CONCAT(\\\"A \\\", ?y) AS ?n) }",
        ),
        &rule("New", "", "{ ?x :kind :k . :k a :New } { ?x :p ?y }"),
    ]
    .concat();
    let folder = folder(&[
        ("good.ttl", ":a :p \"B\" ."),
        ("bad.ttl", ":a :p \"D\" ."),
        ("shapes.ttl", &shapes),
    ]);
    for (data, code) in [("good", 0), ("bad", 1)] {
        for among in ["", "--shapes "] {
            let args = format!("check {data}.ttl {among}shapes.ttl");
            let output = run(folder.path(), &args);
            assert_eq!(status(&output), code, "{args}: {}", errors(&output));
        }
    }
}

#[test]
fn rules_that_cannot_be_used_end_a_check_and_not_a_normal_run() {
    let good = [NAMES, &rule("Good", "", "{ ?a :q ?b } { ?a :p ?b }")].concat();
    for (rest, query, reason) in [
        ("", "{ ?a :q ?b } { GRAPH ?g { ?a :p ?b } }", "GRAPH"),
        ("", "{ ?a :q ?b }", "sh:construct"),
        ("; sh:runOnce 1", "{ ?a :q ?b } { ?a :p ?b }", "sh:runOnce"),
        ("; sh:layer \"x\"", "{ ?a :q ?b } { ?a :p ?b }", "sh:layer"),
    ] {
        let bad = rule("Bad", rest, query);
        let folder = folder(&[
            ("data.ttl", ":a :p :b ."),
            ("good.ttl", &good),
            ("bad.ttl", &bad),
            ("asks.ttl", ":G sh:entailment sh:RulesEntailment ."),
        ]);
        std::fs::write(folder.path().join("out.nq"), "kept").unwrap();
        for args in [
            "data.ttl --shapes good.ttl --shapes bad.ttl -o out.nq",
            "check data.ttl good.ttl bad.ttl asks.ttl",
        ] {
            let output = run(folder.path(), args);
            assert_eq!(status(&output), 2, "{args}");
            assert!(errors(&output).contains(reason), "{}", errors(&output));
        }
        let kept = std::fs::read_to_string(folder.path().join("out.nq")).unwrap();
        assert_eq!(kept, "kept", "no output is opened");
        // Without the rules, the good one included.
        let output = run(folder.path(), "data.ttl good.ttl bad.ttl");
        assert_eq!(status(&output), 0);
        let said = errors(&output);
        assert!(
            said.contains("no SHACL rule of the input was used: "),
            "{said}"
        );
        assert!(said.contains(reason), "{said}");
        let report = std::str::from_utf8(&output.stdout).unwrap();
        assert!(report.contains("No SHACL rule of the input was used: "));
        assert!(report.contains("shacl#conforms> \"false\""));
        assert!(inferred(folder.path(), "data.ttl good.ttl bad.ttl").is_empty());
        // A check that does not need the rules does not mind.
        let output = run(folder.path(), "check data.ttl good.ttl bad.ttl");
        assert_eq!(status(&output), 0, "{}", errors(&output));
    }
}

#[test]
fn other_rules_and_shacl_rules_are_not_used_together() {
    let rules = [NAMES, &rule("R", "", "{ ?a :q ?b } { ?a :p ?b }")].concat();
    let folder = folder(&[
        ("data.ttl", ":a :p :b ."),
        ("rules.ttl", &rules),
        ("other.srl", "RULE { ?a :r ?b } WHERE { ?a :p ?b }"),
    ]);
    let output = run(
        folder.path(),
        "data.ttl --shapes rules.ttl --rules other.srl",
    );
    assert_eq!(status(&output), 2, "{}", errors(&output));
    let args = "data.ttl rules.ttl --rules other.srl";
    assert_eq!(inferred(folder.path(), args), set(&["a r b"]));
    let output = run(folder.path(), args);
    assert!(errors(&output).contains("no SHACL rule of the input was used: "));
}

#[test]
fn a_not_that_is_overturned_is_explained() {
    let rules = [
        ":G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] ;
           sh:entailment :Set . :Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ;
           sh:hasRule :Other , :Lonely . ",
        &rule("Other", "", "{ ?x :r ?y } { ?x :p ?y }"),
        &rule(
            "Lonely",
            "",
            "{ ?x :lonely true } { ?x :p ?y FILTER NOT EXISTS { ?x a :Known } }",
        ),
    ]
    .concat();
    let folder = folder(&[
        ("good.ttl", ":a :p :b . :c :p :d ; a :Known ."),
        ("bad.ttl", ":a :p :b . :lonely rdfs:domain :Known ."),
        ("rules.ttl", &rules),
    ]);
    let args = "good.ttl --shapes rules.ttl --emit inferred --no-metadata --rules";
    for sets in ["none", "rdfs"] {
        let output = run(folder.path(), &format!("{args} {sets}"));
        let text = std::str::from_utf8(&output.stdout).unwrap();
        assert!(
            text.contains("<http://e.org/a> <http://e.org/lonely>"),
            "{sets}"
        );
        assert!(
            !text.contains("<http://e.org/c> <http://e.org/lonely>"),
            "{sets}"
        );
    }
    let output = run(folder.path(), "bad.ttl --shapes rules.ttl --rules rdfs");
    assert_eq!(status(&output), 1);
    let said = errors(&output);
    for part in [
        "rule <http://e.org/Lonely> used a NOT that is no longer true",
        "\n  <http://e.org/a> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://e.org/Known>",
        "run the SHACL rules on that file with --rules none",
    ] {
        assert!(said.contains(part), "{said}");
    }
}

#[test]
fn no_rules_are_a_choice_of_their_own() {
    let folder = folder(&[("data.ttl", ":a :p :b . :p rdfs:domain :C .")]);
    let output = run(
        folder.path(),
        "data.ttl --rules none --emit inferred --no-metadata",
    );
    assert_eq!((status(&output), output.stdout.len()), (0, 0));
    let output = run(folder.path(), "data.ttl --rules none,rdfs");
    assert_eq!(status(&output), 1);
    assert!(errors(&output).contains("--rules none does not go together"));
}

#[test]
fn a_rule_of_the_input_can_look_into_triple_terms() {
    let query = "{ ?s :said ?by } { ?r <http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies> \
                 <<( ?s :p ?o )>> ; :by ?by }";
    let rules = [NAMES, &rule("R", "", query)].concat();
    let folder = folder(&[
        ("data.ttl", "<< :a :p :b >> :by :c ."),
        ("rules.ttl", &rules),
    ]);
    for files in [
        "data.ttl rules.ttl",
        "rules.ttl data.ttl",
        "data.ttl --shapes rules.ttl",
    ] {
        let found = inferred(folder.path(), &format!("{files} --rules none"));
        assert_eq!(found, set(&["a said c"]), "{files}");
    }
}

/// Runs that all have to infer the same.
const WAYS: [&str; 5] = [
    "--rules none",
    "--rules none --workers 1 --max-memory 1",
    "--rules rdfs",
    "--rules owl-equality",
    "",
];
fn assert_infers(data: &str, rules: &[String], expected: &[&str]) {
    let rules = [NAMES.to_owned(), rules.concat()].concat();
    let folder = folder(&[("data.ttl", data), ("rules.ttl", &rules)]);
    for way in WAYS {
        for files in ["data.ttl rules.ttl", "data.ttl --shapes rules.ttl"] {
            let args = format!("{files} {way}");
            assert_eq!(inferred(folder.path(), &args), set(expected), "{args}");
        }
    }
}

/// At the end, a run compares what each `NOT` and `GROUP` used with the facts of then.
#[test]
fn layers_do_not_mix_what_their_rules_used() {
    let data = ":a :p :b . :b :q :c , :d . :c :p :b ; :r :a . :d :q :a .";
    let not = "{ ?x :alone ?y } \
        { GRAPH <urn:graph:base> { ?x :p ?y FILTER NOT EXISTS { ?x :r ?z } } }";
    let count = |property: &str| {
        format!(
            "{{ ?x :counts :{property} }} {{ GRAPH <urn:graph:base> {{ \
             {{ SELECT ?x (COUNT(?z) AS ?n) {{ ?x :{property} ?z }} GROUP BY ?x }} }} }}"
        )
    };
    let other = "{ ?x :other ?y } \
        { ?x :q ?y FILTER NOT EXISTS { GRAPH <urn:graph:base> { ?y :q ?z } } }";
    let [none, first, second, last] = [
        rule("Not", "", not),
        rule("Q", "; sh:layer 1", &count("q")),
        rule("P", "; sh:layer 2", &count("p")),
        rule("Other", "; sh:layer 3", other),
    ];
    let [alone, of_q, of_p] = [
        &["a alone b"][..],
        &["b counts q", "d counts q"],
        &["a counts p", "c counts p"],
    ];
    assert_infers(
        data,
        &[none.clone(), first.clone()],
        &[alone, of_q].concat(),
    );
    assert_infers(
        data,
        &[first.clone(), second.clone()],
        &[of_q, of_p].concat(),
    );
    let rules = [none, first, second, last];
    let expected = [alone, of_q, of_p, &["b other c", "d other a"]].concat();
    assert_infers(data, &rules, &expected);
}

#[test]
fn a_rule_sees_what_the_orders_before_it_inferred() {
    let not = |what: &str| format!("{{ ?x :{what} :b }} {{ ?x :p ?y FILTER NOT EXISTS ");
    // Neither sees the other one.
    let same = [
        rule("A", "", &format!("{}{{ ?x :two ?z }} }}", not("one"))),
        rule("B", "", &format!("{}{{ ?x :one ?z }} }}", not("two"))),
    ];
    assert_infers(":a :p :b .", &same, &["a one b", "a two b"]);
    let apart = [
        rule(
            "A",
            "; sh:order 2",
            &format!("{}{{ ?x :two ?z }} }}", not("one")),
        ),
        rule(
            "B",
            "; sh:order 1.5",
            &format!("{}{{ ?x :one ?z }} }}", not("two")),
        ),
    ];
    assert_infers(":a :p :b .", &apart, &["a two b"]);
}

#[test]
fn a_fact_stays_if_its_not_becomes_false() {
    let rules = [
        rule(
            "Lonely",
            "",
            "{ ?x :is :lonely } { ?x :p ?y FILTER NOT EXISTS { ?x a :Known } }",
        ),
        rule("Knows", "; sh:order 1", "{ ?x a :Known } { ?x :p ?y }"),
    ];
    // `rdf:type` is not among the facts that these tests show.
    assert_infers(":a :p :b . :c :p :d ; a :Known .", &rules, &["a is lonely"]);
}

#[test]
fn before_a_rule_with_a_not_everything_is_entailed() {
    let rules = [
        NAMES,
        &rule(
            "Lonely",
            "",
            "{ ?x :is :lonely } { ?x :p ?y FILTER NOT EXISTS { ?x a :Known } }",
        ),
        &rule(
            "Late",
            "; sh:order 1",
            "{ ?x :knows :b } { ?x :is :lonely }",
        ),
    ]
    .concat();
    let data = ":a :p :b . :c :p :b ; :knows :a . :knows rdfs:domain :Known .";
    let folder = folder(&[("data.ttl", data), ("rules.ttl", &rules)]);
    for (sets, expected) in [
        (
            "none",
            &["a is lonely", "a knows b", "c is lonely", "c knows b"][..],
        ),
        ("rdfs", &["a is lonely", "a knows b"]),
        ("owl2-rl", &["a is lonely", "a knows b"]),
    ] {
        let args = format!("data.ttl --shapes rules.ttl --rules {sets}");
        assert_eq!(inferred(folder.path(), &args), set(expected), "{args}");
    }
}

#[test]
fn a_rule_that_runs_once_does_not_see_the_others_of_its_layer() {
    let copy = |name: &str, rest: &str, from: &str, to: &str| {
        rule(
            name,
            rest,
            &format!("{{ ?x :{to} ?y }} {{ ?x :{from} ?y }}"),
        )
    };
    let rules = [
        copy("Once", "; sh:runOnce true ; sh:order 9", "q", "once"),
        copy("Often", "", "p", "q"),
        copy("Next", "; sh:runOnce true ; sh:layer 1", "q", "next"),
        // A run is one step for each order here too.
        copy("First", "; sh:runOnce true ; sh:order 1", "p", "first"),
        copy(
            "Second",
            "; sh:runOnce true ; sh:order 2",
            "first",
            "second",
        ),
        copy(
            "Zeroth",
            "; sh:runOnce true ; sh:order 0",
            "first",
            "zeroth",
        ),
        copy("Not", "; sh:runOnce false", "first", "often"),
    ];
    let expected = ["a q b", "a next b", "a first b", "a second b", "a often b"];
    assert_infers(":a :p :b .", &rules, &expected);
}

#[test]
fn an_aggregate_is_calculated_again_for_new_facts() {
    let rules = [
        rule("Q", "", "{ ?x :q ?y } { ?x :p ?y }"),
        rule(
            "Two",
            "",
            "{ ?x :has :two } { { SELECT ?x (COUNT(?y) AS ?n) { ?x :q ?y } GROUP BY ?x } \
             FILTER (?n = 2) }",
        ),
        rule(
            "One",
            "",
            "{ ?x :has :one } { { SELECT ?x (COUNT(?y) AS ?n) { ?x :q ?y } GROUP BY ?x } \
             FILTER (?n = 1) }",
        ),
    ];
    // There is one before the first rule has run.
    let expected = ["a has one", "a has two", "a q c", "d has one", "d q e"];
    assert_infers(":a :q :b ; :p :c . :d :p :e .", &rules, &expected);
}

#[test]
fn a_target_without_a_match_has_no_group() {
    let shape = ":S sh:targetNode :a , :z ; sh:rule :Count . ".to_owned();
    let query = "{ $this :count ?m } { { SELECT $this (COUNT(?y) AS ?n) { $this :p ?y } \
                 GROUP BY $this } BIND(IF(?n = 0, :none, :some) AS ?m) }";
    let rules = [shape, rule("Count", "", query)];
    assert_infers(":a :p :b .", &rules, &["a count some"]);
}

#[test]
fn a_new_node_is_made_once_for_each_focus_node() {
    let shapes = ":S sh:targetClass :C , :D ; sh:targetNode :a , :b ; sh:rule :New .
        :T sh:targetSubjectsOf :p ; sh:rule :New . ";
    let new = rule("New", "", "{ $this :has _:x . _:x :of $this } { }");
    let rest = rule("Mark", "", "{ ?x :marked :yes } { ?x :of ?y }");
    let rules = [NAMES, shapes, &new, &rest].concat();
    let data = ":a a :C , :D ; :p :c . :b a :C . :c a :D .";
    let folder = folder(&[("data.ttl", data), ("rules.ttl", &rules)]);
    for way in WAYS {
        let args = format!("data.ttl --shapes rules.ttl {way}");
        let found = inferred(folder.path(), &args);
        let of = |property: &str| {
            let facts = found.iter().map(|fact| fact.split(' ').collect::<Vec<_>>());
            facts.filter(|fact| fact[1] == property).count()
        };
        assert_eq!(
            (of("has"), of("of"), of("marked")),
            (3, 3, 3),
            "{args}: {found:?}"
        );
    }
}

#[test]
fn each_graph_goes_through_the_steps() {
    let rules = [
        NAMES,
        &rule("Q", "; sh:order 1", "{ ?x :q ?y } { ?x :p ?y }"),
        &rule(
            "No",
            "; sh:order 2",
            "{ ?x :no :q } { ?x :r ?y FILTER NOT EXISTS { ?x :q ?z } }",
        ),
        &rule("Fixed", "", "{ :a :fixed :b } { }"),
    ]
    .concat();
    let data = ":g { :a :p :b ; :r :c . :d :r :e } :h { :a :r :c }";
    let folder = folder(&[("data.trig", data), ("rules.ttl", &rules)]);
    for way in WAYS {
        let args = format!("data.trig --shapes rules.ttl {way}");
        let found = inferred(folder.path(), &args);
        let found: BTreeSet<_> = found
            .into_iter()
            .filter(|fact| fact.ends_with(" g") || fact.ends_with(" h"))
            .collect();
        let expected = [
            "a q b g",
            "d no q g",
            "a no q h",
            "a fixed b g",
            "a fixed b h",
        ];
        assert_eq!(found, set(&expected), "{args}");
    }
}

#[test]
fn rules_that_never_end_stop_at_a_limit() {
    // Each count is a new fact, and changes the next one.
    let grows = "{ ?x :p ?n } { { SELECT ?x (COUNT(?y) AS ?n) { ?x :p ?y } GROUP BY ?x } }";
    let rules = [NAMES, &rule("Grows", "", grows)].concat();
    let folder = folder(&[("data.ttl", ":a :p :b ."), ("rules.ttl", &rules)]);
    let output = run(
        folder.path(),
        "data.ttl --shapes rules.ttl --rules none --max-rounds 20",
    );
    assert_ne!(status(&output), 0);
    assert!(errors(&output).contains("round"), "{}", errors(&output));
}

#[test]
fn a_step_sees_what_names_that_became_equal_match() {
    let same = "{ ?a <http://www.w3.org/2002/07/owl#sameAs> ?b } { ?a :r ?b }";
    let rules = [
        NAMES,
        &rule("Same", "", same),
        &rule("Next", "; sh:order 1", "{ ?x :r ?y } { ?x :p ?y }"),
        // It has read all of its facts before the names are equal, and no other one is new.
        &rule(
            "Join",
            "; sh:order 2",
            "{ ?x :j ?z } { ?x :u ?y . ?y :t ?z FILTER NOT EXISTS { ?x :never ?z } }",
        ),
        &rule(
            "Count",
            "; sh:order 3",
            "{ ?x :has :one } { { SELECT ?x (COUNT(?y) AS ?n) { ?x :v ?y } GROUP BY ?x } \
             FILTER (?n = 1) }",
        ),
    ]
    .concat();
    let data = ":a :p :b . :x :u :a . :b :t :d . :w :v :a , :b .";
    let folder = folder(&[("data.ttl", data), ("rules.ttl", &rules)]);
    for way in ["", "--rules owl-equality", "--max-memory 1 --workers 1"] {
        let args = format!("data.ttl --shapes rules.ttl --same-as expanded {way}");
        let found = inferred(folder.path(), &args);
        // Two names of one node count once.
        for fact in ["x j d", "w has one"] {
            assert!(found.contains(fact), "{args}: {fact} in {found:?}");
        }
    }
}

#[test]
fn a_literal_is_the_subject_of_no_fact() {
    let rules = [
        // `:a :p 5` has nothing to turn around.
        rule("Turn", "", "{ ?y :q ?x . ?x :r :b } { ?x :p ?y }"),
        rule("Wrong", "", "{ ?x :wrong :b } { ?y :q ?x }"),
        rule("Verb", "", "{ :a ?y :b } { :a :p ?y }"),
        rule(
            "Any",
            "",
            "{ :a :verb :b } { :a ?p :b FILTER (!isIRI(?p)) }",
        ),
    ];
    assert_infers(
        ":a :p 5 . :c :p :d .",
        &rules,
        &["a r b", "c r b", "d q c", "c wrong b"],
    );
}

#[test]
fn a_rule_does_not_see_the_types_of_literals() {
    let rules = [
        rule(
            "Member",
            "",
            "{ :c :member ?t } { ?x a ?t . :a :p ?x FILTER (?t = :C) }",
        ),
        rule("Target", "", "{ :c :target :b } { :a :p ?v }"),
        rule(
            "Not",
            "; sh:order 1",
            "{ ?x :not :C } { ?x :p ?y FILTER NOT EXISTS { ?y a :C } }",
        ),
        rule(
            "All",
            "; sh:order 1",
            "{ ?x :all :C } { ?x :p ?y FILTER NOT EXISTS { ?y a ?c } }",
        ),
        ":S sh:targetClass :C ; sh:rule [ a sh:SPARQLRule ;
            sh:construct \"CONSTRUCT { :c :focus :b } WHERE { }\" ] . "
            .to_owned(),
    ];
    let rules = [NAMES.to_owned(), rules.concat()].concat();
    let folder = folder(&[
        // The range gives the literal a type, which RDF cannot say.
        ("data.ttl", ":a :p 5 . :p rdfs:range :C ."),
        ("rules.ttl", &rules),
    ]);
    for sets in ["none", "rdfs-core", "rdfs", "owl2-rl"] {
        let args = format!("data.ttl --shapes rules.ttl --rules {sets}");
        let found = inferred(folder.path(), &args);
        assert_eq!(found, set(&["a all C", "a not C", "c target b"]), "{args}");
    }
}

#[test]
fn a_triple_rule_infers_like_a_query() {
    let rules = ":S sh:targetClass :Person ; sh:rule [ a sh:TripleRule ; sh:layer 1 ;
            sh:predicate :childCount ; sh:object [ shnex:count [ shnex:pathValues :child ] ] ] .
        :Turn a sh:TripleRule ; sh:subject [ shnex:instancesOf :Person ] ;
            sh:predicate :kind ; sh:object :Agent .
        :T sh:targetSubjectsOf :parent ; sh:rule [ a sh:TripleRule ;
            sh:subject [ shnex:pathValues :parent ] ; sh:predicate :child ] .";
    let prefix = "@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .";
    let data = ":a a :Parent ; :child :c . :d :parent :a . :c a :Person .
        :Parent rdfs:subClassOf :Person . :x :child :y .";
    let later = format!(
        "{prefix} :S sh:targetClass :Person ; sh:rule [ a sh:TripleRule ;
        sh:predicate :p ; sh:object [ shnex:limit 1 ; shnex:nodes (1 2) ] ] ."
    );
    let folder = folder(&[
        ("data.ttl", data),
        ("rules.ttl", &format!("{prefix}{rules}")),
        ("rules.trig", &format!("{prefix} :rules {{ {rules} }}")),
        ("later.ttl", &later),
    ]);
    let expected = [
        "a child d",
        "a childCount \"2\"^^<http://www.w3.org/2001/XMLSchema#integer",
        "a kind Agent",
        "c childCount \"0\"^^<http://www.w3.org/2001/XMLSchema#integer",
        "c kind Agent",
    ];
    let args = "data.ttl rules.ttl --emit inferred --no-metadata --rules none";
    let output = run(folder.path(), args);
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let short = |line: &str| {
        let line = line.strip_suffix(" .").unwrap();
        line.replace("<http://e.org/", "")
            .replace("> ", " ")
            .trim_end_matches('>')
            .to_owned()
    };
    assert_eq!(
        text.lines().map(short).collect::<BTreeSet<_>>(),
        set(&expected),
        "{}",
        errors(&output)
    );
    for args in [
        "rules.ttl --rules rdfs --max-memory 1",
        "rules.trig --rules owl2-rl",
        "--shapes rules.ttl",
    ] {
        let found = inferred(folder.path(), &format!("data.ttl {args}"));
        for fact in ["a child d", "a kind Agent", "c kind Agent"] {
            assert!(found.contains(fact), "{args}: {found:?}");
        }
    }
    let output = run(folder.path(), "data.ttl --shapes later.ttl");
    assert_eq!(status(&output), 2);
    let message = "<http://www.w3.org/ns/shacl-node-expr#limit> is not supported yet";
    assert!(errors(&output).contains(message), "{}", errors(&output));
}

#[test]
fn a_rule_runs_for_nodes_that_conform() {
    let query = "sh:construct \"CONSTRUCT { $this :ok :yes } { }\"";
    let rules = format!(
        "{NAMES} :S sh:targetClass :C ; sh:rule [ a sh:SPARQLRule ; {query} ; sh:condition :Good, :Few ] .
         :Good sh:property [ sh:path :p ; sh:minCount 1 ;
             sh:property [ sh:path :q ; sh:minCount 1 ; sh:class :D ] ] .
         :Few sh:property [ sh:path :p ; sh:maxCount 1 ], [ sh:path :r ; sh:minCount 1 ;
             sh:severity sh:Debug ] . "
    );
    let data = ":a a :C ; :p :a1 . :a1 :q :d . :d a :E . :E rdfs:subClassOf :D .
        :b a :C ; :p :b1 . :b1 :q :x .
        :c a :C ; :p :a1, :b1 .
        :e a :C . :f :p :a1 ; sh:shape :S .
        :g a :E ; :p :a1 . ";
    let both = format!("{data} {rules}");
    let folder = folder(&[
        ("data.ttl", data),
        ("rules.ttl", &rules),
        ("rules.trig", &format!(":rules {{ {rules} }}")),
        ("all.ttl", &both),
        // Then `:c` has one value, `:h` is a node that conforms, and `:a` has two values.
        (
            "same.ttl",
            &format!("{data} :a1 owl:sameAs :b1 . :b owl:sameAs :h . :a :p :z . :x a :D ."),
        ),
    ]);
    for files in [
        "all.ttl",
        "data.ttl rules.ttl",
        "data.ttl rules.trig",
        "data.ttl --shapes rules.ttl",
    ] {
        for options in [
            "--rules none",
            "--rules none --max-memory 1 --workers 1",
            "--rules rdfs",
            "",
        ] {
            let args = format!("{files} {options}");
            let found = inferred(folder.path(), &args);
            let found: BTreeSet<_> = found
                .into_iter()
                .filter(|fact| fact.contains(" ok "))
                .collect();
            assert_eq!(found, set(&["a ok yes", "f ok yes"]), "{args}");
        }
    }
    let found = inferred(folder.path(), "same.ttl --shapes rules.ttl --rules owl2-rl");
    let found: BTreeSet<_> = found
        .into_iter()
        .filter(|fact| fact.contains(" ok "))
        .collect();
    // A fact about `:b` is one about `:h`, and written once.
    assert_eq!(found, set(&["b ok yes", "c ok yes", "f ok yes"]));
}

/// A value of a qualified shape is in none of its siblings, also if the condition doesn't refer to
/// the shape that has them.
#[test]
fn a_condition_knows_the_siblings_of_a_qualified_shape() {
    let shapes = format!(
        "{NAMES} :S sh:targetSubjectsOf :p ; sh:rule [ a sh:SPARQLRule ;
             sh:construct \"CONSTRUCT {{ $this :ok :yes }} {{ }}\" ; sh:condition :Condition ] .
         :Condition a sh:NodeShape ; sh:property :P .
         :P sh:path :p ; sh:qualifiedValueShape [ sh:class :C ] ; sh:qualifiedMinCount 1 ;
             sh:qualifiedValueShapesDisjoint true .
         :Other a sh:NodeShape ; sh:property :P ,
             [ sh:path :p ; sh:qualifiedValueShape [ sh:class :D ] ; sh:qualifiedMinCount 0 ] . "
    );
    let data = ":a :p :c . :c a :C . :b :p :both . :both a :C , :D . :e :p :d . :d a :D .";
    let folder = folder(&[("data.ttl", data), ("shapes.ttl", &shapes)]);
    let found = inferred(folder.path(), "data.ttl --shapes shapes.ttl --rules none");
    assert_eq!(found, set(&["a ok yes"]));
}

#[test]
fn a_condition_sees_what_was_inferred_so_far() {
    let rules = [
        NAMES,
        ":S sh:targetClass :C ; sh:rule :Name, :Unnamed, :Later . ",
        ":Named sh:property [ sh:path :name ; sh:minCount 1 ] . ",
        ":None sh:property [ sh:path :name ; sh:maxCount 0 ] . ",
        &rule(
            "Unnamed",
            "; sh:condition :None",
            "{ $this :was :unnamed } { }",
        ),
        &rule(
            "Later",
            "; sh:order 2 ; sh:condition :Named",
            "{ $this :was :named } { }",
        ),
        &rule("Name", "; sh:order 1", "{ $this :name :n } { }"),
        &rule(
            "End",
            "; sh:layer 1",
            "{ :end :of ?x } { ?x :was :unnamed }",
        ),
        ":T sh:targetClass :C ; sh:rule :Last . ",
        &rule(
            "Last",
            "; sh:layer 1 ; sh:condition :None",
            "{ $this :was :last } { }",
        ),
    ]
    .concat();
    assert_infers(
        ":a a :C .",
        &[rules],
        &["a was unnamed", "a name n", "a was named", "end of a"],
    );
}

#[test]
fn sh_this_is_the_target_node_as_in_shacl_1_0() {
    let prefix = "@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .";
    let rules = ":S sh:targetClass :C ; sh:rule
        [ a sh:TripleRule ; sh:subject sh:this ; sh:predicate :kind ; sh:object :Flat ] ,
        [ a sh:TripleRule ; sh:predicate :of ; sh:subject [ shnex:pathValues :p ] ; sh:object sh:this ] ,
        [ a sh:TripleRule ; sh:predicate :q ;
            sh:object [ shnex:pathValues :p ; shnex:focusNode sh:this ] ] .";
    let refused = ":S sh:targetClass :C ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
        sh:predicate :q ; sh:object ( :a sh:this ) ] .";
    let folder = folder(&[
        ("data.ttl", ":a a :C ; :p :b ."),
        ("rules.ttl", &format!("{prefix} {rules}")),
        ("refused.ttl", refused),
    ]);
    for args in [
        "data.ttl rules.ttl --rules none",
        "data.ttl --shapes rules.ttl",
    ] {
        let found = inferred(folder.path(), args);
        assert_eq!(found, set(&["a kind Flat", "b of a", "a q b"]), "{args}");
    }
    let output = run(folder.path(), "data.ttl --shapes refused.ttl");
    assert_eq!(status(&output), 2);
    assert!(
        errors(&output).contains("sh:this is not supported yet"),
        "{}",
        errors(&output)
    );
}

#[test]
fn a_misspelled_variable_of_a_template_is_told() {
    let query = "{ $this :q ?nmae ; a :Named } { $this :p ?name }";
    let shape = format!(
        ":S sh:targetNode :a ; sh:rule [ a sh:SPARQLRule ; sh:construct \"CONSTRUCT {query}\" ] ."
    );
    let folder = folder(&[
        ("data.ttl", ":a :p :b ."),
        ("shapes.ttl", &[NAMES, &shape].concat()),
    ]);
    let told = "a rule of shape <http://e.org/S>: ?nmae is in the template, but no pattern gives \
                it a value, so its triple is never made";
    for among in ["", "--shapes "] {
        let args = format!("data.ttl {among}shapes.ttl");
        let output = run(folder.path(), &args);
        assert_eq!(status(&output), 0, "{}", errors(&output));
        assert_eq!(errors(&output).matches(told).count(), 1, "{args}");
        let report = std::str::from_utf8(&output.stdout).unwrap();
        assert!(report.contains(told) && report.contains("shacl#conforms> \"true\""));
        assert!(
            report.contains("<http://e.org/Named>"),
            "the other triple is there"
        );
        let quiet = run(folder.path(), &format!("{args} --quiet"));
        assert!(!errors(&quiet).contains("?nmae"));
    }
}
