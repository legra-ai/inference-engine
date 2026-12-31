//! OWL 2 RL as a whole: each of its 78 rules, and what the name `owl2-rl` stands for.
#![cfg(feature = "cli")]
mod owl2_rl_support;
use owl2_rl_support::{BLOCKS, Case, Conclusion, Engine};
use std::collections::{BTreeMap, BTreeSet};

const ISSUE: &str = "https://ekgf.org/ontology/data-quality#";

/// All cases with facts are in one run, each in a graph of its own.
fn closures(rules: &str, cases: &[&Case]) -> BTreeSet<String> {
    let mut options = vec!["--rules", rules, "--input-format", "trig"];
    if rules.contains("rdfs") || rules == "owl2-rl" {
        options.push("--include-axioms");
    }
    if rules.contains("owl-equality") || rules == "owl2-rl" {
        options.extend(["--same-as", "expanded"]);
    }
    options.extend(["--output-format", "nq"]);
    // A graph needs a statement to be there.
    let graphs = cases
        .iter()
        .map(|case| format!("<urn:{}> {{ :x :y :z . {} }}\n", case.rule, case.premise));
    Engine::facts(&options, &graphs.collect::<String>())
}
/// Each fact follows with `owl2-rl`, and not without the blocks that have the rule.
#[test]
fn every_rule_with_facts_has_them_from_its_block() {
    let mut groups = BTreeMap::<String, Vec<(&Case, &[&str])>>::new();
    let mut all = Vec::new();
    for case in Case::all() {
        if let Conclusion::Facts(facts) = case.conclusion {
            groups.entry(case.others()).or_default().push((case, facts));
            all.push(case);
        }
    }
    let with = closures("owl2-rl", &all);
    for (others, cases) in groups {
        let premises: Vec<_> = cases.iter().map(|(case, _)| *case).collect();
        let without = closures(&others, &premises);
        for (case, facts) in cases {
            let quad = |fact: &&str| {
                let line = Engine::line(fact);
                format!("{} <urn:{}> .", line.trim_end_matches(" ."), case.rule)
            };
            let facts: Vec<String> = facts.iter().map(quad).collect();
            for fact in &facts {
                assert!(with.contains(fact), "{fact}");
            }
            let kept = facts.iter().filter(|fact| without.contains(*fact));
            assert!(kept.count() < facts.len(), "{} with {others}", case.rule);
        }
    }
}
/// The premises of all rules are in other graphs, about the same things.
#[test]
fn a_graph_gets_nothing_from_the_others() {
    const ALONE: Case = Case {
        rule: "alone",
        blocks: &[],
        premise: "",
        conclusion: Conclusion::Facts(&[]),
    };
    let facts = |cases: &[&Case]| {
        let mut facts = closures("owl2-rl", cases);
        facts.retain(|fact| fact.ends_with(" <urn:alone> ."));
        unlabelled(facts)
    };
    let alone = facts(&[&ALONE]);
    assert!(!alone.is_empty());
    assert_eq!(
        facts(&Case::all().chain([&ALONE]).collect::<Vec<_>>()),
        alone
    );
}
/// Each contradiction is found with `owl2-rl`, and not without the blocks that have the rule.
#[test]
fn every_rule_that_concludes_false_has_a_finding_from_its_block() {
    let mut count = 0;
    for case in Case::all() {
        let Conclusion::Contradiction(kind) = case.conclusion else {
            continue;
        };
        count += 1;
        let kind = format!("<{ISSUE}{kind}>");
        let found = |rules: &str| {
            let lines = Engine::lines(&["--rules", rules], case.premise);
            lines.iter().any(|line| line.contains(&kind))
        };
        assert!(found("owl2-rl"), "{}", case.rule);
        assert!(!found(&case.others()), "{} without its block", case.rule);
        let strict = Engine::run(&["--rules", "owl2-rl", "--strict"], case.premise);
        assert_eq!(strict.status.code(), Some(1), "{}", case.rule);
    }
    // Seventeen conclude `false`, and `dt-diff` leads to that.
    assert_eq!(count, 18);
}

/// Labels of blank nodes differ between runs.
fn unlabelled(lines: BTreeSet<String>) -> Vec<String> {
    let name = |word: &str| if word.starts_with("_:") { "_:b" } else { word }.to_owned();
    let line = |line: String| line.split(' ').map(name).collect::<Vec<_>>().join(" ");
    let mut lines: Vec<_> = lines.into_iter().map(line).collect();
    lines.sort();
    lines
}
/// The default is the same set of rules, and gives the same facts.
#[test]
fn the_name_stands_for_the_default_rules() {
    assert_eq!(inference_engine::DEFAULT_RULE_SETS, BLOCKS);
    let graph: String = Case::all().map(|case| case.premise).collect();
    let facts = |options: &[&str]| unlabelled(Engine::facts(options, &graph));
    let named = facts(&["--rules", "owl2-rl"]);
    assert_eq!(named, facts(&[]));
    assert_eq!(named, facts(&["--rules", "owl-lists,owl2-rl,rdfs"]));
    for refused in ["owl-horst", "owl2-rl-core", "OWL2-RL"] {
        let refused = Engine::run(&["--rules", refused], "");
        assert_eq!(refused.status.code(), Some(2));
    }
}
/// Stderr and the metadata say OWL 2 RL only of a run that is.
#[test]
fn only_a_complete_run_is_called_owl_2_rl() {
    let blocks = BLOCKS.join(",");
    let complete = "\nall rules of OWL 2 RL\n";
    let not = "not OWL 2 RL";
    let named = "<urn:inference-engine:rules:owl2-rl>";
    // The options, the name of the run, whether it is complete, whether it is not.
    let cases: [(&[&str], &str, bool, bool); 10] = [
        (&[], &blocks, true, false),
        (&["--rules", "owl2-rl"], "owl2-rl", true, false),
        (&["--rules", "owl2-rl,rdfs"], "owl2-rl", true, false),
        (
            &["--rules", "owl2-rl", "--ignore-datatype", "xsd:date"],
            "owl2-rl",
            true,
            false,
        ),
        (
            &["--rules", "owl2-rl", "--ignore-datatype", "xsd:int"],
            &blocks,
            false,
            true,
        ),
        (
            &["--rules", "owl2-rl", "--numeric-identity", "xsd-strict"],
            &blocks,
            false,
            true,
        ),
        (
            &["--numeric-identity", "exact-number"],
            &blocks,
            false,
            true,
        ),
        (
            &["--rules", "rdfs,owl-relational"],
            "rdfs,owl-relational",
            false,
            true,
        ),
        (
            &[
                "--rules",
                "rdfs-core,owl-relational,owl-equality,owl-consistency,owl-lists",
            ],
            "rdfs-core,owl-relational,owl-equality,owl-consistency,owl-lists",
            false,
            true,
        ),
        (&["--rules", "rdfs,rdfs-core"], "rdfs", false, false),
    ];
    for (options, name, is_complete, is_not) in cases {
        let output = Engine::run(options, ":a :p :b .");
        assert!(output.status.success(), "{output:?}");
        let [facts, notes] =
            [output.stdout, output.stderr].map(|text| String::from_utf8(text).unwrap());
        assert!(
            notes.starts_with(&format!("rules={name}; ")),
            "{options:?}: {notes}"
        );
        assert_eq!(
            notes.contains(complete),
            is_complete,
            "{options:?}: {notes}"
        );
        assert_eq!(notes.contains(not), is_not, "{options:?}: {notes}");
        assert_eq!(facts.contains(named), name == "owl2-rl", "{options:?}");
    }
}

/// What the standard states of every graph is with the other axioms, and hidden like them.
#[test]
fn facts_of_every_graph_are_listed_only_with_the_axioms() {
    let input = ":a :p :b . owl:Thing a owl:Class .";
    let plain = Engine::facts(&[], input);
    assert!(!plain.iter().any(|line| line.contains("AnnotationProperty")));
    assert!(!plain.iter().any(|line| line.contains("PlainLiteral")));
    let thing = |lines: &BTreeSet<String>| lines.iter().filter(|l| l.contains("Thing")).count();
    assert_eq!(thing(&plain), 1, "{plain:?}");
    // Without `owl-relational` nothing changes, whatever else there is.
    let rules = "rdfs,owl-equality,owl-consistency,owl-lists";
    let others = Engine::facts(&["--rules", rules, "--include-axioms"], ":a :p :b .");
    for name in [
        "AnnotationProperty",
        "PlainLiteral",
        "owl#Thing",
        "owl#Class",
    ] {
        assert!(!others.iter().any(|line| line.contains(name)), "{name}");
    }
}

/// `rdf:PlainLiteral` has text with and without a language, and nothing else.
#[test]
fn plain_literals_are_text_with_or_without_a_language() {
    let range = ":p rdfs:range rdf:PlainLiteral . :a :p ";
    let findings = |value: &str, options: &[&str]| {
        let lines = Engine::lines(options, &format!("{range}{value} ."));
        let found = lines
            .iter()
            .filter(|line| line.contains("#sourceConstraintComponent>"));
        found
            .filter(|line| line.contains("sourceConstraintComponent"))
            .count()
    };
    for text in [
        "\"a\"",
        "\"a\"@en",
        "\"a@\"^^rdf:PlainLiteral",
        "\"a@en\"^^rdf:PlainLiteral",
        "\"a\"^^xsd:token",
    ] {
        assert_eq!(findings(text, &[]), 0, "{text}");
    }
    // A base direction is part of the value, and these have none.
    for other in ["5", "true", "\"a\"@en--ltr", "\"a\"^^rdf:PlainLiteral"] {
        assert_eq!(findings(other, &[]), 1, "{other}");
        assert_eq!(findings(other, &["--rules", "rdfs"]), 0, "{other}");
        assert_eq!(
            findings(other, &["--ignore-datatype", "rdf:PlainLiteral"]),
            0,
            "{other}"
        );
    }
}
/// One text can be written with and without `rdf:PlainLiteral`.
#[test]
fn plain_literals_equal_the_text_that_they_write() {
    let equal = |left: &str, right: &str, options: &[&str]| {
        let input = format!(":p a owl:InverseFunctionalProperty . :a :p {left} . :b :p {right} .");
        let facts = Engine::facts(options, &input);
        facts.iter().any(|line| line.contains("#sameAs"))
    };
    let plain = |text: &str| format!("\"{text}\"^^rdf:PlainLiteral");
    for (left, right, same) in [
        ("\"a\"", plain("a@"), true),
        ("\"a\"@en", plain("a@en"), true),
        ("\"a\"@en", plain("a@EN"), true),
        (&plain("a@en"), plain("a@EN"), true),
        ("\"a\"^^xsd:token", plain("a@"), true),
        ("\"a\"@en", plain("a@"), false),
        ("\"a\"@en", plain("a@de"), false),
        ("\"a\"@en--ltr", plain("a@en"), false),
    ] {
        assert_eq!(equal(left, &right, &[]), same, "{left} {right}");
        assert!(
            !equal(left, &right, &["--rules", "owl-equality"]),
            "{left} {right}"
        );
    }
}

/// The page that explains OWL 2 RL has each rule, with the rule sets that have it.
#[test]
fn the_documentation_has_every_rule_and_its_rule_set() {
    let page = include_str!("../docs/owl2-rl.md");
    let (_, rules) = page.split_once("## All rules").unwrap();
    let (rules, _) = rules.split_once("## W3C test cases").unwrap();
    let mut documented = BTreeMap::new();
    for row in rules.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<_> = row.trim_matches('|').split('|').map(str::trim).collect();
        let name = |cell: &str| cell.trim_matches('`').to_owned();
        let blocks: BTreeSet<_> = cells[2].split(", ").map(name).collect();
        assert!(documented.insert(name(cells[0]), blocks).is_none(), "{row}");
    }
    let cases = Case::all().map(|case| {
        let blocks = case.blocks.iter().map(|block| (*block).to_owned());
        (case.rule.to_owned(), blocks.collect::<BTreeSet<_>>())
    });
    assert_eq!(documented.len(), 78);
    assert_eq!(documented, cases.collect());
}
