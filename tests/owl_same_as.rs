//! `owl:sameAs` through representatives gives what the plain rules of OWL 2 RL give.
#![cfg(feature = "cli")]
#[expect(dead_code, reason = "the command keeps no proofs to check")]
mod naive;
mod owl_support;
mod same_as_support;
use datalog_structural_model::{ConstantSymbol, Literal, Program, Term};
use inference_engine::reasoning::{RuleBlock, RuleSelection};
use naive::Triple;
use owl_support::Numbers;
use rdf_reasoning::RuleId;
use same_as_support::{Generator, Names, OPTIONS, Statements, close, command, found, program};
use std::collections::{BTreeMap, BTreeSet};

fn blocks() -> RuleSelection {
    let blocks = [
        RuleBlock::RdfsCore,
        RuleBlock::OwlRelational,
        RuleBlock::OwlEquality,
    ];
    blocks.into_iter().collect()
}
/// Data with equal resources, properties, classes and literals, and in some graphs
/// with other names for the terms that the rules read.
fn equalities(seed: u64) -> Statements {
    let mut numbers = Numbers(seed);
    let names = [4, 6, 10][numbers.below(3) as usize];
    let size = [8, 14, 24][numbers.below(3) as usize];
    let mut g = Generator { numbers, names };
    let renamed = g.numbers.below(3) == 0;
    let mut graph = Statements::default();
    while graph.0.len() < size {
        let (x, p, c) = (g.resource(), g.property(), g.class());
        match g.numbers.below(20) {
            0..3 => graph.add(&x, "owl:sameAs", &g.object()),
            3 => graph.add(&p, "owl:sameAs", &g.property()),
            4 => graph.add(&c, "owl:sameAs", &g.class()),
            5 | 6 => {
                let kinds = [
                    "owl:FunctionalProperty",
                    "owl:InverseFunctionalProperty",
                    "owl:TransitiveProperty",
                    "owl:SymmetricProperty",
                ];
                graph.add(&p, "rdf:type", g.pick(&kinds));
            }
            7 => graph.add(&c, "rdfs:subClassOf", &g.class()),
            8 => {
                let property = g.pick(&["rdfs:domain", "rdfs:range"]);
                graph.add(&p, property, &c);
            }
            9 => graph.add(&p, "owl:inverseOf", &g.property()),
            10 => graph.add(&p, "rdfs:subPropertyOf", "owl:sameAs"),
            11 => graph.add(&x, "rdf:type", &c),
            12 if renamed => {
                let same = g.pick(&[
                    "owl:FunctionalProperty",
                    "owl:InverseFunctionalProperty",
                    "owl:TransitiveProperty",
                    "owl:sameAs",
                    "owl:differentFrom",
                    "rdf:type",
                ]);
                let other = [x, p, c][g.numbers.below(3) as usize].clone();
                graph.add(&other, "owl:sameAs", same);
            }
            13 if g.numbers.below(4) == 0 => graph.add(&x, "owl:differentFrom", &g.resource()),
            _ => graph.add(&x, &p, &g.object()),
        }
    }
    graph
}

/// Terms that a closure makes equal although they are different.
fn contradicts(names: &mut Names, closure: &BTreeSet<Triple>) -> bool {
    let same_as = names.of(&Statements::expand("owl:sameAs"));
    let different = names.of(&Statements::expand("owl:differentFrom"));
    closure.iter().any(|[s, p, o]| {
        let values = [names.value(*s), names.value(*o)];
        let unlike = values.iter().all(Option::is_some) && values[0] != values[1];
        *p == same_as && (unlike || closure.contains(&[*s, different, *o]))
    })
}

#[test]
fn random_graphs_have_the_closure_of_the_plain_rules() {
    let directory = tempfile::tempdir().unwrap();
    let program = program(&blocks(), |_| true);
    let (mut agreed, mut contradictions) = (0, 0);
    for seed in 0..32 {
        let graph = equalities(seed);
        let input = directory.path().join("input.nt");
        std::fs::write(&input, graph.text()).unwrap();
        let mut names = Names::default();
        let facts = graph.facts(&mut names);
        let mut expected = close(&program, &mut names, &facts);
        let contradiction = contradicts(&mut names, &expected);
        expected.retain(|fact| names.is_rdf(fact));
        for options in OPTIONS {
            let rules = ["--rules", "rdfs-core,owl-relational,owl-equality"];
            let output = command(&input, &[&rules, options].concat());
            let errors = String::from_utf8_lossy(&output.stderr);
            if errors.contains("their meaning in RDF is fixed") {
                // Two names of RDF, of which the graphs have few.
                assert!(!output.status.success());
                break;
            }
            assert!(output.status.success(), "seed {seed}: {errors}");
            assert_eq!(
                errors.contains("equalities of"),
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
    for _ in 0..24 {
        let x = g.resource();
        match g.numbers.below(8) {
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
            let rules = ["--rules", "rdfs-core,owl-relational,owl-equality"];
            let output = command(&input, &[&rules, options].concat());
            let errors = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(output.status.success(), "{errors}");
            let findings = errors.lines().filter(|line| line.contains("equalities of"));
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
        for (property, term, value) in [("urn:p0", 0, 2), ("urn:p1", 2, 0)] {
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
