//! `owl:sameAs` through representatives gives what the plain rules of OWL 2 RL give.
#![cfg(feature = "cli")]
mod naive;
mod nemo_support;
mod owl_support;
mod same_as_support;
use datalog_structural_model::{ConstantSymbol, Literal, Program, Term};
use naive::Triple;
use owl_support::Numbers;
use rdf_reasoning::RuleId;
use same_as_support::{
    EQUALITIES, EXPANDED, Generator, Names, ONES, OPTIONS, Statements, all_rules, blocks, close,
    command, contradicts, equalities, found, naive, program,
};
use std::collections::{BTreeMap, BTreeSet};

/// Two names of RDF would be equal.
const FIXED: &str = " of terms with a fixed meaning";

#[test]
fn random_graphs_have_the_closure_of_the_plain_rules() {
    let directory = tempfile::tempdir().unwrap();
    let program = all_rules(&blocks());
    let (mut agreed, mut contradictions) = (0, 0);
    // Few graphs have a contradiction. These do, and are small.
    let contradicting = [39, 43, 49, 112, 121, 163];
    for seed in (0..32).chain(contradicting) {
        let graph = equalities(seed);
        let input = directory.path().join("input.nt");
        std::fs::write(&input, graph.text()).unwrap();
        let mut names = Names::default();
        let facts = graph.facts(&mut names);
        // Beyond this the plain evaluation of a key takes minutes.
        let plain = naive(&program, &mut names);
        let Some(mut expected) = plain.close_within(&facts, 3000) else {
            continue;
        };
        let contradiction = contradicts(&mut names, &expected);
        expected.retain(|fact| names.is_rdf(fact));
        for options in OPTIONS {
            let output = command(&input, &[&EXPANDED, options].concat());
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "seed {seed}: {errors}");
            if errors.contains(FIXED) {
                // Two names of RDF, of which the graphs have few.
                break;
            }
            assert_eq!(
                EQUALITIES.iter().any(|some| errors.contains(some)),
                contradiction,
                "seed {seed}: {errors}"
            );
            if !contradiction {
                let found = found(&output.stdout, &mut names);
                assert_eq!(found, expected, "seed {seed} {options:?}");
                agreed += 1;
            }
            contradictions += usize::from(contradiction);
        }
    }
    assert!(
        agreed > 50 && contradictions > 12,
        "{agreed} {contradictions}"
    );
}

/// Set `IE_NEMO` to compare with Nemo as well. It reads each term as an opaque IRI,
/// because it would make literals with the same value one term.
#[test]
fn random_graphs_agree_with_nemo() {
    let Some(nemo) = nemo_support::Nemo::installed() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let program = all_rules(&blocks());
    let mut agreed = 0;
    for seed in 500..540 {
        let graph = equalities(seed);
        let mut names = Names::default();
        let facts = graph.facts(&mut names);
        let plain = naive(&program, &mut names);
        if plain.close_within(&facts, 500).is_none() {
            // Nemo needs minutes for these.
            continue;
        }
        let opaque = |names: &Names, term: u64| match names.text(term) {
            iri if iri.starts_with('<') => iri.to_owned(),
            _ => format!("<urn:opaque:{term}>"),
        };
        let [input, encoded] = ["input.nt", "encoded.nt"].map(|name| directory.path().join(name));
        std::fs::write(&input, graph.text()).unwrap();
        // That literals have one value is a given fact, since Nemo sees no literals.
        let equal = plain.equal_values(&facts);
        let rows = facts.iter().chain(&equal);
        let rows = rows.map(|row| row.map(|t| opaque(&names, t)));
        let rows = rows.map(|row| row.join(" ") + " .\n");
        std::fs::write(&encoded, rows.collect::<String>()).unwrap();
        let ones = ONES.map(|one| names.of(one)).map(|one| opaque(&names, one));
        let mut term = |text: &str| match text.strip_prefix("<urn:opaque:") {
            Some(number) => number.trim_end_matches('>').parse().unwrap(),
            None => names.of(text),
        };
        let mut expected = BTreeSet::new();
        for line in nemo.close(&program, &encoded, &ones).lines() {
            let mut terms = line.trim_end_matches(['.', ' ']).split(' ');
            expected.insert([(); 3].map(|()| term(terms.next().unwrap())));
        }
        if contradicts(&mut names, &expected) {
            continue;
        }
        expected.retain(|fact| names.is_rdf(fact));
        let output = command(&input, &EXPANDED);
        assert!(output.status.success());
        if !String::from_utf8_lossy(&output.stderr).contains(FIXED) {
            assert_eq!(found(&output.stdout, &mut names), expected, "seed {seed}");
            agreed += 1;
        }
    }
    println!("{agreed} graphs agree");
    assert!(agreed > 15, "{agreed}");
}

/// Statements of which some make different terms equal. Each term gets a fact that
/// shows in the output which terms it is equal to.
fn contradictions(seed: u64) -> Statements {
    let mut g = Generator {
        numbers: Numbers(seed),
        names: 6,
    };
    let mut graph = Statements::default();
    graph.add("urn:p0", "rdf:type", "owl:FunctionalProperty");
    graph.add("urn:p1", "rdf:type", "owl:InverseFunctionalProperty");
    graph.add("urn:p2", "rdfs:subPropertyOf", "owl:sameAs");
    graph.add("urn:one", "owl:onProperty", "urn:p3");
    graph.add("urn:one", "owl:maxCardinality", ONES[0]);
    graph.add("urn:keyed", "owl:hasKey", "urn:key");
    graph.add("urn:key", "rdf:first", "urn:p4");
    graph.add("urn:key", "rdf:rest", "rdf:nil");
    for _ in 0..28 {
        let x = g.resource();
        match g.numbers.below(10) {
            8 => {
                graph.add(&x, "rdf:type", "urn:one");
                graph.add(&x, "urn:p3", &g.object());
            }
            9 => {
                graph.add(&x, "rdf:type", "urn:keyed");
                graph.add(&x, "urn:p4", &g.resource());
            }
            0 | 1 => graph.add(&x, "owl:sameAs", &g.object()),
            2 | 3 => graph.add(&x, "owl:differentFrom", &g.resource()),
            4 => graph.add(&x, "urn:p2", &g.object()),
            5 => graph.add(&x, "urn:p1", &g.resource()),
            _ => graph.add(&x, "urn:p0", &g.object()),
        }
    }
    let differs = |[s, p, o]: &[String; 3]| p.contains("differentFrom") && s == o;
    graph.0.retain(|row| !differs(row));
    let terms: BTreeSet<_> = graph
        .0
        .iter()
        .flat_map(|[s, _, o]| [s, o])
        .cloned()
        .collect();
    for term in terms {
        if term.starts_with(['_', '"']) || term.starts_with("<urn:x") {
            graph.add(&format!("urn:of-{}", hex(&term)), "urn:has", &term);
        }
    }
    graph
}
fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// The classes that the output shows, and how they may differ.
struct Partition {
    class: BTreeMap<u64, BTreeSet<u64>>,
    different: BTreeSet<[u64; 2]>,
}
impl Partition {
    fn read(names: &mut Names, graph: &Statements, output: &BTreeSet<Triple>) -> Self {
        let has = names.iri("urn:has");
        let mut class = BTreeMap::new();
        for [holder, p, term] in graph.facts(names) {
            if p == has {
                let rows = output.iter().filter(|[s, p, _]| *s == holder && *p == has);
                class.insert(term, rows.map(|[_, _, o]| *o).collect());
            }
        }
        let different = names.of(&Statements::expand("owl:differentFrom"));
        let rows = output.iter().filter(|[_, p, _]| *p == different);
        let different = rows.flat_map(|[s, _, o]| [[*s, *o], [*o, *s]]).collect();
        Self { class, different }
    }
    fn equal(&self, a: u64, b: u64) -> bool {
        a == b || self.class.get(&a).is_some_and(|class| class.contains(&b))
    }
    /// Whether two classes cannot be one.
    fn conflict(&self, names: &Names, a: u64, b: u64) -> bool {
        self.class[&a].iter().any(|a| {
            self.class[&b].iter().any(|b| {
                let values = [names.value(*a), names.value(*b)];
                let known = values.iter().all(Option::is_some);
                self.different.contains(&[*a, *b]) || (known && values[0] != values[1])
            })
        })
    }
    /// Values of a unique property are one class, or at least each is unlike one.
    fn check_unique(&self, names: &Names, values: &BTreeSet<u64>) {
        let unlike = |center: &u64| {
            let mut others = values.iter().filter(|value| !self.equal(*center, **value));
            others.all(|value| self.conflict(names, *center, *value))
        };
        assert!(values.iter().any(unlike), "values stay apart for no reason");
    }
}

/// The rules that do not make terms equal. Those that copy facts to equal terms read
/// `urn:link`, which has only the equalities that were made.
fn copying() -> Program {
    let merging = [
        RuleId::EqSym,
        RuleId::EqTrans,
        RuleId::PrpFp,
        RuleId::PrpIfp,
    ];
    let mut program = program(&blocks(), |rule| !merging.contains(&rule));
    for rule in &mut program.rules {
        for literal in &mut rule.body {
            let Literal::Positive(atom) = literal else {
                unreachable!("positive clauses");
            };
            for term in &mut atom.terms {
                if matches!(term, Term::Constant(iri) if iri.as_str().ends_with("#sameAs")) {
                    *term = Term::Constant(ConstantSymbol::new("urn:link"));
                }
            }
        }
    }
    program
}

/// Every equality that can be is made, every other one is reported and not made, and
/// the output is the closure under exactly those that were made.
#[test]
fn contradicting_equalities_are_left_out_and_nothing_else() {
    let directory = tempfile::tempdir().unwrap();
    let program = copying();
    let mut reported = 0;
    for seed in 0..24 {
        let graph = contradictions(seed);
        let input = directory.path().join("input.nt");
        std::fs::write(&input, graph.text()).unwrap();
        let mut names = Names::default();
        let mut outputs = BTreeSet::new();
        for options in OPTIONS {
            let output = command(&input, &[&EXPANDED, options].concat());
            let errors = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(output.status.success(), "{errors}");
            let findings = errors
                .lines()
                .filter(|line| EQUALITIES.iter().any(|some| line.contains(some)));
            let findings: Vec<_> = findings.map(str::to_owned).collect();
            outputs.insert((found(&output.stdout, &mut names), findings));
        }
        assert_eq!(outputs.len(), 1, "seed {seed} depends on the workers");
        let (output, findings) = outputs.pop_first().unwrap();
        reported += usize::from(!findings.is_empty());

        let partition = Partition::read(&mut names, &graph, &output);
        for (term, class) in &partition.class {
            assert!(class.iter().all(|other| partition.class[other] == *class));
            assert!(!partition.conflict(&names, *term, *term), "seed {seed}");
        }
        let same_as = names.of(&Statements::expand("owl:sameAs"));
        let asserted = graph.facts(&mut names);
        let crosses = |[s, p, o]: &Triple| *p == same_as && !partition.equal(*s, *o);
        let mut facts: BTreeSet<_> = asserted.iter().filter(|f| !crosses(f)).copied().collect();
        let links = partition.class.iter();
        let links = links.flat_map(|(a, class)| class.iter().map(move |b| [*a, *b]));
        let link = names.iri("urn:link");
        facts.extend(links.flat_map(|[a, b]| [[a, same_as, b], [a, link, b]]));
        let mut expected = close(&program, &mut names, &facts);
        let crossing: Vec<_> = expected.iter().filter(|f| crosses(f)).copied().collect();
        for [s, _, o] in asserted.iter().chain(&crossing).filter(|f| crosses(f)) {
            assert!(partition.conflict(&names, *s, *o), "seed {seed}");
            assert!(!findings.is_empty(), "seed {seed}");
        }
        for (property, term, value) in [
            ("urn:p0", 0, 2),
            ("urn:p1", 2, 0),
            ("urn:p3", 0, 2),
            ("urn:p4", 2, 0),
        ] {
            let property = names.iri(property);
            let mut values = BTreeMap::<u64, BTreeSet<u64>>::new();
            for fact in expected.iter().filter(|[_, p, _]| *p == property) {
                values.entry(fact[term]).or_default().insert(fact[value]);
            }
            for values in values.values() {
                partition.check_unique(&names, values);
            }
        }
        // What the rules say about the name of the links is not in the output.
        expected.retain(|fact| names.is_rdf(fact) && !crosses(fact) && !fact.contains(&link));
        expected.extend(asserted);
        let more: Vec<_> = output.difference(&expected).collect();
        let fewer: Vec<_> = expected.difference(&output).collect();
        let row = |f: &&Triple| f.map(|term| names.text(term)).join(" ");
        let [more, fewer] = [more, fewer].map(|f| f.iter().map(row).collect::<Vec<_>>());
        assert!(
            more.is_empty() && fewer.is_empty(),
            "seed {seed}: {more:#?} {fewer:#?}"
        );
    }
    assert!(reported > 12, "{reported}");
}
