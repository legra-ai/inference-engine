//! The command skips a rule in a round in which one of its premises has no row. These
//! graphs give a rule its last premise late, in every way that would be missed if a
//! rule stayed skipped or if older rows were forgotten.
#![cfg(feature = "cli")]
#[expect(dead_code, reason = "the command keeps no proofs to check")]
mod naive;
mod owl_support;
use datalog_structural_model::{Atom, Literal, Program, Term};
use inference_engine::reasoning::{RuleBlock, RuleSelection};
use naive::{Naive, Triple};
use owl_support::{Numbers, OWL, RDF, RDFS};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    process::Command,
};

const OPTIONS: [&[&str]; 3] = [
    &["--workers", "1"],
    &["--workers", "5"],
    &["--max-memory", "1"],
];

fn program() -> Program {
    let blocks = [RuleBlock::RdfsCore, RuleBlock::OwlRelational];
    let rules = blocks.into_iter().collect::<RuleSelection>();
    Program {
        rules: rules.rules().map(|rule| rule.definition()).collect(),
    }
}
/// Numbers for IRIs.
#[derive(Default)]
struct Names(BTreeMap<String, u64>);
impl Names {
    fn of(&mut self, iri: &str) -> u64 {
        let next = self.0.len() as u64;
        *self.0.entry(iri.to_owned()).or_insert(next)
    }
}
/// Isolated graphs of IRIs, by name.
type Graphs = BTreeMap<String, Vec<[String; 3]>>;

fn quads(graphs: &Graphs) -> String {
    let mut text = String::new();
    for (name, rows) in graphs {
        for [s, p, o] in rows {
            writeln!(text, "<{s}> <{p}> <{o}> <{name}> .").unwrap();
        }
    }
    text
}
/// Compare the command with the naive evaluation of each graph.
fn check(graphs: &Graphs) {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nq");
    std::fs::write(&input, quads(graphs)).unwrap();
    let (program, mut names) = (program(), Names::default());
    let mut expected = BTreeMap::new();
    for (name, rows) in graphs {
        let facts = rows
            .iter()
            .map(|row| row.each_ref().map(|iri| names.of(iri)));
        let facts = facts.collect::<BTreeSet<Triple>>();
        let naive = Naive::new(&program, |iri| names.of(iri));
        expected.insert(name.clone(), naive.close(&facts));
    }
    for options in OPTIONS {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--no-metadata", "--quiet", "--output-format", "nq"])
            .args(["--rules", "rdfs-core,owl-relational"])
            .args(options)
            .arg(&input)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        let mut found: BTreeMap<_, BTreeSet<Triple>> = BTreeMap::new();
        for line in String::from_utf8(output.stdout).unwrap().lines() {
            let terms = line.trim_end_matches(" .").split(' ');
            let terms: Vec<_> = terms.map(|t| t.trim_matches(['<', '>'])).collect();
            let [s, p, o, graph] = terms[..] else {
                panic!("{line}");
            };
            let row = [s, p, o].map(|iri| names.of(iri));
            let new = found.entry(graph.to_owned()).or_default().insert(row);
            assert!(new, "{line} is written twice");
        }
        for (name, rows) in &expected {
            assert_eq!(found.get(name), Some(rows), "{name} {options:?}");
        }
    }
}
fn ground(atom: &Atom) -> [String; 3] {
    let terms = atom.terms.iter().map(|term| match term {
        Term::Variable(name) => format!("urn:var:{}", name.as_str()),
        Term::Constant(iri) => iri.as_str().to_owned(),
        _ => unreachable!("flat clauses"),
    });
    terms.collect::<Vec<_>>().try_into().unwrap()
}

/// Each rule, with each of its premises in turn derived only after some rounds.
fn late_premises(delays: &[usize]) -> Graphs {
    let mut graphs = Graphs::new();
    let sub = format!("{RDFS}subPropertyOf");
    for (number, rule) in program().rules.iter().enumerate() {
        let body = rule.body.iter().map(|literal| match literal {
            Literal::Positive(atom) => ground(atom),
            _ => unreachable!("positive clauses"),
        });
        let body: Vec<_> = body.collect();
        for late in 0..body.len() {
            for delay in delays {
                let mut rows = body.clone();
                // The premise holds for a property that is, some steps on, a
                // subproperty of the real one.
                let real = std::mem::replace(&mut rows[late][1], "urn:late:0".to_owned());
                for step in 0..*delay {
                    let next = if step + 1 == *delay {
                        real.clone()
                    } else {
                        format!("urn:late:{}", step + 1)
                    };
                    rows.push([format!("urn:late:{step}"), sub.clone(), next]);
                }
                graphs.insert(format!("urn:g:{number}-{late}-{delay}"), rows);
            }
        }
    }
    graphs
}

#[test]
fn a_rule_applies_from_the_round_in_which_its_last_premise_appears() {
    let graphs = late_premises(&[1, 4]);
    assert!(graphs.len() > 200);
    check(&graphs);
}

/// The class of a property decides what it means. Here it is inferred, over several
/// rounds, when the property has been used for a long time.
#[test]
fn a_property_becomes_transitive_after_its_facts_were_read() {
    let mut graphs = Graphs::new();
    let (kind, sub) = (format!("{RDF}type"), format!("{RDFS}subClassOf"));
    for (kinds, class) in [
        "TransitiveProperty",
        "SymmetricProperty",
        "ObjectProperty",
        "DatatypeProperty",
        "Class",
    ]
    .into_iter()
    .enumerate()
    {
        let mut rows = vec![["urn:p".to_owned(), kind.clone(), "urn:k0".to_owned()]];
        for step in 0..4 {
            let next = if step == 3 {
                format!("{OWL}{class}")
            } else {
                format!("urn:k{}", step + 1)
            };
            rows.push([format!("urn:k{step}"), sub.clone(), next]);
        }
        // More rows than one block has, so that the premise is missing between others.
        for n in 0..6 {
            rows.push([
                format!("urn:n{n}"),
                "urn:p".to_owned(),
                format!("urn:n{}", n + 1),
            ]);
        }
        graphs.insert(format!("urn:g:{kinds}"), rows);
    }
    check(&graphs);
}

/// Graphs in which the OWL and RDFS vocabulary has every position, so that rules derive
/// the premises of each other in any order.
#[test]
fn vocabulary_in_every_position_gives_the_naive_closure() {
    let owl = [
        "TransitiveProperty",
        "SymmetricProperty",
        "ObjectProperty",
        "Class",
        "Thing",
        "inverseOf",
        "equivalentProperty",
        "equivalentClass",
        "onProperty",
        "hasValue",
        "someValuesFrom",
        "allValuesFrom",
    ];
    let mut graphs = Graphs::new();
    for seed in 0..60 {
        let mut numbers = Numbers(seed);
        let mut term = |own: u64| match numbers.below(own + 3) {
            0 => format!("{OWL}{}", owl[numbers.below(owl.len() as u64) as usize]),
            1 => {
                let schema = ["subClassOf", "subPropertyOf", "domain", "range"];
                format!("{RDFS}{}", schema[numbers.below(4) as usize])
            }
            2 => format!("{RDF}type"),
            _ => format!("urn:{}", numbers.below(6)),
        };
        let rows = (0..4 + seed % 4).map(|_| [term(5), term(1), term(4)]);
        graphs.insert(format!("urn:g:{seed}"), rows.collect());
    }
    check(&graphs);
}
