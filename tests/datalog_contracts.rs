//! The engine's exported rule programs retain the shared analysis/Serde contract.
//! These tests do not declare arbitrary Datalog execution support.
use datalog_structural_model::{
    AggregateBinding, AggregateBody, AggregateComputation, AggregateGrouping, AggregateMode,
    Aggregator, ArgumentPosition, Atom, BindExpr, ConstantSymbol, DatalogCapabilities,
    DatalogProfile, EmptyGroupPolicy, EqualityMode, ExistentialVariables, HeadConjunction, Literal,
    PredicateSymbol, ProfileCheckError, Program, Rule, RuleHead, Term, VariableSymbol,
    WeakAcyclicity,
};
use inference_engine::compile_profile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn variable(name: &str) -> Term {
    Term::Variable(VariableSymbol::new(name))
}
fn constant(name: &str) -> Term {
    Term::Constant(ConstantSymbol::new(name))
}
fn atom(name: &str, terms: Vec<Term>) -> Atom {
    Atom {
        predicate: PredicateSymbol::new(name),
        terms,
    }
}
fn exported() -> Program {
    compile_profile("rdfs-core").unwrap().program
}

#[test]
fn recursive_clock_extensions_cannot_obtain_a_finite_closure_certificate() {
    let mut program = exported();
    // bounded: two authored clauses extending the finite fourteen-rule catalogue.
    program.rules.extend([
        Rule::new(
            atom("urn:engine:clock", vec![variable("now")]),
            vec![
                Literal::Positive(atom("urn:engine:previous", vec![variable("old")])),
                Literal::Bind {
                    var: VariableSymbol::new("now"),
                    expr: BindExpr::Now,
                },
            ],
        ),
        Rule::positive(
            atom("urn:engine:previous", vec![variable("copy")]),
            vec![atom("urn:engine:clock", vec![variable("copy")])],
        ),
    ]);
    program.validate().unwrap();
    assert!(program.check_weak_acyclicity().is_err());
}

#[test]
fn same_as_cannot_use_rigid_tags_to_hide_recursive_value_invention() {
    let mut program = exported();
    // bounded: one authored clause; equality may merge the two constant tags.
    program.rules.push(Rule::positive(
        atom(
            "urn:engine:tagged",
            vec![
                Term::Skolem {
                    name: ConstantSymbol::new("next"),
                    args: vec![variable("x")],
                },
                constant("derived"),
            ],
        ),
        vec![atom(
            "urn:engine:tagged",
            vec![variable("x"), constant("seed")],
        )],
    ));
    let profile = |mode| DatalogProfile::new(DatalogCapabilities::all_model_features(), mode);
    program
        .validate_for(&profile(EqualityMode::Default))
        .unwrap();
    assert!(matches!(
        program.validate_for(&profile(EqualityMode::SameAs)),
        Err(ProfileCheckError::TerminationUncertified(_))
    ));
}

#[derive(Deserialize)]
struct EvidenceIdentity {
    law_version: u32,
    equality_mode: EqualityMode,
}
#[test]
fn exported_profile_certificates_identify_the_current_law_and_equality_mode() {
    let value = exported().check_weak_acyclicity().unwrap();
    let identity: EvidenceIdentity =
        serde_json::from_str(&serde_json::to_string(&value).unwrap()).unwrap();
    assert_eq!(identity.law_version, 6);
    assert_eq!(identity.equality_mode, EqualityMode::Default);
    // bounded: two levels containing one certificate, independent of graph data.
    let nested = vec![vec![value]];
    assert_eq!(
        serde_json::from_str::<Vec<Vec<WeakAcyclicity>>>(&serde_json::to_string(&nested).unwrap())
            .unwrap(),
        nested
    );
    assert_eq!(
        postcard::from_bytes::<Vec<Vec<WeakAcyclicity>>>(&postcard::to_allocvec(&nested).unwrap())
            .unwrap(),
        nested
    );
}

#[test]
fn existential_witnesses_inherit_clock_invention_from_the_entire_frontier() {
    for clock in [false, true] {
        let mut program = exported();
        // bounded: one authored recursive clause, independent of graph cardinality.
        program.rules.push(Rule::new(
            RuleHead::Existential {
                variables: ExistentialVariables::try_new([VariableSymbol::new("w")]).unwrap(),
                conjunction: HeadConjunction::try_new(vec![
                    atom("urn:engine:frontier", vec![variable("w")]),
                    atom("urn:engine:observed", vec![variable("instant")]),
                ])
                .unwrap(),
            },
            vec![
                Literal::Positive(atom("urn:engine:frontier", vec![variable("previous")])),
                Literal::Bind {
                    var: VariableSymbol::new("instant"),
                    expr: if clock {
                        BindExpr::Now
                    } else {
                        BindExpr::Term(constant("fixed"))
                    },
                },
            ],
        ));
        program.validate().unwrap();
        assert_eq!(program.check_weak_acyclicity().is_err(), clock);
    }
}

#[derive(Serialize)]
struct LegacyCertificate<'a> {
    positions: usize,
    special_edges: usize,
    skolem_depth: usize,
    deepest: Option<&'a ArgumentPosition>,
}
fn legacy(value: &WeakAcyclicity) -> LegacyCertificate<'_> {
    LegacyCertificate {
        positions: value.positions(),
        special_edges: value.special_edges(),
        skolem_depth: value.skolem_depth(),
        deepest: value.deepest(),
    }
}
#[test]
fn json_cannot_promote_old_unlabelled_certificate_shapes() {
    let value = exported().check_weak_acyclicity().unwrap();
    let bytes = serde_json::to_string(&vec![vec![legacy(&value)]]).unwrap();
    assert!(serde_json::from_str::<Vec<Vec<WeakAcyclicity>>>(&bytes).is_err());
}
#[test]
fn postcard_cannot_promote_old_unlabelled_certificate_shapes() {
    let value = exported().check_weak_acyclicity().unwrap();
    let bytes = postcard::to_allocvec(&vec![vec![legacy(&value)]]).unwrap();
    assert!(postcard::from_bytes::<Vec<Vec<WeakAcyclicity>>>(&bytes).is_err());
}

#[test]
fn historical_aggregate_contracts_survive_exported_program_round_trips() {
    // bounded: ten historical function/multiplicity combinations in the shared IR.
    let mut operations = BTreeSet::new();
    for name in [
        "CountAll",
        "CountDistinct",
        "SumAll",
        "SumDistinct",
        "MinAll",
        "MinDistinct",
        "MaxAll",
        "MaxDistinct",
        "AvgAll",
        "AvgDistinct",
    ] {
        let operator: Aggregator = serde_json::from_str(&format!("\"{name}\"")).unwrap();
        assert!(operations.insert(operator));
        let mut program = exported();
        // bounded: one custom aggregate clause attached to the finite catalogue.
        program.rules.push(Rule::new(
            atom("urn:engine:total", vec![variable("total")]),
            vec![Literal::Aggregate(AggregateBody {
                bindings: vec![AggregateBinding {
                    result_var: VariableSymbol::new("total"),
                    computation: AggregateComputation::Fold {
                        aggregator: operator,
                        input: BindExpr::Term(variable("input")),
                    },
                    mode: AggregateMode::Stable,
                }],
                grouping: AggregateGrouping::Global {
                    empty: EmptyGroupPolicy::Emit,
                },
                inner_body: vec![Literal::Positive(atom(
                    "urn:engine:input",
                    vec![variable("input")],
                ))],
            })],
        ));
        program.validate().unwrap();
        assert_eq!(
            serde_json::from_str::<Program>(&serde_json::to_string(&program).unwrap()).unwrap(),
            program
        );
        assert_eq!(
            postcard::from_bytes::<Program>(&postcard::to_allocvec(&program).unwrap()).unwrap(),
            program
        );
    }
    assert_eq!(operations.len(), 10);
}

#[test]
fn ambiguous_legacy_aggregate_json_names_are_rejected() {
    for name in ["Count", "Sum", "Min", "Max", "Avg"] {
        assert!(serde_json::from_str::<Aggregator>(&format!("\"{name}\"")).is_err());
    }
}

#[test]
fn the_unextended_rdfs_catalogue_remains_valid_and_finite() {
    let program = exported();
    assert_eq!(program.rules.len(), 14);
    program.validate().unwrap();
    program.check_weak_acyclicity().unwrap();
    program
        .validate_for(&DatalogProfile::new(
            DatalogCapabilities::all_model_features(),
            EqualityMode::SameAs,
        ))
        .unwrap();
}
