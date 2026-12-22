//! What the command reports about facts that contradict each other.
#![cfg(feature = "cli")]
mod consistency_support;
mod naive;
mod owl_support;
mod same_as_support;
use consistency_support::{
    ISSUE, RULES, SHACL, canonical, contradictions, expected, findings, least_names,
};
use same_as_support::{Names, Statements, found};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Output},
};

fn run(input: &Path, report: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--output-format", "nt", "--metadata-output"])
        .arg(report)
        .args(options)
        .arg(input)
        .output()
        .unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
#[test]
fn random_graphs_have_the_findings_that_plain_joins_find() {
    let directory = tempfile::tempdir().unwrap();
    let (input, report) = (
        directory.path().join("input.nt"),
        directory.path().join("report.nt"),
    );
    let seeds = std::env::var("IE_SEEDS").map_or(40, |seeds| seeds.parse().unwrap());
    let mut kinds = BTreeMap::<String, u64>::new();
    for seed in 0..seeds {
        let graph = contradictions(seed);
        let mut names = Names::default();
        let Some(expected) = expected(&graph, &mut names) else {
            continue;
        };
        std::fs::write(&input, graph.text()).unwrap();
        let least = {
            let output = run(
                &input,
                &report,
                &["--rules", RULES, "--same-as", "expanded"],
            );
            let closure = found(&output.stdout, &mut names);
            least_names(&mut names, &closure)
        };
        let mut reports = BTreeSet::new();
        for options in same_as_support::OPTIONS {
            let options = [&["--rules", RULES], options].concat();
            let output = run(&input, &report, &options);
            assert!(output.status.success(), "{output:?}");
            let text = std::fs::read_to_string(&report).unwrap();
            let shacl = text.lines().filter(|line| line.contains(ISSUE));
            reports.insert(shacl.count());
            let all: BTreeSet<_> = findings(&text, &mut names)
                .into_iter()
                .map(|finding| canonical(finding, &least))
                .collect();
            assert_eq!(all, expected, "seed {seed} {options:?}\n{}", graph.text());
        }
        assert_eq!(reports.len(), 1, "seed {seed}");
        let strict = run(&input, &report, &["--rules", RULES, "--strict"]);
        assert_eq!(strict.status.success(), expected.is_empty(), "seed {seed}");
        for (kind, ..) in expected {
            *kinds.entry(kind).or_default() += 1;
        }
    }
    assert_eq!(kinds.len(), 8, "{kinds:?}");
}

/// The same facts are inferred, and the report has the same bytes for any number of
/// workers and however little memory there is.
#[test]
fn the_check_changes_no_fact_and_its_order_does_not_depend_on_workers() {
    let directory = tempfile::tempdir().unwrap();
    let (input, report) = (
        directory.path().join("input.nt"),
        directory.path().join("report.nt"),
    );
    for seed in 100..110 {
        std::fs::write(&input, contradictions(seed).text()).unwrap();
        let mut results = BTreeSet::new();
        let mut errors_seen = BTreeSet::new();
        let without = [
            "--rules",
            "rdfs,owl-relational,owl-equality",
            "--no-metadata",
        ];
        let without = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(without)
            .args(["--output-format", "nt"])
            .arg(&input)
            .output()
            .unwrap();
        let sorted = |bytes: &[u8]| {
            let mut lines: Vec<_> = bytes.split(|b| *b == b'\n').map(Vec::from).collect();
            lines.sort_unstable();
            lines
        };
        for options in same_as_support::OPTIONS {
            let rules = [
                "--rules",
                "rdfs,owl-relational,owl-equality,owl-consistency",
            ];
            let output = run(&input, &report, &[&rules, options].concat());
            assert!(output.status.success(), "{output:?}");
            assert!(sorted(&output.stdout) == sorted(&without.stdout));
            let text = std::fs::read_to_string(&report).unwrap();
            let results_only = text.lines().filter(|line| line.contains(SHACL));
            let order: Vec<_> = results_only
                .filter(|line| !line.contains("#result> "))
                .map(|line| line.split_once(' ').unwrap().1.to_owned())
                .collect();
            results.insert(order);
            let strict = run(
                &input,
                &report,
                &[&rules[..], &["--strict"], options].concat(),
            );
            // Equalities that cannot be are printed as they are found.
            if !errors(&strict).contains("equal, which") {
                let lines = errors(&strict).lines();
                let lines = lines
                    .filter(|line| line.contains("contradict") || line.contains("inconsistent"));
                errors_seen.insert(lines.map(str::to_owned).collect::<Vec<_>>());
            }
        }
        assert_eq!(results.len(), 1, "seed {seed}");
        assert!(errors_seen.len() <= 1, "seed {seed}: {errors_seen:?}");
    }
}

const PREFIXES: &str = "@prefix : <urn:> . @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n";
fn turtle(text: &str, options: &[&str]) -> (Output, String) {
    let directory = tempfile::tempdir().unwrap();
    let (input, report) = (
        directory.path().join("input.trig"),
        directory.path().join("report.nt"),
    );
    std::fs::write(&input, format!("{PREFIXES}{text}")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--output-format", "nq", "--metadata-output"])
        .args([&report, &input])
        .args(options)
        .output()
        .unwrap();
    let report = std::fs::read_to_string(&report).unwrap_or_default();
    (output, report)
}

#[test]
fn a_strict_run_names_the_first_contradiction_and_fails() {
    let cases = [
        (
            ":p a owl:IrreflexiveProperty . :a :p :a .",
            "<urn:a> <urn:p> <urn:a> contradicts that the property is irreflexive",
        ),
        (
            ":p a owl:AsymmetricProperty . :a :p :b . :b :p :a .",
            "holds in both directions, but the property is asymmetric",
        ),
        (
            ":p owl:propertyDisjointWith :q . :a :p 1 ; :q 1 .",
            "also holds with <urn:q>, a disjoint property",
        ),
        (
            ":Cat owl:disjointWith :Dog . :K rdfs:subClassOf :Cat . :tom a :K, :Dog .",
            "a disjoint class",
        ),
        (":L owl:complementOf :D . :x a :L, :D .", "the complement"),
        (":x a owl:Nothing .", "which has no members"),
        (
            ":n owl:sourceIndividual :a ; owl:assertionProperty :p ; owl:targetValue 1 . :a :p 1 .",
            "is denied by the negative assertion <urn:n>",
        ),
        (
            ":C owl:maxCardinality 0 ; owl:onProperty :p . :a a :C ; :p 5 .",
            "is a value where <urn:C> allows none",
        ),
        (
            ":a owl:sameAs :b . :a owl:differentFrom :b .",
            "contradicts that the two are stated to be different",
        ),
    ];
    let rules = ["--rules", "rdfs-core,owl-consistency"];
    for (text, message) in cases {
        let (strict, _) = turtle(text, &[&rules[..], &["--strict"]].concat());
        assert_eq!(strict.status.code(), Some(1), "{strict:?}");
        assert!(errors(&strict).contains(message), "{strict:?}");
        assert!(errors(&strict).contains("inconsistent: "), "{strict:?}");
        assert!(
            !errors(&strict).contains("more contradictions"),
            "{strict:?}"
        );
        let (tolerant, report) = turtle(text, &rules);
        assert!(tolerant.status.success(), "{tolerant:?}");
        assert!(
            errors(&tolerant).contains("1 data quality findings\n"),
            "{tolerant:?}"
        );
        assert!(report.contains("<http://www.w3.org/ns/shacl#conforms> \"false\""));
        // The full closure reports the same.
        let (strict, _) = turtle(text, &["--rules", "rdfs,owl-consistency", "--strict"]);
        assert!(errors(&strict).contains(message), "{strict:?}");
        let (tolerant, _) = turtle(text, &["--rules", "rdfs,owl-consistency"]);
        assert!(
            errors(&tolerant).contains("1 data quality findings\n"),
            "{tolerant:?}"
        );
    }
    let (strict, _) = turtle(
        ":x a owl:Nothing . :y a owl:Nothing .",
        &[&rules[..], &["--strict"]].concat(),
    );
    assert!(errors(&strict).contains("<urn:x> "), "{strict:?}");
    assert!(errors(&strict).contains("there are more contradictions"));
}

#[test]
fn each_graph_is_checked_by_itself() {
    let text = ":g { :Cat owl:disjointWith :Dog . :tom a :Cat . }\n\
                :h { :tom a :Dog . }\n:k { :Cat owl:disjointWith :Dog . :tom a :Cat, :Dog . }";
    let (output, report) = turtle(text, &["--rules", "owl-consistency"]);
    assert!(
        errors(&output).contains("1 members of two disjoint classes"),
        "{output:?}"
    );
    assert_eq!(
        report
            .matches("data-quality#MemberOfDisjointClasses")
            .count(),
        1
    );
    let (strict, _) = turtle(text, &["--rules", "owl-consistency", "--strict"]);
    assert!(errors(&strict).contains("urn:k"), "{strict:?}");
}

/// Many classes and properties that are disjoint with each other, for which the checks
/// read the facts first. One thing is in every class, and most are in one. With the least
/// memory there is no room for the pairs of classes.
#[test]
fn many_disjoint_classes_and_properties_have_the_same_findings_in_any_run() {
    const CLASSES: u64 = 110;
    const PROPERTIES: u64 = 30;
    let mut numbers = owl_support::Numbers(5);
    let mut graph = Statements::default();
    let mut members = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for a in 0..CLASSES {
        for b in (a + 1)..CLASSES {
            graph.add(
                &format!("urn:c{a}"),
                "owl:disjointWith",
                &format!("urn:c{b}"),
            );
            if b < PROPERTIES {
                let [p, q] = [a, b].map(|number| format!("urn:p{number}"));
                graph.add(&q, "owl:propertyDisjointWith", &p);
            }
        }
        members.insert((0, a));
    }
    for x in 1..3000 {
        members.insert((x, numbers.below(CLASSES)));
        pairs.insert((x, numbers.below(9), numbers.below(PROPERTIES)));
        if numbers.below(50) == 0 {
            members.insert((x, numbers.below(CLASSES)));
            let (_, y, _) = *pairs.last().unwrap();
            pairs.insert((x, y, numbers.below(PROPERTIES)));
        }
    }
    for (x, class) in &members {
        graph.add(&format!("urn:x{x}"), "rdf:type", &format!("urn:c{class}"));
    }
    for (x, y, property) in &pairs {
        graph.add(
            &format!("urn:x{x}"),
            &format!("urn:p{property}"),
            &format!("urn:y{y}"),
        );
    }
    let mut names = Names::default();
    let mut name = |text: String| names.iri(&text);
    let rdf_type = name(format!("{}type", owl_support::RDF));
    let mut expected = BTreeSet::new();
    for (x, a) in &members {
        for (_, b) in members.range((*x, a + 1)..(x + 1, 0)) {
            let [x, a, b] = [
                format!("urn:x{x}"),
                format!("urn:c{a}"),
                format!("urn:c{b}"),
            ]
            .map(&mut name);
            expected.insert((
                "MemberOfDisjointClasses".to_owned(),
                [x, rdf_type, a],
                Some(b),
            ));
        }
    }
    for (x, y, p) in &pairs {
        for (_, _, q) in pairs.range((*x, *y, p + 1)..(*x, y + 1, 0)) {
            let terms = [
                format!("urn:x{x}"),
                format!("urn:p{p}"),
                format!("urn:y{y}"),
                format!("urn:p{q}"),
            ];
            let [x, p, y, q] = terms.map(&mut name);
            expected.insert(("DisjointPropertiesSharePair".to_owned(), [x, p, y], Some(q)));
        }
    }
    let least = BTreeMap::new();
    let expected: BTreeSet<_> = expected.into_iter().map(|f| canonical(f, &least)).collect();
    assert!(expected.len() > 6000, "{}", expected.len());
    let directory = tempfile::tempdir().unwrap();
    let (input, report) = (
        directory.path().join("input.nt"),
        directory.path().join("report.nt"),
    );
    std::fs::write(&input, graph.text()).unwrap();
    for rules in [
        "owl-consistency",
        "rdfs,owl-relational,owl-equality,owl-consistency",
    ] {
        for options in same_as_support::OPTIONS {
            let output = run(&input, &report, &[&["--rules", rules], options].concat());
            assert!(output.status.success(), "{output:?}");
            let text = std::fs::read_to_string(&report).unwrap();
            let found = findings(&text, &mut names).into_iter();
            let found: BTreeSet<_> = found.map(|f| canonical(f, &least)).collect();
            assert!(found == expected, "{rules} {options:?}: {}", found.len());
        }
    }
}
