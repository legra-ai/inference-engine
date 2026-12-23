//! Which spelling of a value the output has, and what the run says about it.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    process::{Command, Output, Stdio},
};

const PREFIXES: &str = "@prefix : <urn:> .\n\
    @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
    @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n\
    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n\
    @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .\n";
const FORMS: [&str; 3] = ["linked", "compact", "expanded"];

struct Input(tempfile::TempDir);
impl Input {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn run(&self, statements: &str, options: &[&str]) -> Output {
        let path = self.0.path().join("d.trig");
        std::fs::write(&path, format!("{PREFIXES}{statements}")).unwrap();
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(options)
            .arg(path)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// The facts of the output, with short names.
    fn facts(&self, statements: &str, options: &[&str]) -> BTreeSet<String> {
        let output = self.run(statements, &[&["--no-metadata"], options].concat());
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let mut facts = BTreeSet::new();
        for line in text.lines() {
            let line = line.trim_end_matches(" .").replace("<urn:", ":");
            let line = line.replace("<http://www.w3.org/2002/07/owl#", "owl:");
            let line = line.replace("^^<http://www.w3.org/2001/XMLSchema#integer>", "");
            let line = line.replace("^^<http://www.w3.org/2001/XMLSchema#", "^^");
            assert!(facts.insert(line.replace('>', "")), "{line} twice");
        }
        facts
    }
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
fn set<const N: usize>(facts: [&str; N]) -> BTreeSet<String> {
    facts.map(str::to_owned).into()
}
fn form(form: &str) -> [&str; 4] {
    ["--rules", "owl-relational,owl-equality", "--same-as", form]
}

/// An unrelated fact with another spelling adds nothing, except to an expanded output.
#[test]
fn a_fact_is_not_repeated_for_another_spelling() {
    let input = Input::new();
    let data = ":h :age 9 . :k :size 09 . :age a owl:FunctionalProperty .";
    let asserted = set([
        ":h :age \"9\"",
        ":k :size \"09\"",
        ":age <http://www.w3.org/1999/02/22-rdf-syntax-ns#type owl:FunctionalProperty",
    ]);
    for same_as in ["linked", "compact"] {
        assert_eq!(input.facts(data, &form(same_as)), asserted);
        let inferred = [&form(same_as)[..], &["--emit", "inferred"]].concat();
        assert_eq!(input.facts(data, &inferred), BTreeSet::new());
    }
    let expanded = input.facts(data, &form("expanded"));
    assert!(expanded.is_superset(&asserted));
    for more in [":h :age \"09\"", ":k :size \"9\""] {
        assert!(expanded.contains(more), "{expanded:?}");
    }
}

/// An inferred fact has the first spelling, and none if the input says the same.
#[test]
fn an_inferred_fact_has_one_spelling() {
    let input = Input::new();
    let schema = ":p rdfs:subPropertyOf :q . ";
    let values = |facts: BTreeSet<String>| {
        let of_q = facts.into_iter().filter(|fact| fact.contains(" :q "));
        let of_q = of_q.filter(|fact| !fact.starts_with(":p "));
        of_q.collect::<BTreeSet<_>>()
    };
    for same_as in ["linked", "compact"] {
        // The input has it, with another spelling.
        let facts = input.facts(&format!("{schema} :x :p 01 ; :q 1 ."), &form(same_as));
        assert_eq!(values(facts), set([":x :q \"1\""]), "{same_as}");
        // The two spellings of the input stay, and make one fact.
        let data = format!("{schema} :x :p 1 , 01 .");
        let facts = input.facts(&data, &form(same_as));
        let kept = facts.iter().filter(|fact| fact.contains(":x :p "));
        assert_eq!(kept.count(), 2);
        assert_eq!(values(facts), set([":x :q \"01\""]), "{same_as}");
        // The first one is chosen, wherever it is.
        let data = format!("{schema} :x :p 1 . :y :r +1 .");
        let facts = input.facts(&data, &form(same_as));
        assert_eq!(values(facts), set([":x :q \"+1\""]), "{same_as}");
    }
    let facts = input.facts(&format!("{schema} :x :p 1 , 01 ."), &form("expanded"));
    assert_eq!(values(facts), set([":x :q \"1\"", ":x :q \"01\""]));
}

/// Literals of an unknown datatype have no value that is known, but a fact can make them
/// equal.
#[test]
fn literals_that_a_fact_makes_equal_are_not_repeated_either() {
    let input = Input::new();
    let data = ":f a owl:FunctionalProperty . :s :f \"b\"^^:d , \"a\"^^:d . :t :g \"b\"^^:d .";
    for same_as in ["linked", "compact"] {
        let mut facts = input.facts(data, &form(same_as));
        facts.retain(|fact| !fact.contains("owl:"));
        assert_eq!(
            facts,
            set([":s :f \"b\"^^:d", ":s :f \"a\"^^:d", ":t :g \"b\"^^:d"]),
            "{same_as}"
        );
    }
    let expanded = input.facts(data, &form("expanded"));
    assert!(expanded.contains(":t :g \"a\"^^:d"));
}

/// A name that equals a value has one link to it, or those of the input. The compact output
/// has one for each spelling.
#[test]
fn a_name_is_linked_to_one_spelling() {
    let input = Input::new();
    let data = ":n owl:sameAs 1 . :x :p 01 .";
    let linked = input.facts(data, &form("linked"));
    assert_eq!(
        linked,
        set([":n owl:sameAs \"1\"", ":x :p \"01\"", ":x :p :n"])
    );
    let compact = input.facts(data, &form("compact"));
    // The spelling of the other fact has no other place there.
    let links = [":n owl:sameAs \"1\"", ":n owl:sameAs \"01\""];
    assert_eq!(compact, set([links[0], links[1], ":x :p :n"]));
    let both = ":n owl:sameAs 1 , 01 .";
    for same_as in ["linked", "compact"] {
        let facts = input.facts(both, &form(same_as));
        assert_eq!(facts, set([":n owl:sameAs \"1\"", ":n owl:sameAs \"01\""]));
    }
}

/// Values are compared in each graph, but only with what that graph has.
#[test]
fn a_graph_gets_no_spelling_of_another_graph() {
    let input = Input::new();
    let data = ":g { :x :p 1 } :h { :x :p 01 }";
    for same_as in FORMS {
        let facts = input.facts(data, &form(same_as));
        let of_p = facts.iter().filter(|fact| fact.contains(":x :p "));
        assert_eq!(of_p.count(), 2, "{same_as}: {facts:?}");
    }
}

/// That two literals are different is never written.
#[test]
fn different_literals_are_only_stated_by_the_input() {
    let input = Input::new();
    let data = ":x :p 1 , 2 , 02 , true . :x :q \"a\" , \"a\"@en .";
    for same_as in FORMS {
        let facts = input.facts(data, &["--same-as", same_as]);
        assert!(!facts.iter().any(|fact| fact.contains("differentFrom")));
    }
    // What the input says is kept and checked, for every spelling.
    let data = ":n owl:differentFrom 1 . :n owl:sameAs 01 .";
    let facts = input.facts(data, &[]);
    assert!(facts.contains(":n owl:differentFrom \"1\""));
    let checked = input.run(data, &["check"]);
    assert_eq!(checked.status.code(), Some(1), "{checked:?}");
    let data = ":n owl:differentFrom 2 . :n owl:sameAs 01 .";
    assert_eq!(input.run(data, &["check"]).status.code(), Some(0));
}

/// The run tells how many values have several spellings, and it is no finding.
#[test]
fn the_run_counts_values_with_several_spellings() {
    let input = Input::new();
    let data = ":code a owl:InverseFunctionalProperty . :a :code 7 . :b :code 7.0 . \
        :x :p 1 , 01 , 001 . :x :q 2 .";
    let output = input.run(data, &["--strict"]);
    assert!(output.status.success(), "{output:?}");
    let told = errors(&output);
    let line = "2 values are written in several ways, as 1 and 01 are; the rules take each as \
        one value\n";
    let combined = told.find("names combined because of").unwrap();
    assert!(told.find(line).unwrap() > combined, "{told}");
    assert!(!told.contains("finding") && !told.contains("7.0"), "{told}");
    let quiet = input.run(data, &["--quiet"]);
    assert_eq!(errors(&quiet), "");
    let single = data.replace("7.0", "8").replace("1 , 01 , 001", "1 , 3");
    let single = input.run(&single, &[]);
    assert!(!errors(&single).contains("several ways"));
}

/// If no rule can tell two spellings apart, nobody looks for them.
#[test]
fn values_are_not_compared_if_no_rule_can_tell() {
    let input = Input::new();
    let data = ":x :p 1 , 01 ; a :c . :c rdfs:subClassOf :d . :p rdfs:domain :e .";
    let output = input.run(data, &[]);
    assert!(output.status.success() && !errors(&output).contains("several ways"));
    let without = ["--rules", "rdfs,owl-relational"];
    assert_eq!(input.facts(data, &[]), input.facts(data, &without));
    let told = input.run(&format!("{data} :p rdfs:subPropertyOf :q ."), &[]);
    assert!(errors(&told).contains("1 value is written in several ways"));
}

/// The policy decides which numbers are one value, for the rules and for the check that
/// values differ.
#[test]
fn the_policy_decides_which_numbers_are_equal() {
    let input = Input::new();
    let policies = ["xsd-strict", "xsd-value-spaces", "exact-number"];
    for (number, equal_from) in [("01", 0), ("1.0", 1), ("1.0e0", 2)] {
        let codes =
            format!(":code a owl:InverseFunctionalProperty . :a :code 1 . :b :code {number} .");
        let ages = format!(":age a owl:FunctionalProperty . :a :age 1 , {number} .");
        for (place, policy) in policies.into_iter().enumerate() {
            let equal = place >= equal_from;
            let policy = ["--numeric-identity", policy];
            let facts = input.facts(&codes, &policy);
            let combined = facts.iter().any(|fact| fact.contains("owl:sameAs :"));
            assert_eq!(combined, equal, "{number} {policy:?}");
            let strict = input.run(&ages, &[&["--strict"], &policy[..]].concat());
            assert_eq!(strict.status.success(), equal, "{number} {policy:?}");
            let check = input.run(&ages, &[&["check"], &policy[..]].concat());
            assert_eq!(check.status.success(), equal, "{number} {policy:?}");
        }
        let without = input.facts(&codes, &[]);
        assert_eq!(
            without,
            input.facts(&codes, &["--numeric-identity", policies[1]])
        );
    }
}

/// An integer that equals a double is still in the datatypes of both.
#[test]
fn numbers_of_two_value_spaces_are_no_contradiction() {
    let input = Input::new();
    let data = ":x :p 1 , 1.0e0 , \"1\"^^xsd:float . :x :q 1 . \
        :code a owl:FunctionalProperty . :y :code 1 , 1.0e0 .";
    let exact = ["--strict", "--numeric-identity", "exact-number"];
    let output = input.run(data, &exact);
    assert!(output.status.success(), "{output:?}");
    let checked = input.run(data, &["check", "--numeric-identity", "exact-number"]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    // The one value is in the datatypes of all its spellings, and in no other.
    let range = |datatype| format!("{data} :p rdfs:range {datatype} .");
    for datatype in ["xsd:decimal", "xsd:float", "xsd:double"] {
        let output = input.run(&range(datatype), &exact);
        assert!(output.status.success(), "{datatype}: {output:?}");
    }
    for (datatype, options) in [("xsd:date", &exact[..]), ("xsd:decimal", &["--strict"])] {
        let output = input.run(&range(datatype), options);
        assert_eq!(output.status.code(), Some(1), "{datatype}: {output:?}");
    }
}

/// Unknown, ignored and ill-typed literals are only equal to themselves.
#[test]
fn a_literal_without_a_known_value_equals_only_itself() {
    let input = Input::new();
    let schema = ":code a owl:InverseFunctionalProperty . ";
    for [a, b] in [
        ["\"1\"^^:d", "\"01\"^^:d"],
        ["\"one\"^^xsd:integer", "\"+one\"^^xsd:integer"],
        ["\"12:00:00Z\"^^xsd:time", "\"13:00:00+01:00\"^^xsd:time"],
    ] {
        for policy in ["xsd-strict", "exact-number"] {
            let data = format!("{schema} :a :code {a} . :b :code {b} .");
            let facts = input.facts(&data, &["--numeric-identity", policy]);
            assert!(!facts.iter().any(|fact| fact.contains("sameAs")), "{a} {b}");
        }
    }
    let data = format!("{schema} :a :code 1 . :b :code 01 .");
    let ignored = ["--ignore-datatype", "xsd:integer"];
    let facts = input.facts(&data, &ignored);
    assert!(!facts.iter().any(|fact| fact.contains("sameAs")));
}

/// The rules about lists and restrictions meet values as well.
#[test]
fn every_kind_of_rule_meets_the_value() {
    let input = Input::new();
    let cases = [
        // One of the values of a class that is disjoint with the range of a property.
        ":low owl:oneOf ( 1 2 ) . :p rdfs:range :high . :x :p $ . :low owl:disjointWith :high .",
        // A restriction to one value has two that are the same.
        ":one owl:onProperty :p ; owl:maxCardinality 1 . :x a :one ; :p 1 , $ . \
         :x :p :n . :n owl:differentFrom 01 .",
        // A denied statement.
        "[] owl:sourceIndividual :x ; owl:assertionProperty :p ; owl:targetValue 1 . :x :p $ .",
    ];
    for case in cases {
        for (spelling, found) in [("1", true), ("01", true), ("1.0", true)] {
            let output = input.run(&case.replace('$', spelling), &["check"]);
            assert_eq!(output.status.code() == Some(1), found, "{case}: {output:?}");
        }
    }
    let output = input.run(&cases[2].replace('$', "3"), &["check"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn the_metadata_names_the_policy() {
    let input = Input::new();
    let plan = |options: &[&str]| {
        let output = input.run(":x :p 1 .", options);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let (_, rest) = text.split_once("urn:inference-engine:numeric-identity:")?;
        Some(rest.split_once('>').unwrap().0.to_owned())
    };
    assert_eq!(plan(&[]).as_deref(), Some("xsd-value-spaces"));
    let exact = plan(&["--numeric-identity", "exact-number"]);
    assert_eq!(exact.as_deref(), Some("exact-number"));
    assert_eq!(plan(&["--rules", "rdfs"]), None);

    let refused = ["--rules", "rdfs", "--numeric-identity", "exact-number"];
    let refused = input.run(":x :p 1 .", &refused);
    let reason = "--numeric-identity requires --rules owl-equality";
    assert!(!refused.status.success() && errors(&refused).contains(reason));
    let unknown = input.run(":x :p 1 .", &["--numeric-identity", "loose"]);
    assert!(!unknown.status.success());
}
