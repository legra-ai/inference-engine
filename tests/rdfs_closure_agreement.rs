//! The materialized RDFS closure agrees with two other procedures on random graphs.
//!
//! `Rdfs12Source` stores proposition typings and repeats every phase to a common
//! fixpoint. The schema procedure decides entailment, by value cases if needed.
#[allow(dead_code)]
mod closure_support;
#[allow(dead_code)]
mod source_support;
use closure_support::{Triple, close, matches, models, repair, rows, search};
use inference_engine::{
    entailment::{
        IriTermAccess, PropositionTypings, Rdfs12ClosureOutcome, Rdfs12FragmentLimits,
        Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
    },
    reasoning::{LiteralRuleSelection, Rdfs12Source, Rdfs12SourceOutcome, ReasoningStore},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::{Diagnostics, Fixture, MemoryStore, config};
use std::{collections::BTreeSet, num::NonZeroU32};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

/// A deterministic generator (xorshift), so a failing seed is reproducible.
struct Random(u64);
impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % bound as u64).unwrap()
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}
fn rdf(f: &mut Fixture, name: &str) -> u64 {
    f.iri(&format!("{RDF}{name}"))
}
fn rdfs(f: &mut Fixture, name: &str) -> u64 {
    f.iri(&format!("{RDFS}{name}"))
}

/// A graph over ordinary and reserved names, literals and nested triple terms.
async fn unrestricted(f: &mut Fixture, seed: u64) -> Vec<Triple> {
    let mut random = Random::new(seed);
    let names = ["a", "b", "c", "d"].map(|n| f.iri(&format!("urn:{n}")));
    let schema = [
        rdf(f, "type"),
        rdfs(f, "subClassOf"),
        rdfs(f, "subPropertyOf"),
        rdfs(f, "domain"),
        rdfs(f, "range"),
    ];
    let classes = [
        rdfs(f, "Class"),
        rdfs(f, "Datatype"),
        rdfs(f, "Proposition"),
        rdf(f, "Property"),
        rdfs(f, "Literal"),
        rdfs(f, "ContainerMembershipProperty"),
        rdf(f, "langString"),
    ];
    let mut objects = names.to_vec();
    objects.extend([
        f.blank(1, "x").unwrap(),
        f.literal("text"),
        rdf(f, "_3"),
        names[0],
    ]);
    for _ in 0..2 {
        let row = [
            random.pick(&names),
            random.pick(&names),
            random.pick(&objects),
        ];
        objects.push(f.quoted(row).await);
    }
    let mut graph = Vec::new();
    for _ in 0..1 + random.below(5) {
        let subject = if random.below(5) == 0 {
            random.pick(&classes)
        } else {
            random.pick(&names)
        };
        graph.push(if random.below(2) == 0 {
            let object = if random.below(2) == 0 {
                random.pick(&classes)
            } else {
                random.pick(&names)
            };
            [subject, random.pick(&schema), object]
        } else {
            let predicate = if random.below(6) == 0 {
                rdf(f, "_2")
            } else {
                random.pick(&names)
            };
            [random.pick(&names), predicate, random.pick(&objects)]
        });
    }
    // Without a bias, propositions and literals rarely meet a schema triple.
    if random.below(4) == 0 {
        graph.push([classes[2], schema[1], random.pick(&classes)]);
    }
    if random.below(4) == 0 {
        graph.push([names[0], names[1], objects[5]]);
        graph.push([names[1], schema[4], random.pick(&classes)]);
    }
    graph
}

#[tokio::test]
async fn the_closure_equals_the_repeated_source_phases() {
    let (mut equal, mut partial, mut conflicting) = (0, 0, 0);
    for seed in 1..=240 {
        let mut stored = Fixture::new();
        let graph = unrestricted(&mut stored, seed).await;
        stored.store.inner.asserted.extend(graph.iter().copied());
        let reference = Rdfs12Source::new(config())
            .run(
                &mut stored.store,
                &stored.access,
                &mut Diagnostics::default(),
            )
            .await
            .unwrap();
        let mut f = Fixture::new();
        assert_eq!(unrestricted(&mut f, seed).await, graph);
        f.store.inner.asserted.extend(graph);
        let (outcome, _) = close(&mut f, LiteralRuleSelection::default())
            .await
            .unwrap();
        let report = match (reference, outcome) {
            (Rdfs12SourceOutcome::Prepared(_), Rdfs12ClosureOutcome::Closed(report)) => report,
            (_, Rdfs12ClosureOutcome::Inconsistent(_)) => {
                conflicting += 1;
                continue;
            }
            other => panic!("seed {seed}: the closure missed a conflict: {other:?}"),
        };
        let expected = spelled(&mut stored, false).await;
        let derived = spelled(&mut f, true).await;
        assert!(derived.is_subset(&expected), "seed {seed}");
        if report.propositions == PropositionTypings::Complete {
            assert_eq!(derived, expected, "seed {seed}");
            equal += 1;
        } else {
            partial += 1;
        }
    }
    println!("equal {equal}, partial propositions {partial}, inconsistent {conflicting}");
    assert!(equal > 100 && partial > 5 && conflicting > 5);
}

/// IRIs by spelling, because each fixture numbers them in resolution order. Every
/// other term has the same number in both fixtures.
async fn spelled(f: &mut Fixture, propositions: bool) -> BTreeSet<[String; 3]> {
    let mut spelled = BTreeSet::new();
    for row in rows(f, propositions).await {
        let mut names: [String; 3] = Default::default();
        for (name, term) in names.iter_mut().zip(row) {
            let iri = f.access.iri(&term, NonZeroU32::MAX).await.unwrap();
            *name = iri.map_or_else(|| format!("#{term}"), |iri| iri.to_string());
        }
        spelled.insert(names);
    }
    spelled
}

const SELECTED: [Xd; 5] = [
    Xd::Integer,
    Xd::Decimal,
    Xd::Byte,
    Xd::NonNegativeInteger,
    Xd::Boolean,
];

/// An ordinary schema with datatype ranges, and a target over the same names.
fn ordinary(f: &mut Fixture, seed: u64) -> (Vec<Triple>, Vec<Triple>) {
    let mut random = Random::new(seed);
    let names = ["a", "b", "c"].map(|n| f.iri(&format!("urn:{n}")));
    let edges = ["p", "q"].map(|n| f.iri(&format!("urn:{n}")));
    let classes = ["C", "D"].map(|n| f.iri(&format!("urn:{n}")));
    let datatypes = SELECTED.map(|d| f.iri(d.iri()));
    let blanks = ["x", "y"].map(|b| f.blank(1, b).unwrap());
    let ty = rdf(f, "type");
    let [sub_class, sub_property, domain, range] =
        ["subClassOf", "subPropertyOf", "domain", "range"].map(|n| rdfs(f, n));
    // Every name occurs, so the closure covers the target's vocabulary.
    let mut source = vec![
        [names[0], edges[0], names[1]],
        [names[1], edges[1], names[2]],
        [names[2], ty, classes[0]],
        [names[2], ty, classes[1]],
    ];
    for _ in 0..random.below(3) {
        source.push([
            random.pick(&names),
            random.pick(&edges),
            random.pick(&names),
        ]);
    }
    for _ in 0..random.below(6) {
        // Classes include datatypes half of the time.
        let class = if random.below(2) == 0 {
            random.pick(&datatypes)
        } else {
            random.pick(&classes)
        };
        source.push(match random.below(5) {
            0 => [classes[0], sub_class, classes[1]],
            1 => [edges[0], sub_property, edges[1]],
            2 => [random.pick(&edges), domain, class],
            3 => [random.pick(&edges), range, class],
            _ => [random.pick(&names), ty, class],
        });
    }
    let terms = [names[0], names[1], blanks[0], blanks[1], blanks[0]];
    let mut target = Vec::new();
    for _ in 0..1 + random.below(3) {
        target.push(if random.below(2) == 0 {
            [
                random.pick(&terms),
                random.pick(&edges),
                random.pick(&terms),
            ]
        } else {
            let class = if random.below(2) == 0 {
                random.pick(&datatypes)
            } else {
                random.pick(&classes)
            };
            [random.pick(&terms), ty, class]
        });
    }
    (source, target)
}

#[tokio::test]
async fn closure_and_matching_agree_with_the_schema_procedure() {
    let selection = LiteralRuleSelection::new(&SELECTED.map(N::Xsd));
    let [
        mut entailed,
        mut refuted,
        mut inconsistent,
        mut by_cases,
        mut undecided,
    ] = [0_u32; 5];
    for seed in 1..=400 {
        let mut f = Fixture::new();
        let (graph, target) = ordinary(&mut f, seed);
        f.store.inner.asserted.extend(graph.iter().copied());
        let source = f.store.snapshot().await.unwrap();
        let goal = MemoryStore::new(target.clone()).snapshot().await.unwrap();
        let config = config();
        let decision = Rdfs12SchemaEntailment::new(
            Rdfs12FragmentLimits::new(config.traversal, search(), config.iri_bytes),
            config.structural,
        )
        .run_selected(&source, &mut f.store, &goal, &f.access, selection, models())
        .await
        .unwrap();

        let mut f = Fixture::new();
        assert_eq!(ordinary(&mut f, seed), (graph.clone(), target.clone()));
        f.store.inner.asserted.extend(graph);
        let (outcome, _) = close(&mut f, selection).await.unwrap();
        let report = match outcome {
            Rdfs12ClosureOutcome::Inconsistent(_) => {
                assert!(
                    matches!(decision, Rdfs12SchemaOutcome::Inconsistent { .. }),
                    "seed {seed}: {decision:?}"
                );
                inconsistent += 1;
                continue;
            }
            Rdfs12ClosureOutcome::Closed(report) => report,
        };
        let matched = matches(&mut f.store, &f.access, target, selection).await;
        match decision {
            Rdfs12SchemaOutcome::Entailed(_) if matched => entailed += 1,
            Rdfs12SchemaOutcome::NotEntailed { .. } if !matched => refuted += 1,
            Rdfs12SchemaOutcome::Unsupported { .. } => undecided += 1,
            // Case analysis entails more, or finds no case at all.
            Rdfs12SchemaOutcome::Entailed(_) | Rdfs12SchemaOutcome::Inconsistent { .. }
                if report.confined > 0 =>
            {
                by_cases += 1;
            }
            _ => panic!("seed {seed}: matched {matched}, {report:?}, {decision:?}"),
        }
    }
    println!(
        "entailed {entailed}, not entailed {refuted}, inconsistent {inconsistent}, \
         decided by cases only {by_cases}, undecided {undecided}"
    );
    assert!(entailed > 50 && refuted > 50 && inconsistent > 10);
}

#[tokio::test]
async fn the_tolerant_closure_differs_only_for_inconsistent_graphs() {
    let selection = LiteralRuleSelection::new(&SELECTED.map(N::Xsd));
    let (mut equal, mut repaired) = (0, 0);
    for seed in (1..=640).step_by(2) {
        let mut fixtures = [Fixture::new(), Fixture::new()];
        for f in &mut fixtures {
            let graph = if seed <= 240 {
                unrestricted(f, seed).await
            } else {
                ordinary(f, seed).0
            };
            f.store.inner.asserted.extend(graph);
        }
        let [mut exact, mut tolerant] = fixtures;
        let (outcome, _) = close(&mut exact, selection).await.unwrap();
        let (report, findings) = repair(&mut tolerant, selection).await;
        if let Rdfs12ClosureOutcome::Closed(expected) = outcome {
            assert_eq!(findings, [], "seed {seed}");
            assert_eq!(report.closure, expected, "seed {seed}");
            assert_eq!(
                spelled(&mut tolerant, false).await,
                spelled(&mut exact, false).await,
                "seed {seed}"
            );
            equal += 1;
        } else {
            assert_ne!(findings, [], "seed {seed}");
            repaired += 1;
        }
    }
    println!("equal {equal}, repaired {repaired}");
    assert!(equal > 200 && repaired > 8);
}
