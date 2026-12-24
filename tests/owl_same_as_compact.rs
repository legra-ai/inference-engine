//! `--same-as compact` writes each fact once, and loses nothing.
#![cfg(feature = "cli")]
mod naive;
mod owl_support;
mod same_as_support;
use naive::Triple;
use same_as_support::{
    EQUALITIES, EXPANDED, Names, OPTIONS, Statements, all_rules, blocks, classes, close, command,
    equalities, found, shuffled, spellings::Spellings,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Output,
};

const RULES: [&str; 2] = ["--rules", "rdfs-core,owl-relational,owl-equality"];
const COMPACT: [&str; 2] = ["--same-as", "compact"];

fn compact(input: &Path, options: &[&str]) -> Output {
    command(input, &[&RULES, &COMPACT, options].concat())
}
#[test]
fn the_compact_output_says_the_same_and_does_not_depend_on_the_order() {
    let directory = tempfile::tempdir().unwrap();
    let program = all_rules(&blocks());
    let (mut agreed, mut smaller) = (0, 0);
    for seed in 700..740 {
        let graph = equalities(seed);
        let input = directory.path().join("input.nt");
        std::fs::write(&input, graph.text()).unwrap();
        let expanded = command(&input, &EXPANDED);
        let errors = String::from_utf8_lossy(&expanded.stderr);
        if !expanded.status.success() || EQUALITIES.iter().any(|some| errors.contains(some)) {
            continue;
        }
        let mut names = Names::default();
        let expanded = found(&expanded.stdout, &mut names);
        let facts = found(&compact(&input, &[]).stdout, &mut names);
        let mut closed = close(&program, &mut names, &facts);
        let spellings = Spellings::of_closure(&mut names, &closed);
        closed.retain(|fact| names.is_rdf(fact));
        assert_eq!(closed, expanded, "seed {seed}");
        // No other fact has a term that is only equal to a name.
        let classes = classes(&mut names, &facts);
        let members: BTreeSet<_> = classes.values().flatten().collect();
        let same_as = names.of(&Statements::expand("owl:sameAs"));
        for [s, p, o] in &facts {
            assert!(!classes.contains_key(s) || !members.contains(s));
            assert!(*p == same_as || ![s, p, o].iter().any(|t| members.contains(t)));
        }
        for (name, members) in &classes {
            let kind = |term: &u64| match names.text(*term) {
                iri if iri.starts_with("<http") => (0, iri),
                iri if iri.starts_with('<') => (1, iri),
                blank if blank.starts_with("_:") => (2, blank),
                literal => (3, literal),
            };
            assert!(members.iter().all(|member| kind(name) < kind(member)));
        }
        for (order, options) in OPTIONS.iter().enumerate() {
            std::fs::write(&input, shuffled(&graph.text(), order as u64)).unwrap();
            let output = compact(&input, options);
            assert_eq!(found(&output.stdout, &mut names), facts, "seed {seed}");
        }
        let inferred = compact(&input, &["--emit", "inferred"]);
        let inferred = found(&inferred.stdout, &mut names);
        let input = graph.facts(&mut names);
        let expected: BTreeSet<_> = facts.difference(&input).copied().collect();
        assert_eq!(inferred, expected, "seed {seed}");
        // Two facts with one value are two facts of the input, maybe with other names.
        let name = |term: u64| {
            let named = classes.iter().find(|(_, members)| members.contains(&term));
            named.map_or(term, |(name, _)| *name)
        };
        let named: BTreeSet<_> = input
            .iter()
            .map(|[s, p, o]| [name(*s), name(*p), *o])
            .collect();
        let mut alike = BTreeMap::<Triple, Vec<Triple>>::new();
        // A name that equals a value has a link to each spelling.
        for fact in facts.iter().filter(|[_, p, _]| *p != same_as) {
            let one = spellings.respell(&[*fact].into());
            alike.entry(*one.first().unwrap()).or_default().push(*fact);
        }
        let repeated = alike.values().filter(|facts| facts.len() > 1).flatten();
        repeated.for_each(|fact| assert!(named.contains(fact), "seed {seed}"));
        agreed += 1;
        smaller += usize::from(facts.len() * 2 < expanded.len());
    }
    assert!(agreed > 15 && smaller > 5, "{agreed} {smaller}");
}

#[test]
fn what_cannot_be_equal_stays_in_the_compact_output_as_it_was() {
    let mut graph = Statements::default();
    graph.add("urn:b", "owl:sameAs", "urn:a");
    graph.add("urn:b", "owl:sameAs", "urn:c");
    graph.add("urn:a", "owl:differentFrom", "urn:c");
    graph.add("urn:b", "urn:p", "\"1\"");
    graph.add("urn:l", "owl:sameAs", "\"1\"");
    graph.add("_:b", "owl:sameAs", "_:c");
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    std::fs::write(&input, graph.text()).unwrap();
    let output = command(&input, &["--rules", "owl-equality", "--same-as", "compact"]);
    assert!(output.status.success(), "{output:?}");
    let mut names = Names::default();
    let mut expected = Statements::default();
    // The first two are equal, by the statement that comes first.
    let statements = String::from_utf8(output.stdout.clone()).unwrap();
    let (one, other) =
        if statements.contains("<urn:b> <http://www.w3.org/2002/07/owl#sameAs> <urn:a>") {
            ("urn:a", "urn:c")
        } else {
            ("urn:b", "urn:a")
        };
    assert_eq!((one, other), ("urn:a", "urn:c"), "{statements}");
    expected.add("urn:b", "owl:sameAs", "urn:a");
    expected.add("urn:b", "owl:sameAs", "urn:c");
    expected.add("urn:a", "owl:differentFrom", "urn:c");
    expected.add("urn:a", "urn:p", "urn:l");
    expected.add("urn:l", "owl:sameAs", "\"1\"");
    expected.add("_:c", "owl:sameAs", "_:b");
    let expected = expected.facts(&mut names);
    assert_eq!(found(&output.stdout, &mut names), expected, "{statements}");
}

#[test]
fn a_form_needs_equality() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    std::fs::write(&input, "").unwrap();
    for form in ["linked", "compact", "expanded"] {
        let output = command(&input, &["--rules", "rdfs", "--same-as", form]);
        assert!(!output.status.success());
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(errors.contains("requires --rules owl-equality"), "{errors}");
    }
}
