//! The flat OWL 2 RL clauses of the shared catalogue, against a naive evaluation.
mod naive;
mod owl_support;
mod support;
use datalog_structural_model::{Program, Term};
use inference_engine::reasoning::{
    Evidence, ExecutionProfile, Limit, Reasoner, ReasoningError, RuleReference,
};
use naive::Naive;
use owl_support::{equal_values, ontology};
use rdf_reasoning::{Preset, RuleId};
use std::collections::BTreeSet;
use support::{Store, limits};

const CORE: ExecutionProfile = ExecutionProfile::RdfsOwl2RlRelationalCore;
const WITHOUT_EQUALITY: ExecutionProfile =
    ExecutionProfile::RdfsOwl2RlRelationalCoreWithoutOwlEqualityRules;

fn program(profile: ExecutionProfile) -> Program {
    let rules = profile
        .rules()
        .iter()
        .map(|rule| rule.definition())
        .collect();
    Program { rules }
}
fn store(graph: &owl_support::Graph) -> Store {
    let mut store = Store::new([]);
    for triple in &graph.0 {
        let triple = triple.each_ref().map(|iri| store.iri(iri));
        store.asserted.insert(triple);
    }
    store
}

#[test]
fn the_profiles_are_the_presets_under_their_names() {
    for (profile, preset, rules) in [
        (CORE, Preset::RdfsOwl2RlRelationalCore, 60),
        (
            WITHOUT_EQUALITY,
            Preset::RdfsOwl2RlRelationalCoreWithoutOwlEqualityRules,
            50,
        ),
    ] {
        assert_eq!(profile.name().parse::<ExecutionProfile>().unwrap(), profile);
        assert_eq!(profile.rules(), preset.rules());
        assert_eq!(profile.exclusions(), preset.exclusions());
        assert_eq!(profile.rules().len(), rules);
        assert!(profile.summary().contains("not OWL 2 RL"));
        let json = serde_json::to_string(&profile).unwrap();
        assert_eq!(json, format!("\"{}\"", profile.name()));
    }
    let equality = CORE
        .rules()
        .iter()
        .filter(|rule| rule.has_owl_equality_semantics());
    assert_eq!(equality.count(), 10);
    for name in ["owl2-rl", "owl-horst", "owl2-rl-relational-core"] {
        assert!(name.parse::<ExecutionProfile>().is_err(), "{name}");
    }
}

/// Each rule on its own premises, with a new IRI for each variable.
#[tokio::test]
async fn each_rule_derives_its_conclusion_with_a_proof_of_its_premises() {
    let most = CORE
        .rules()
        .iter()
        .map(|rule| rule.definition().body.len())
        .max();
    assert_eq!(most, Some(5));
    for &rule in CORE.rules() {
        let definition = rule.definition();
        let mut store = Store::new([]);
        let ground = |store: &mut Store, atom: &datalog_structural_model::Atom| {
            let term = |term: &Term| match term {
                Term::Variable(name) => format!("urn:var:{}", name.as_str()),
                Term::Constant(iri) => iri.as_str().to_owned(),
                _ => unreachable!("flat clauses"),
            };
            let terms: Vec<_> = atom.terms.iter().map(|t| store.iri(&term(t))).collect();
            <[u64; 3]>::try_from(terms).unwrap()
        };
        for literal in &definition.body {
            let datalog_structural_model::Literal::Positive(atom) = literal else {
                unreachable!("positive clauses");
            };
            let fact = ground(&mut store, atom);
            store.asserted.insert(fact);
        }
        let head = ground(&mut store, definition.head.as_atom().unwrap());
        let profile = if rule.has_owl_equality_semantics() {
            CORE
        } else {
            WITHOUT_EQUALITY
        };
        Reasoner::new(profile, limits(4000, 64, 10_000_000))
            .run(&mut store)
            .await
            .unwrap();
        if store.asserted.contains(&head) {
            continue;
        }
        let program = program(profile);
        let naive = Naive::new(&program, |iri| store.iri(iri));
        naive.check_proofs(&store.asserted, &store.evidence);
        let proof = store.evidence.iter().find(|proof| proof.triple == head);
        let proof = proof.unwrap_or_else(|| panic!("{rule:?} derives nothing"));
        let Evidence::Rule { premises, .. } = &proof.evidence else {
            panic!("{rule:?} has no rule proof");
        };
        assert!(premises.iter().count() <= 5);
    }
}

#[tokio::test]
async fn generated_ontologies_match_a_naive_evaluation_with_and_without_equality() {
    let mut fired = BTreeSet::new();
    for seed in 0..24 {
        let graph = ontology(seed, 40);
        for profile in [CORE, WITHOUT_EQUALITY] {
            for hide_additions in [false, true] {
                let mut store = store(&graph);
                store.hide_additions = hide_additions;
                let reasoner = Reasoner::new(profile, limits(4000, 200, 100_000_000));
                reasoner.run(&mut store).await.unwrap();
                let program = program(profile);
                let naive = Naive::new(&program, |iri| store.iri(iri));
                let all: BTreeSet<_> = store.asserted.union(&store.inferred).copied().collect();
                assert_eq!(all, naive.close(&store.asserted), "seed {seed} {profile:?}");
                naive.check_proofs(&store.asserted, &store.evidence);
                fired.extend(
                    store
                        .evidence
                        .iter()
                        .filter_map(|proof| match proof.evidence {
                            Evidence::Rule {
                                rule: RuleReference::Catalogue(rule),
                                ..
                            } => Some(rule),
                            _ => None,
                        }),
                );
            }
        }
    }
    // The generated graphs exercise the rules of the task, equality among them.
    for rule in [
        RuleId::PrpInv1,
        RuleId::PrpTrp,
        RuleId::PrpSymp,
        RuleId::PrpFp,
        RuleId::PrpIfp,
        RuleId::EqRepO,
        RuleId::CaxEqc1,
        RuleId::PrpEqp1,
        RuleId::ClsHv1,
        RuleId::ClsHv2,
        RuleId::ClsSvf1,
        RuleId::ClsAvf,
    ] {
        assert!(fired.contains(&rule), "{rule:?} never fired");
    }
}

/// `n` values of a functional property are all equal: `n²` `owl:sameAs` facts, and
/// each fact about one value holds for all `n`.
#[tokio::test]
async fn equality_grows_with_the_square_of_equal_terms_and_stops_at_the_limit() {
    for values in [2, 4, 8] {
        let mut store = store(&equal_values(1, values));
        Reasoner::new(CORE, limits(4000, 64, 100_000_000))
            .run(&mut store)
            .await
            .unwrap();
        let same_as = store.iri("http://www.w3.org/2002/07/owl#sameAs");
        let label = store.iri("urn:label");
        let all = store.asserted.union(&store.inferred);
        let count = |p| all.clone().filter(|t| t[1] == p).count();
        // Each value is equal to each value, and to itself.
        assert!(count(same_as) >= values * values);
        assert_eq!(count(label), values * values);
    }
    let mut store = store(&equal_values(1, 60));
    let error = Reasoner::new(CORE, limits(3000, 64, 100_000_000))
        .run(&mut store)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ReasoningError::LimitExceeded(Limit::Inferred)
    ));
}

/// The command's own store gives the same closure, also on several workers and with
/// almost no memory.
#[cfg(feature = "cli")]
#[test]
fn the_command_gives_the_naive_closure() {
    let directory = tempfile::tempdir().unwrap();
    for seed in 0..6 {
        let graph = ontology(100 + seed, 60);
        let input = directory.path().join(format!("{seed}.nt"));
        std::fs::write(&input, graph.n_triples()).unwrap();
        for profile in [CORE, WITHOUT_EQUALITY] {
            let mut store = store(&graph);
            let program = program(profile);
            let expected = Naive::new(&program, |iri| store.iri(iri)).close(&store.asserted);
            for options in [
                &["--workers", "1"][..],
                &["--workers", "5"],
                &["--max-memory", "1"],
            ] {
                let output = std::process::Command::new(env!("CARGO_BIN_EXE_inference-engine"))
                    .args([
                        "--no-metadata",
                        "--output-format",
                        "nt",
                        "--profile",
                        profile.name(),
                    ])
                    .args(options)
                    .arg(&input)
                    .output()
                    .unwrap();
                let errors = String::from_utf8_lossy(&output.stderr);
                assert!(output.status.success(), "{errors}");
                assert!(errors.contains("not OWL 2 RL"), "{errors}");
                let text = String::from_utf8(output.stdout).unwrap();
                let found: BTreeSet<_> = text
                    .lines()
                    .map(|line| {
                        let terms: Vec<_> = line
                            .trim_end_matches(" .")
                            .split(' ')
                            .map(|term| store.iri(term.trim_matches(['<', '>'])))
                            .collect();
                        <[u64; 3]>::try_from(terms).unwrap()
                    })
                    .collect();
                assert_eq!(found, expected, "seed {seed} {profile:?} {options:?}");
            }
        }
    }
}

/// Compare the command with Nemo, an independent Datalog engine, on the same clauses.
/// Set `IE_NEMO` to the path of its `nmo` command to run it.
#[cfg(feature = "cli")]
#[test]
fn the_command_agrees_with_nemo() {
    let Some(nemo) = std::env::var_os("IE_NEMO") else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let mut graphs: Vec<_> = (0..8)
        .map(|seed| ontology(200 + seed, 40 + 40 * (seed % 3) as usize))
        .collect();
    graphs.push(equal_values(4, 6));
    for (number, graph) in graphs.iter().enumerate() {
        let input = directory.path().join(format!("{number}.nt"));
        std::fs::write(&input, graph.n_triples()).unwrap();
        for profile in [CORE, WITHOUT_EQUALITY] {
            let rules = directory.path().join("rules.rls");
            std::fs::write(&rules, nemo_program(&program(profile), &input)).unwrap();
            let results = directory.path().join("results");
            let started = std::time::Instant::now();
            let status = std::process::Command::new(&nemo)
                .arg("--overwrite-results")
                .arg("--export-dir")
                .arg(&results)
                .arg(&rules)
                .status()
                .unwrap();
            assert!(status.success());
            let nemo_time = started.elapsed().as_secs_f64();
            let expected = triples(&std::fs::read_to_string(results.join("triple.nt")).unwrap());
            let started = std::time::Instant::now();
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_inference-engine"))
                .args([
                    "--no-metadata",
                    "--output-format",
                    "nt",
                    "--profile",
                    profile.name(),
                ])
                .arg(&input)
                .output()
                .unwrap();
            assert!(output.status.success());
            let engine_time = started.elapsed().as_secs_f64();
            let found = triples(&String::from_utf8(output.stdout).unwrap());
            println!(
                "graph {number} {}: {} facts; Nemo {nemo_time:.2} s, command {engine_time:.2} s",
                profile.name(),
                found.len()
            );
            assert_eq!(found, expected, "graph {number} {profile:?}");
        }
    }
}
#[cfg(feature = "cli")]
fn triples(text: &str) -> BTreeSet<String> {
    let lines = text
        .lines()
        .map(|line| line.trim().trim_end_matches('.').trim_end());
    lines
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}
/// The program in the syntax of Nemo: the triples of the input are facts.
#[cfg(feature = "cli")]
fn nemo_program(program: &Program, input: &std::path::Path) -> String {
    let atom = |atom: &datalog_structural_model::Atom| {
        let terms = atom.terms.iter().map(|term| match term {
            Term::Variable(name) => format!("?{}", name.as_str()),
            Term::Constant(iri) => format!("<{}>", iri.as_str()),
            _ => unreachable!("flat clauses"),
        });
        format!("triple({})", terms.collect::<Vec<_>>().join(", "))
    };
    let mut text = format!(
        "@import input :- ntriples{{resource=\"{}\"}} .\n\
         @export triple :- ntriples{{resource=\"triple.nt\"}} .\n\
         triple(?s, ?p, ?o) :- input(?s, ?p, ?o) .\n",
        input.display()
    );
    for rule in &program.rules {
        let body = rule.body.iter().map(|literal| match literal {
            datalog_structural_model::Literal::Positive(premise) => atom(premise),
            _ => unreachable!("positive clauses"),
        });
        let head = atom(rule.head.as_atom().unwrap());
        text += &format!("{head} :- {} .\n", body.collect::<Vec<_>>().join(", "));
    }
    text
}

/// How the command copes with equality that explodes: `n` equal values of one
/// subject. Run with `cargo test --release --test owl_core explosion -- --ignored
/// --nocapture`.
#[cfg(feature = "cli")]
#[test]
#[ignore = "a measurement"]
fn equality_explosion() {
    let directory = tempfile::tempdir().unwrap();
    for values in [100, 200, 400, 800] {
        let input = directory.path().join(format!("{values}.nt"));
        std::fs::write(&input, equal_values(1, values).n_triples()).unwrap();
        for profile in [CORE, WITHOUT_EQUALITY] {
            let started = std::time::Instant::now();
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_inference-engine"))
                .args([
                    "--no-metadata",
                    "--output-format",
                    "nt",
                    "--profile",
                    profile.name(),
                ])
                .arg(&input)
                .output()
                .unwrap();
            assert!(output.status.success());
            let facts = output.stdout.iter().filter(|byte| **byte == b'\n').count();
            println!(
                "{values} equal values, {}: {facts} facts, {:.2} s",
                profile.name(),
                started.elapsed().as_secs_f64()
            );
        }
    }
}
