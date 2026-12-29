//! Lists of classes, properties and terms that exclude each other.
#![cfg(feature = "cli")]
mod consistency_support;
mod naive;
mod nemo_support;
mod owl_support;
mod pair_support;
mod same_as_support;
mod support;
use consistency_support::{Finding, canonical, findings, least_names};
use datalog_structural_model::{ConstantSymbol, Literal, RuleHead, Term};
use inference_engine::reasoning::{
    OwlInconsistencyRule, OwlPairRule, OwlViolation, OwlViolationSink, Reasoner, ReasoningError,
    RuleBlock, RuleSelection,
};
use pair_support::Data;
use same_as_support::{Names, OPTIONS, Statements, all_rules, close, contradicts, found};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    num::NonZeroUsize,
    path::Path,
    process::{Command, Output},
};
use support::{Store, limits};

/// The same with Nemo, an engine that shares no code with this one. `IE_NEMO` names it. It
/// derives a fact about whatever two members of a list have in common.
#[test]
fn nemo_finds_a_contradiction_about_the_same_terms() {
    let Some(nemo) = nemo_support::Nemo::installed() else {
        return;
    };
    let blocks = [RuleBlock::RdfsCore, RuleBlock::OwlConsistency];
    let mut program = all_rules(&blocks.into_iter().collect());
    for rule in OwlPairRule::ALL {
        for length in 2..=4 {
            let length = NonZeroUsize::new(length).unwrap();
            for mut definition in rule.clause().rules(length).unwrap() {
                let last = definition.body.last().unwrap();
                let Literal::Positive(last) = last else {
                    unreachable!("positive clauses");
                };
                let mut head = last.clone();
                head.terms[1] = Term::Constant(ConstantSymbol::new(HIT));
                if rule == OwlPairRule::CaxAdc {
                    head.terms[2] = head.terms[0].clone();
                }
                definition.head = RuleHead::Atom(head);
                program.rules.push(definition);
            }
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let report = directory.path().join("report.nt");
    let mut agreed = 0;
    for seed in 1000..1025 {
        let mut data = Data::random(seed, false);
        // Nemo gives blank nodes other names, and makes literals with one value one term.
        let mut opaque = BTreeMap::new();
        let graph = data.graph.0.into_iter().map(|row| {
            row.map(|term| match term.starts_with('<') {
                true => term,
                false => {
                    let name = format!("<urn:opaque:{}>", opaque.len());
                    opaque.entry(term).or_insert(name).clone()
                }
            })
        });
        data.graph = Statements(graph.collect());
        std::fs::write(&input, data.graph.text()).unwrap();
        let mut names = Names::default();
        let closure = found(nemo.close(&program, &input, &[]).as_bytes(), &mut names);
        let hit = names.iri(HIT);
        let expected = closure.iter().filter(|[_, p, _]| *p == hit);
        let expected: BTreeSet<_> = expected.map(|[s, _, o]| [*s, *o]).collect();
        let output = run(&input, &report, &["--rules", "rdfs-core,owl-consistency"]);
        assert!(output.status.success(), "{output:?}");
        let text = std::fs::read_to_string(&report).unwrap();
        let own = findings(&text, &mut names).into_iter();
        let own = own.map(|(kind, [s, _, o], _)| match &*kind {
            "MemberOfDisjointClasses" => [s, s],
            _ => [s, o],
        });
        let own: BTreeSet<_> = own.collect();
        assert_eq!(own, expected, "seed {seed}\n{}", data.graph.text());
        agreed += own.len();
    }
    assert!(agreed > 50, "{agreed}");
}
const HIT: &str = "urn:hit";

/// Keeps every violation.
#[derive(Default)]
struct Kept(Vec<OwlViolation<u64>>);
impl OwlViolationSink for Kept {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, violation: OwlViolation<u64>) -> io::Result<()> {
        self.0.push(violation);
        Ok(())
    }
}
fn reported(violation: &OwlViolation<u64>) -> Finding {
    let kind = match violation.rule {
        OwlInconsistencyRule::Pair(OwlPairRule::PrpAdp) => "DisjointPropertiesSharePair",
        OwlInconsistencyRule::Pair(OwlPairRule::CaxAdc) => "MemberOfDisjointClasses",
        OwlInconsistencyRule::Pair(_) => "SameAndDifferent",
        rule => panic!("{rule:?} has nothing to find"),
    };
    let contradicted = violation.contradicted().copied();
    (kind.to_owned(), *violation.statement(), contradicted)
}

/// A caller's store, and the rules as they are written, agree with looking at each member.
#[tokio::test]
async fn a_library_run_reports_what_the_members_of_lists_have_in_common() {
    let blocks = [RuleBlock::RdfsCore, RuleBlock::OwlConsistency];
    let selection: RuleSelection = blocks.into_iter().collect();
    assert_eq!(selection.pair_checks().count(), 4);
    let reasoner = Reasoner::for_rules(&selection, limits(4000, 64, 10_000_000));
    let mut seen = BTreeMap::<OwlInconsistencyRule, usize>::new();
    for seed in 0..150 {
        let data = Data::random(seed, false);
        let mut store = Store::default();
        let mut names = Names::default();
        // The names of the store and those of the plain joins are the same numbers.
        for text in data.graph.0.iter().flatten() {
            if let Some(iri) = text.strip_prefix('<') {
                let iri = iri.trim_end_matches('>');
                assert_eq!(names.of(text), names.iri(iri));
            }
        }
        let facts = data.graph.facts(&mut names);
        let closure = close(&all_rules(&selection), &mut names, &facts);
        let number = |text: u64, store: &mut Store| match names.text(text).strip_prefix('<') {
            Some(iri) => store.iri(iri.trim_end_matches('>')),
            None => store.iri(names.text(text)),
        };
        let mut known = BTreeMap::new();
        for fact in &closure {
            for term in fact {
                known.insert(number(*term, &mut store), *term);
            }
        }
        for fact in &facts {
            let fact = fact.map(|term| number(term, &mut store));
            store.asserted.insert(fact);
        }
        let mut kept = Kept::default();
        reasoner
            .run_with_violations(&mut store, &mut kept)
            .await
            .unwrap();
        let least = BTreeMap::new();
        let mut all = BTreeSet::new();
        for violation in &kept.0 {
            *seen.entry(violation.rule).or_default() += 1;
            for premise in violation.premises.as_slice() {
                let premise = premise.map(|term| known[&term]);
                assert!(closure.contains(&premise), "seed {seed}: {violation:?}");
            }
            let (kind, statement, other) = reported(violation);
            let finding = (kind, statement.map(|t| known[&t]), other.map(|t| known[&t]));
            all.insert(canonical(finding, &least));
        }
        let expected = data.expected(&mut names, &closure);
        let expected: BTreeSet<_> = expected.into_iter().map(|f| canonical(f, &least)).collect();
        assert_eq!(all, expected, "seed {seed}\n{}", data.graph.text());
        // Everything that is reported is a match, and everything that matches is about
        // something that is reported.
        let pairs = data.pairs(&mut names, &closure);
        let pairs: BTreeSet<_> = pairs.into_iter().map(|f| canonical(f, &least)).collect();
        assert!(all.is_subset(&pairs), "seed {seed}");
        let about = |findings: &BTreeSet<Finding>| -> BTreeSet<_> {
            let about = |(kind, [s, _, o], _): &Finding| {
                (
                    kind.clone(),
                    *s,
                    (kind != "MemberOfDisjointClasses").then_some(*o),
                )
            };
            findings.iter().map(about).collect()
        };
        assert_eq!(about(&all), about(&pairs), "seed {seed}");
        let strict = reasoner.run(&mut store).await;
        assert_eq!(
            matches!(strict, Err(ReasoningError::Inconsistent)),
            !all.is_empty()
        );
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
}

fn run(input: &Path, report: &Path, options: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--output-format", "nt", "--metadata-output"])
        .arg(report)
        .args(options)
        .arg(input)
        .output();
    output.unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

/// The command finds the same with any number of workers and with the least memory.
#[test]
fn the_command_reports_what_the_members_of_lists_have_in_common() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let report = directory.path().join("report.nt");
    let seeds = std::env::var("IE_SEEDS").map_or(60, |seeds| seeds.parse().unwrap());
    let mut kinds = BTreeMap::<String, u64>::new();
    for seed in 0..seeds {
        let equal = seed % 2 == 1;
        let rules = if equal {
            "rdfs-core,owl-relational,owl-equality,owl-consistency"
        } else {
            "rdfs-core,owl-consistency"
        };
        let data = Data::random(seed, equal);
        let mut names = Names::default();
        let facts = data.graph.facts(&mut names);
        let blocks = rules.split(',').map(|name| name.parse().unwrap());
        let closure = close(&all_rules(&blocks.collect()), &mut names, &facts);
        if equal && contradicts(&mut names, &closure) {
            continue;
        }
        std::fs::write(&input, data.graph.text()).unwrap();
        let least = match equal {
            true => {
                let output = run(
                    &input,
                    &report,
                    &["--rules", rules, "--same-as", "expanded"],
                );
                let closure = found(&output.stdout, &mut names);
                least_names(&mut names, &closure)
            }
            false => BTreeMap::new(),
        };
        let expected = data.expected(&mut names, &closure);
        let expected: BTreeSet<_> = expected.into_iter().map(|f| canonical(f, &least)).collect();
        for options in OPTIONS {
            let output = run(&input, &report, &[&["--rules", rules], options].concat());
            assert!(output.status.success(), "{output:?}");
            let text = std::fs::read_to_string(&report).unwrap();
            let all = findings(&text, &mut names).into_iter();
            let all: BTreeSet<_> = all.map(|f| canonical(f, &least)).collect();
            assert_eq!(
                all,
                expected,
                "seed {seed} {options:?}\n{}",
                data.graph.text()
            );
        }
        let strict = run(&input, &report, &["--rules", rules, "--strict"]);
        assert_eq!(strict.status.success(), expected.is_empty(), "seed {seed}");
        for (kind, ..) in expected {
            *kinds.entry(kind).or_default() += 1;
        }
    }
    assert_eq!(kinds.len(), 3, "{kinds:?}");
}

const PREFIXES: &str = "@prefix : <urn:> . @prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
    @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n";
fn turtle(text: &str, options: &[&str]) -> (Output, String) {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.ttl");
    let report = directory.path().join("report.nt");
    std::fs::write(&input, format!("{PREFIXES}{text}")).unwrap();
    let output = run(&input, &report, options);
    let report = std::fs::read_to_string(&report).unwrap_or_default();
    (output, report)
}
fn lines(output: &Output) -> BTreeSet<&str> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .collect()
}
fn is_same(output: &Output, a: &str, b: &str) -> bool {
    let fact = |s, o| format!("<urn:{s}> <http://www.w3.org/2002/07/owl#sameAs> <urn:{o}> .");
    let lines = lines(output);
    lines.contains(&*fact(a, b)) || lines.contains(&*fact(b, a))
}

/// Names in one `owl:AllDifferent` are not made equal, as with `owl:differentFrom`.
#[test]
fn members_of_a_list_of_different_terms_stay_apart() {
    let people = ":mbox a owl:InverseFunctionalProperty .\n\
        :ann :mbox :m . :bea :mbox :m . :cas :mbox :other . :dan :mbox :other .\n";
    for list in ["members", "distinctMembers"] {
        let text = format!("{people}[] a owl:AllDifferent ; owl:{list} ( :ann :bea :eva ) .");
        for options in OPTIONS {
            let (output, report) = turtle(&text, options);
            assert!(!is_same(&output, "ann", "bea"), "{output:?}");
            assert!(is_same(&output, "cas", "dan"), "{output:?}");
            assert!(
                errors(&output).contains("1 data quality finding"),
                "{output:?}"
            );
            assert_eq!(report.matches("SameAndDifferent").count(), 1);
        }
        let (strict, _) = turtle(&text, &["--strict"]);
        assert_eq!(strict.status.code(), Some(1));
        assert!(
            errors(&strict).contains("are stated to be different"),
            "{strict:?}"
        );
        // The rules that make the names equal do not know such a list.
        let (alone, _) = turtle(&text, &["--rules", "owl-equality"]);
        assert!(is_same(&alone, "ann", "bea"), "{alone:?}");
    }
    // By way of a third name, and in lists that are not the same.
    let text = ":ann owl:sameAs :x . :x owl:sameAs :bea . :cas owl:sameAs :eva .\n\
        [] a owl:AllDifferent ; owl:members ( :ann :bea :cas ) .\n\
        [] a owl:AllDifferent ; owl:members ( :eva :fay ) .";
    for options in OPTIONS {
        let (output, _) = turtle(text, options);
        assert!(!is_same(&output, "ann", "bea"), "{output:?}");
        assert!(is_same(&output, "cas", "eva"), "{output:?}");
        assert!(
            errors(&output).contains("1 data quality finding"),
            "{output:?}"
        );
    }
}

/// A term is the same as itself, and a literal as another one with its value. So a list of
/// different terms cannot have one twice, also if nothing else in the graph is equal.
#[test]
fn a_list_of_different_terms_cannot_have_one_twice() {
    for list in ["members", "distinctMembers"] {
        for (members, count) in [
            (":a :a", 1),
            (":a :b :a", 1),
            ("1 01", 1),
            (":a 1 :b 01", 1),
            ("1 01 1", 2),
            ("1 01 2 001 02", 3),
            ("\"x\" \"x\"", 1),
            (":a :b", 0),
            ("1 2", 0),
            ("1 \"1\"", 0),
            (":a", 0),
            ("", 0),
        ] {
            let text = format!("[] a owl:AllDifferent ; owl:{list} ( {members} ) .");
            // The second is a reason to look for equal terms, but not for equal values.
            for other in ["", ":x owl:differentFrom :y .", ":x owl:sameAs :y ."] {
                for options in OPTIONS {
                    let (output, report) = turtle(&format!("{text} {other}"), options);
                    let found = report.matches("SameAndDifferent").count();
                    assert_eq!(found, count, "{members} {other} {options:?}: {output:?}");
                }
            }
            let (strict, _) = turtle(&text, &["--strict"]);
            assert_eq!(strict.status.success(), count == 0, "{members}: {strict:?}");
        }
    }
}

/// A class or property that is twice in a list excludes itself, which is no contradiction
/// until it has a member or a statement.
#[test]
fn a_repeated_class_or_property_has_no_member() {
    let classes = "[] a owl:AllDisjointClasses ; owl:members ( :A :B :A ) .";
    let properties = "[] a owl:AllDisjointProperties ; owl:members ( :p :q :p ) .";
    for (list, fact, kind) in [
        (classes, ":x a :A .", "MemberOfDisjointClasses"),
        (properties, ":x :p :y .", "DisjointPropertiesSharePair"),
    ] {
        for options in OPTIONS {
            let (output, report) = turtle(list, options);
            assert!(!report.contains(kind), "{output:?}");
            let (output, report) = turtle(&format!("{list} {fact}"), options);
            assert_eq!(report.matches(kind).count(), 1, "{output:?}");
        }
    }
}

/// No pair is written down, so a long list takes as long as its members.
#[test]
fn long_lists_are_compared_without_pairs() {
    const NAMES: usize = 60_000;
    let mut data = Data {
        graph: Statements::default(),
        lists: Vec::new(),
    };
    let names = |kind: &str| (0..NAMES).map(|n| format!("urn:{kind}{n}")).collect();
    data.list(3, names("c"));
    data.list(0, names("x"));
    for n in 0..NAMES {
        data.graph
            .add(&format!("urn:x{n}"), "rdf:type", &format!("urn:c{n}"));
    }
    data.graph.add("urn:x5", "rdf:type", "urn:c59999");
    data.graph.add("urn:x7", "owl:sameAs", "urn:x40000");
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let report = directory.path().join("report.nt");
    std::fs::write(&input, data.graph.text()).unwrap();
    for options in [&["--workers", "4"][..], &["--max-memory", "1"]] {
        let output = run(&input, &report, options);
        assert!(output.status.success(), "{output:?}");
        assert!(
            errors(&output).contains("2 data quality findings"),
            "{output:?}"
        );
        let report = std::fs::read_to_string(&report).unwrap();
        for kind in ["SameAndDifferent", "MemberOfDisjointClasses"] {
            assert_eq!(report.matches(kind).count(), 1, "{kind}");
        }
    }
}

#[test]
fn a_list_that_is_none_is_a_finding_about_the_list() {
    let text = "[] a owl:AllDisjointClasses ; owl:members ( :C :D ) . :x a :C , :D .\n\
        :broken a owl:AllDisjointClasses ; owl:members :nothing . :y a :E .\n\
        :other owl:members :nothing .";
    let (output, report) = turtle(text, &[]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        errors(&output).contains("1 OWL list with a missing item or end"),
        "{output:?}"
    );
    assert_eq!(report.matches("MemberOfDisjointClasses").count(), 1);
    let (strict, _) = turtle(&text.replace(":x a :C , :D .", ""), &["--strict"]);
    assert!(!strict.status.success());
    assert!(errors(&strict).contains("malformed list"), "{strict:?}");
}
