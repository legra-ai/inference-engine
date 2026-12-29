//! Programs of the caller: which are refused, and what the others derive.
mod naive;
mod support;
use datalog_structural_model::{
    AggregateBinding, AggregateBody, AggregateComputation, AggregateGrouping, AggregateMode,
    AggregateMultiplicity, Atom, ConstantSymbol, DatalogFeature, EmptyGroupPolicy, Literal,
    PredicateSymbol, Program, Rule, RuleHead, RuleIndex, Term, VariableSymbol,
};
use inference_engine::reasoning::{
    Evidence, ExecutionProfile, ProgramError, Reasoner, RulePart, RuleProgram, RuleReference,
    RunReport,
};
use naive::Naive;
use rdf_reasoning::{RuleId, TRIPLE_RELATION};
use std::{collections::BTreeSet, sync::Arc};
use support::{Store, limits};

/// `?x` is a variable, and everything else an IRI.
fn term(text: &str) -> Term {
    match text.strip_prefix('?') {
        Some(name) => Term::Variable(VariableSymbol::new(name)),
        None => Term::Constant(ConstantSymbol::new(text)),
    }
}
/// Three terms with spaces between them.
fn triple(text: &str) -> Atom {
    Atom {
        predicate: PredicateSymbol::new(TRIPLE_RELATION),
        terms: text.split(' ').map(term).collect(),
    }
}
fn rule(head: &str, premises: &[&str]) -> Rule {
    Rule::positive(
        triple(head),
        premises.iter().map(|text| triple(text)).collect(),
    )
}
/// How many matches a pattern has, as `?count`.
fn count_of(pattern: &str) -> Literal {
    Literal::Aggregate(AggregateBody {
        bindings: vec![AggregateBinding {
            result_var: VariableSymbol::new("count"),
            computation: AggregateComputation::CountRows {
                multiplicity: AggregateMultiplicity::All,
            },
            mode: AggregateMode::Stable,
        }],
        grouping: AggregateGrouping::Global {
            empty: EmptyGroupPolicy::Emit,
        },
        inner_body: vec![Literal::Positive(triple(pattern))],
    })
}
fn program(rules: Vec<Rule>) -> Program {
    Program { rules }
}
fn facts(store: &mut Store, triples: &[&str]) {
    for text in triples {
        let terms: Vec<_> = text.split(' ').map(|iri| store.iri(iri)).collect();
        store.asserted.insert(terms.try_into().unwrap());
    }
}
/// Run a program and compare it with the naive evaluation, proofs included.
async fn check(program: &Program, store: &mut Store) -> RunReport {
    let compiled = Arc::new(RuleProgram::try_new(program).unwrap());
    let reasoner = Reasoner::for_program(compiled, limits(4096, 64, 50_000_000));
    let report = reasoner.run(store).await.unwrap();
    let naive = Naive::new(program, |iri| store.iri(iri));
    let all: BTreeSet<_> = store.asserted.union(&store.inferred).copied().collect();
    assert_eq!(all, naive.close(&store.asserted));
    naive.check_proofs(&store.asserted, &store.evidence);
    assert_eq!(report.inferred, store.inferred.len() as u64);
    report
}

#[test]
fn a_refusal_names_the_rule_and_the_feature() {
    let known = rule("?x p ?y", &["?x q ?y"]);
    let mut negated = rule("?x p ?y", &["?x q ?y"]);
    let mut absent = triple("?x r ?y");
    absent.terms[0] = Term::TripleTerm(Box::new(triple("?x q ?y")));
    negated.body.push(Literal::Negative(absent));
    let mut created = rule("?x p ?y", &["?x q ?y"]);
    created.head = Rule::positive(
        Atom {
            predicate: PredicateSymbol::new(TRIPLE_RELATION),
            terms: vec![
                term("?x"),
                term("p"),
                Term::TripleTerm(Box::new(triple("?x q ?y"))),
            ],
        },
        vec![triple("?x q ?y")],
    )
    .head;
    let mut minted = rule("?x p ?y", &["?x q ?y"]);
    let RuleHead::Atom(head) = &mut minted.head else {
        unreachable!("the head is one atom");
    };
    head.terms[2] = Term::Skolem {
        name: ConstantSymbol::new("new"),
        args: vec![term("?x")],
    };
    // Only the translation of a rule file can have groups.
    let mut counted = rule("?x p ?count", &["?x q ?y"]);
    counted.body.push(count_of("?z q ?w"));
    let mut only_counted = rule("a p ?count", &[]);
    only_counted.body.push(count_of("?z q ?w"));
    // A group without matches is there too, so this one always concludes its fact.
    let mut unread = rule("a p b", &[]);
    unread.body.push(count_of("?z q ?w"));
    for (rule, feature) in [
        (negated, DatalogFeature::TripleTerms),
        (created, DatalogFeature::TripleTerms),
        (minted, DatalogFeature::SkolemGeneration),
        (counted, DatalogFeature::AggregateGroups),
        (only_counted, DatalogFeature::AggregateGroups),
        (unread, DatalogFeature::AggregateGroups),
    ] {
        let error = RuleProgram::try_new(&program(vec![known.clone(), rule])).unwrap_err();
        let expected = ProgramError::Unsupported {
            rule: RuleIndex::new(1),
            feature,
        };
        assert_eq!(error, expected);
        let json = serde_json::to_string(&error).unwrap();
        assert_eq!(serde_json::from_str::<ProgramError>(&json).unwrap(), error);
    }
}

#[test]
fn a_kind_that_is_new_in_the_model_is_refused_as_unknown() {
    // No program can have one yet, so this is only what the errors say.
    for (part, expected) in [
        (RulePart::Literal, "body literal"),
        (RulePart::Term, "term"),
    ] {
        let rule = RuleIndex::new(1);
        let error = ProgramError::Unknown { rule, part };
        assert_eq!(error.rule(), Some(rule));
        let text = error.to_string();
        let end = format!("has a kind of {expected} that this version of the engine does not know");
        assert!(text.ends_with(&end), "{text}");
    }
}
#[test]
fn a_program_with_another_relation_or_an_unsafe_rule_is_refused() {
    let binary = Atom {
        predicate: PredicateSymbol::new(TRIPLE_RELATION),
        terms: vec![term("?x"), term("?y")],
    };
    let mut other = triple("?x q ?y");
    other.predicate = PredicateSymbol::new("urn:example:other");
    for (atom, arity) in [(binary, 2), (other, 3)] {
        let relation = atom.predicate.clone();
        let rule = Rule::positive(triple("?x p ?y"), vec![atom]);
        let error = RuleProgram::try_new(&program(vec![rule])).unwrap_err();
        let expected = ProgramError::UnknownRelation {
            rule: RuleIndex::new(0),
            relation,
            arity,
        };
        assert_eq!(error, expected);
    }
    let unbound = program(vec![rule("?x p ?z", &["?x q ?y"])]);
    let error = RuleProgram::try_new(&unbound).unwrap_err();
    assert!(matches!(error, ProgramError::Invalid(_)));
    // The class membership relations of the shared catalogue are not triples.
    let internal = rdf_reasoning::ListRuleId::ALL[0].definition();
    let error = RuleProgram::try_new(&program(vec![internal])).unwrap_err();
    assert!(matches!(error, ProgramError::UnknownRelation { .. }));
}

#[tokio::test]
async fn a_rule_can_have_many_premises_and_variables() {
    let path = [
        "?a p ?b", "?b q ?c", "?c p ?d", "?d q ?e", "?e p ?f", "?f q ?g", "?g p ?h", "?h q ?i",
    ];
    let program = program(vec![rule("?a path ?i", &path)]);
    let mut store = Store::new([]);
    for n in 0..9 {
        let predicate = if n % 2 == 0 { "p" } else { "q" };
        for (from, to) in [("a", "a"), ("a", "b"), ("b", "a")] {
            let edge = format!("{from}{n} {predicate} {to}{}", n + 1);
            facts(&mut store, &[&edge]);
        }
    }
    let report = check(&program, &mut store).await;
    assert_eq!(report.inferred, 4);
    let Evidence::Rule { rule, premises } = &store.evidence[0].evidence else {
        panic!("a rule gives rule evidence");
    };
    assert_eq!(*rule, RuleReference::Program(RuleIndex::new(0)));
    assert_eq!(premises.iter().count(), 8);
}

#[tokio::test]
async fn constants_variables_and_facts_can_be_anywhere() {
    let rules = vec![
        // No premises: a fact, on which others build.
        rule("a p b", &[]),
        // Nothing but constants.
        rule("b q c", &["a p b"]),
        // A predicate that is a variable, in both places.
        rule("?y ?inverse ?x", &["?p inverseOf ?inverse", "?x ?p ?y"]),
        // One variable three times.
        rule("?x self ?x", &["?x ?x ?x"]),
        // Premises without a common variable.
        rule("?x pair ?y", &["?x q c", "?y self ?y"]),
    ];
    let mut store = Store::new([]);
    facts(&mut store, &["p inverseOf r", "s s s", "s s p"]);
    check(&program(rules), &mut store).await;
    let expected = |store: &mut Store, text: &str| {
        let terms: Vec<_> = text.split(' ').map(|iri| store.iri(iri)).collect();
        store.inferred.contains(terms.as_slice())
    };
    for text in ["a p b", "b q c", "b r a", "s self s", "b pair s"] {
        assert!(expected(&mut store, text), "{text}");
    }
    let Evidence::Rule { premises, .. } = &store.evidence[0].evidence else {
        panic!("a fact of the program has rule evidence");
    };
    assert_eq!(premises.iter().count(), 0);
}

#[tokio::test]
async fn an_empty_program_derives_nothing() {
    let mut store = Store::new([[10, 11, 12]]);
    let report = check(&program(Vec::new()), &mut store).await;
    assert_eq!(report, RunReport::default());
}

#[tokio::test]
async fn a_named_profile_is_the_same_program_as_its_definitions() {
    let definitions = ExecutionProfile::RdfsCore.rules().iter();
    let program = program(definitions.map(|rule| rule.definition()).collect());
    let compiled = RuleProgram::try_new(&program).unwrap();
    assert_eq!((compiled.rules(), compiled.strata()), (14, 1));
    let limits = limits(10, 10, 10);
    let named = Reasoner::new(ExecutionProfile::RdfsCore, limits);
    assert_eq!(named.profile(), Some(ExecutionProfile::RdfsCore));
    assert_eq!(named.program().rules(), compiled.rules());
    let given = Reasoner::for_program(Arc::new(compiled), limits);
    assert_eq!(given.profile(), None);
    assert!(RuleProgram::try_new(&self::program(vec![RuleId::Rdfs2.definition()])).is_ok());
}

/// Small numbers with a fixed sequence.
struct Numbers(u64);
impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % limit
    }
    /// A random term: of `kinds` constants, and else one of some variables.
    fn term(&mut self, constant: u64, variables: &[&'static str]) -> String {
        if variables.is_empty() || self.below(10) < constant {
            format!("t{}", self.below(6))
        } else {
            variables[self.below(variables.len() as u64) as usize].to_owned()
        }
    }
    fn rule(&mut self) -> Rule {
        const NAMES: [&str; 8] = ["?a", "?b", "?c", "?d", "?e", "?f", "?g", "?h"];
        let mut bound = BTreeSet::new();
        let count = 1 + self.below(5);
        let premises: Vec<_> = (0..count)
            .map(|_| {
                let terms = [2, 8, 2].map(|constant| self.term(constant, &NAMES));
                bound.extend(NAMES.iter().filter(|name| terms.iter().any(|t| t == *name)));
                terms.join(" ")
            })
            .collect();
        let bound: Vec<_> = bound.into_iter().copied().collect();
        let head = [2, 9, 2]
            .map(|constant| self.term(constant, &bound))
            .join(" ");
        let premises: Vec<_> = premises.iter().map(String::as_str).collect();
        rule(&head, &premises)
    }
}

#[tokio::test]
async fn random_programs_match_a_naive_evaluation() {
    let (mut inferred, mut rounds, mut longest) = (0, 0, 0);
    for seed in 0..400 {
        let mut numbers = Numbers(seed);
        let rules: Vec<_> = (0..=numbers.below(4)).map(|_| numbers.rule()).collect();
        let program = program(rules);
        let edges: Vec<_> = (0..12)
            .map(|_| [0; 3].map(|_| format!("t{}", numbers.below(6))).join(" "))
            .collect();
        for hide_additions in [false, true] {
            let mut store = Store::new([]);
            store.hide_additions = hide_additions;
            facts(
                &mut store,
                &edges.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            let report = check(&program, &mut store).await;
            inferred += report.inferred;
            rounds = rounds.max(report.rounds);
            longest = store.evidence.iter().fold(longest, |longest, proof| {
                let Evidence::Rule { premises, .. } = &proof.evidence else {
                    return longest;
                };
                longest.max(premises.as_slice().len())
            });
        }
    }
    assert!(
        inferred > 1000 && rounds > 3 && longest == 5,
        "{inferred} {rounds} {longest}"
    );
}
