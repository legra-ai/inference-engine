//! OWL 2 RL as the library has it: which rules are selected, and what a closure adds.
#[allow(dead_code)]
mod closure_support;
#[allow(dead_code)]
mod source_support;
use closure_support::{Findings, case::Case, config, models, rows, values};
use datalog_structural_model::Term;
use inference_engine::{
    entailment::{Rdf12SelectedMap, Rdfs12Closure, Rdfs12Finding},
    reasoning::{ExecutionProfile, LiteralRuleSelection, Reasoner, RuleBlock, RuleSelection},
};
use rdf_reasoning::{Exclusion, OwlDatatypeRuleId, OwlRlAxiomId, RdfSelectedDatatype};
use std::{collections::BTreeSet, num::NonZeroU64};

/// The rules of tables 4 to 9 of the standard.
const RULES: &str = "
eq-ref eq-sym eq-trans eq-rep-s eq-rep-p eq-rep-o eq-diff1 eq-diff2 eq-diff3
prp-ap prp-dom prp-rng prp-fp prp-ifp prp-irp prp-symp prp-asyp prp-trp prp-spo1 prp-spo2
prp-eqp1 prp-eqp2 prp-pdw prp-adp prp-inv1 prp-inv2 prp-key prp-npa1 prp-npa2
cls-thing cls-nothing1 cls-nothing2 cls-int1 cls-int2 cls-uni cls-com cls-svf1 cls-svf2
cls-avf cls-hv1 cls-hv2 cls-maxc1 cls-maxc2 cls-maxqc1 cls-maxqc2 cls-maxqc3 cls-maxqc4 cls-oo
cax-sco cax-eqc1 cax-eqc2 cax-dw cax-adc
dt-type1 dt-type2 dt-eq dt-diff dt-not-type
scm-cls scm-sco scm-eqc1 scm-eqc2 scm-op scm-dp scm-spo scm-eqp1 scm-eqp2 scm-dom1 scm-dom2
scm-rng1 scm-rng2 scm-hv scm-svf1 scm-svf2 scm-avf1 scm-avf2 scm-int scm-uni";

/// The names that a run with this selection has rules for. The names of RDFS rules are those
/// of the same rule in OWL 2 RL, where it has one.
fn names(rules: &RuleSelection) -> BTreeSet<String> {
    let flat = rules.rules().filter_map(|rule| {
        let name = serde_json::to_value(rule).unwrap();
        let name = name.as_str().unwrap();
        Some(match name {
            "rdfs2" => "prp-dom".to_owned(),
            "rdfs3" => "prp-rng".to_owned(),
            "rdfs5" => "scm-spo".to_owned(),
            "rdfs7" => "prp-spo1".to_owned(),
            "rdfs9" => "cax-sco".to_owned(),
            "rdfs11" => "scm-sco".to_owned(),
            name if name.starts_with("rdf") => return None,
            // Some rules are several clauses here, such as `eq-ref-subject`.
            name => {
                let is_part = |rule: &&str| name.starts_with(&format!("{rule}-"));
                let rule = RULES.split_whitespace().find(is_part);
                rule.unwrap_or(name).to_owned()
            }
        })
    });
    let axioms = rules.axioms().map(|axiom| {
        let name = serde_json::to_value(axiom).unwrap();
        name.as_str().unwrap().to_owned()
    });
    let mut names: BTreeSet<_> = flat.chain(axioms).collect();
    names.extend(rules.checks().map(|rule| rule.name().to_owned()));
    names.extend(rules.pair_checks().map(|rule| rule.name().to_owned()));
    names.extend(rules.cardinality_rules().map(|rule| rule.name().to_owned()));
    names.extend(rules.list_rules().map(|rule| rule.name().to_owned()));
    if rules.contains(RuleBlock::OwlEquality) {
        let datatypes = OwlDatatypeRuleId::ALL.iter();
        names.extend(datatypes.map(|rule| rule.name().to_owned()));
    }
    names
}

/// The closure applies `dt-type2` and `dt-not-type`, by the value of each literal. All other
/// rules are in the selection.
#[test]
fn every_rule_of_the_standard_is_selected() {
    let standard: BTreeSet<_> = RULES.split_whitespace().map(str::to_owned).collect();
    assert_eq!(standard.len(), 78);
    let mut selected = names(&RuleSelection::owl2_rl());
    let by_value = ["dt-type2", "dt-not-type"].map(str::to_owned);
    assert!(by_value.iter().all(|name| selected.insert(name.clone())));
    assert_eq!(selected, standard);
    // No clause of a rule with several of them is missing.
    assert_eq!(RuleSelection::owl2_rl().rules().count(), 60);
}

#[test]
fn the_datatypes_are_those_that_the_standard_declares() {
    let selected = LiteralRuleSelection::owl2_rl();
    let declared: BTreeSet<_> = OwlRlAxiomId::DtType1
        .definitions()
        .into_iter()
        .map(|rule| match &rule.head.as_atom().unwrap().terms[0] {
            Term::Constant(iri) => iri.as_str().to_owned(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(declared.len(), 32);
    let mut mapped: BTreeSet<_> = selected.rules().map(|d| d.iri().to_owned()).collect();
    assert!(selected.contains(RdfSelectedDatatype::PlainLiteral));
    // Always in the map, and the class of all of them.
    mapped.insert("http://www.w3.org/2001/XMLSchema#string".to_owned());
    mapped.insert("http://www.w3.org/2000/01/rdf-schema#Literal".to_owned());
    assert_eq!(mapped, declared);
}

fn map(selected: LiteralRuleSelection) -> Rdf12SelectedMap {
    Rdf12SelectedMap::new(
        selected,
        values(),
        NonZeroU64::new(10_000_000).unwrap(),
        models(),
    )
}
fn closure() -> Rdfs12Closure {
    let map = map(LiteralRuleSelection::default());
    Rdfs12Closure::new(config()).with_profile(ExecutionProfile::Owl2Rl, map)
}

#[test]
fn the_profile_has_a_name_and_a_closure_knows_it() {
    let profile: ExecutionProfile = "owl2-rl".parse().unwrap();
    assert_eq!(profile, ExecutionProfile::Owl2Rl);
    assert_eq!(profile.name(), "owl2-rl");
    let json = serde_json::to_string(&profile).unwrap();
    assert_eq!(json, "\"owl2-rl\"");
    assert_eq!(
        serde_json::from_str::<ExecutionProfile>(&json).unwrap(),
        profile
    );
    assert!(!profile.exclusions().contains(&Exclusion::DatatypeSemantics));
    assert!("owl-horst".parse::<ExecutionProfile>().is_err());
    // Rules without axioms and datatypes are not the profile.
    let reasoner = Reasoner::new(profile, config().structural);
    assert_eq!(reasoner.profile(), None);
    assert_eq!(profile.selection(), RuleSelection::owl2_rl());

    assert_eq!(closure().profile(), Some(profile));
    let without = |id| {
        let kept = LiteralRuleSelection::owl2_rl().rules().filter(|d| *d != id);
        kept.fold(LiteralRuleSelection::default(), LiteralRuleSelection::with)
    };
    let fewer = without(RdfSelectedDatatype::PlainLiteral);
    assert_eq!(closure().with_selected(map(fewer)).profile(), None);
    let all = Rdfs12Closure::new(config()).with_rules(&RuleSelection::owl2_rl());
    assert_eq!(all.profile(), None);
    let all = all.with_selected(map(LiteralRuleSelection::owl2_rl()));
    assert_eq!(all.profile(), Some(profile));
    let json = RdfSelectedDatatype::Json;
    let more = Rdfs12Closure::new(config())
        .with_profile(profile, map(LiteralRuleSelection::default().with(json)));
    assert_eq!(more.profile(), Some(profile));
}

/// The facts of the standard are axioms of the closure.
#[tokio::test]
async fn the_empty_graph_has_the_facts_of_the_standard() {
    let mut c = Case::new(&[]);
    let mut findings = Findings::default();
    let closure = closure();
    let report = closure.run_tolerant(&mut c.f.store, &c.f.access, &mut findings);
    assert_eq!(report.await.unwrap().findings, 0);
    let stored = rows(&mut c.f, false).await;
    for axiom in OwlRlAxiomId::ALL {
        for rule in axiom.definitions() {
            let head = rule.head.as_atom().unwrap();
            let row = std::array::from_fn(|index| match &head.terms[index] {
                Term::Constant(iri) => c.f.iri(iri.as_str()),
                other => panic!("{other:?}"),
            });
            assert!(stored.contains(&row), "{axiom:?} {head:?}");
        }
    }
    for row in [
        "owl:Nothing rdfs:subClassOf owl:Thing",
        "owl:Thing rdfs:subClassOf owl:Thing",
    ] {
        let row = c.triple(row);
        assert!(stored.contains(&row), "{row:?}");
    }
}

/// `dt-type2` and `dt-not-type` for a datatype that only OWL 2 RL has.
#[tokio::test]
async fn a_number_is_not_in_the_class_of_plain_text() {
    let mut c = Case::new(&[]);
    c.assert(&["p rdfs:range rdf:PlainLiteral"]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let text = c.typed("text", "string");
    let number = c.typed("5", "integer");
    for literal in [text, number] {
        c.f.store.inner.asserted.insert([a, p, literal]);
    }
    let mut findings = Findings::default();
    let closure = closure();
    let report = closure.run_tolerant(&mut c.f.store, &c.f.access, &mut findings);
    assert_eq!(report.await.unwrap().findings, 1);
    assert!(
        matches!(
            &findings.0[..],
            [Rdfs12Finding::LiteralOutsideDatatype { .. }]
        ),
        "{:?}",
        findings.0
    );
    let stored = rows(&mut c.f, false).await;
    let [is_a, plain, integer] =
        ["rdf:type", "rdf:PlainLiteral", "xsd:integer"].map(|name| c.iri(name));
    assert!(stored.contains(&[text, is_a, plain]));
    assert!(!stored.contains(&[number, is_a, plain]));
    assert!(stored.contains(&[number, is_a, integer]));
}
