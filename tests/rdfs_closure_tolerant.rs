//! The closure that reports datatype errors instead of refusing the graph.
#[allow(dead_code)]
mod closure_support;
#[allow(dead_code)]
mod source_support;
use closure_support::{
    Findings, Triple, case::Case, closure, config, repair as repair_store, rows,
};
use inference_engine::{
    entailment::{
        NumericValueLimits, Rdf12SelectedMap, Rdfs12Closure, Rdfs12ClosureError,
        Rdfs12Finding as F, Rdfs12TolerantReport, ValueModelLimits,
    },
    reasoning::{LiteralRuleSelection, RuleBlock, RuleSelection},
};
use rdf_reasoning::{
    Rdf12Datatype, RdfMappedDatatype as M, RdfSelectedDatatype as N, XsdDatatype as Xd,
};
use std::{
    collections::BTreeSet,
    num::{NonZeroU32, NonZeroU64},
};

async fn repair(c: &mut Case) -> (Rdfs12TolerantReport, Vec<F<u64>>) {
    repair_store(&mut c.f, c.selected).await
}
async fn stored(c: &mut Case) -> BTreeSet<Triple> {
    rows(&mut c.f, false).await
}
fn insert(c: &mut Case, triple: Triple) {
    c.f.store.inner.asserted.insert(triple);
}

#[tokio::test]
async fn a_consistent_graph_has_the_same_closure() {
    let build = || {
        let mut c = Case::new(&[Xd::Integer, Xd::Byte, Xd::Decimal, Xd::Date]);
        c.assert(&[
            "p rdfs:range C",
            "xsd:byte rdfs:subClassOf Small",
            "x rdf:type xsd:byte",
            "C rdfs:subClassOf xsd:decimal",
        ]);
        let (a, p) = (c.iri("a"), c.iri("p"));
        let seven = c.typed("7", "integer");
        insert(&mut c, [a, p, seven]);
        c
    };
    let (mut strict, mut tolerant) = (build(), build());
    let expected = strict.closed().await;
    let (report, findings) = repair(&mut tolerant).await;
    assert_eq!(findings, []);
    assert_eq!(report.closure, expected);
    assert_eq!(stored(&mut tolerant).await, stored(&mut strict).await);
}

#[tokio::test]
async fn an_ill_typed_literal_is_an_unknown_resource() {
    let mut c = Case::new(&[Xd::Integer, Xd::Decimal]);
    c.assert(&[
        "p rdfs:range C",
        "q rdfs:range xsd:decimal",
        "p rdfs:domain D",
    ]);
    let (a, p, q) = (c.iri("a"), c.iri("p"), c.iri("q"));
    let bad = c.typed("abc", "integer");
    insert(&mut c, [a, p, bad]);
    insert(&mut c, [a, q, bad]);
    let (_, findings) = repair(&mut c).await;
    assert_eq!(findings.len(), 2);
    for finding in findings {
        let F::IllTypedLiteral {
            occurrence,
            datatype,
        } = finding
        else {
            panic!("{finding:?}")
        };
        assert_eq!(occurrence.literal, bad);
        assert_eq!(datatype, M::Selected(N::Xsd(Xd::Integer)));
    }
    let ty = c.iri("rdf:type");
    let classes: Vec<_> = [
        "C",
        "rdfs:Resource",
        "D",
        "rdfs:Literal",
        "xsd:integer",
        "xsd:decimal",
    ]
    .iter()
    .map(|name| c.iri(name))
    .collect();
    let stored = stored(&mut c).await;
    // The rules still use the triples around it.
    assert!(stored.contains(&[bad, ty, classes[0]]));
    assert!(stored.contains(&[bad, ty, classes[1]]));
    assert!(stored.contains(&[a, ty, classes[2]]));
    for class in &classes[3..] {
        assert!(!stored.contains(&[bad, ty, *class]));
    }
}

#[tokio::test]
async fn an_ill_typed_mandatory_string_is_reported() {
    let mut c = Case::new(&[]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let bad = c.typed("\u{0}", "string");
    insert(&mut c, [a, p, bad]);
    let (_, findings) = repair(&mut c).await;
    assert!(matches!(
        findings[..],
        [F::IllTypedLiteral {
            datatype: M::Default(Rdf12Datatype::String),
            ..
        }]
    ));
    let typing = [bad, c.iri("rdf:type"), c.iri("xsd:string")];
    assert!(!stored(&mut c).await.contains(&typing));
}

#[tokio::test]
async fn a_literal_outside_its_range_gets_no_false_typing() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["p rdfs:range xsd:byte", "xsd:byte rdfs:subClassOf Small"]);
    let (a, p, ty) = (c.iri("a"), c.iri("p"), c.iri("rdf:type"));
    let (large, small) = (c.typed("300", "integer"), c.typed("3", "integer"));
    insert(&mut c, [a, p, large]);
    insert(&mut c, [a, p, small]);
    let (_, findings) = repair(&mut c).await;
    assert_eq!(
        findings,
        [F::LiteralOutsideDatatype {
            literal: large,
            datatype: M::Selected(N::Xsd(Xd::Byte)),
            statement: Some([a, p, large]),
        }]
    );
    let (byte, integer, class) = (c.iri("xsd:byte"), c.iri("xsd:integer"), c.iri("Small"));
    let stored = stored(&mut c).await;
    assert!(stored.contains(&[large, ty, integer]));
    assert!(!stored.contains(&[large, ty, byte]));
    assert!(!stored.contains(&[large, ty, class]));
    assert!(stored.contains(&[small, ty, class]));
}

#[tokio::test]
async fn a_class_inside_a_datatype_can_type_a_literal_falsely() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["p rdfs:range C", "C rdfs:subClassOf xsd:byte"]);
    let (a, p, ty) = (c.iri("a"), c.iri("p"), c.iri("rdf:type"));
    let large = c.typed("300", "integer");
    insert(&mut c, [a, p, large]);
    let (_, findings) = repair(&mut c).await;
    assert_eq!(
        findings,
        [F::LiteralOutsideDatatype {
            literal: large,
            datatype: M::Selected(N::Xsd(Xd::Byte)),
            statement: None,
        }]
    );
    let class = c.iri("C");
    assert!(stored(&mut c).await.contains(&[large, ty, class]));
}

#[tokio::test]
async fn a_datatype_as_a_value_has_no_consequences() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&[
        "xsd:byte rdf:type xsd:integer",
        "xsd:integer rdfs:subClassOf C",
    ]);
    let (_, findings) = repair(&mut c).await;
    assert_eq!(
        findings,
        [F::DatatypeAsValue {
            member: M::Selected(N::Xsd(Xd::Byte)),
            datatype: M::Selected(N::Xsd(Xd::Integer)),
        }]
    );
    let asserted = c.triple("xsd:byte rdf:type xsd:integer");
    let consequence = c.triple("xsd:byte rdf:type C");
    let kept = c.triple("xsd:byte rdf:type rdfs:Datatype");
    let stored = stored(&mut c).await;
    assert!(stored.contains(&asserted));
    assert!(!stored.contains(&consequence));
    assert!(stored.contains(&kept));
}

#[tokio::test]
async fn a_false_inclusion_has_no_consequences() {
    for rows in [
        &["xsd:integer rdfs:subClassOf xsd:byte"][..],
        &[
            "xsd:integer rdfs:subClassOf C",
            "C rdfs:subClassOf xsd:byte",
        ],
    ] {
        let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
        c.assert(rows);
        let x = c.triple("x rdf:type xsd:integer");
        insert(&mut c, x);
        let (_, findings) = repair(&mut c).await;
        assert_eq!(
            findings,
            [F::FalseDatatypeInclusion {
                subset: M::Selected(N::Xsd(Xd::Integer)),
                superset: M::Selected(N::Xsd(Xd::Byte)),
            }]
        );
        let consequence = c.triple("x rdf:type xsd:byte");
        let stored = stored(&mut c).await;
        assert_eq!(stored.contains(&consequence), rows.len() == 2);
    }
}

#[tokio::test]
async fn a_true_inclusion_is_no_finding() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["xsd:byte rdfs:subClassOf xsd:integer"]);
    assert_eq!(repair(&mut c).await.1, []);
}

#[tokio::test]
async fn disjoint_typings_are_kept_without_an_explosion() {
    let selected = [Xd::Integer, Xd::Byte, Xd::Decimal, Xd::Date, Xd::Boolean];
    let mut c = Case::new(&selected);
    c.assert(&[
        "x rdf:type xsd:byte",
        "x rdf:type xsd:date",
        "xsd:decimal rdfs:subClassOf Number",
        "xsd:date rdfs:subClassOf Day",
    ]);
    let (report, findings) = repair(&mut c).await;
    assert_eq!(report.closure.confined, 0);
    let [F::EmptyValueIntersection { member, datatypes }] = findings[..] else {
        panic!("{findings:?}")
    };
    assert_eq!(member, c.iri("x"));
    assert!(datatypes.contains(M::Selected(N::Xsd(Xd::Date))));
    for (row, expected) in [
        ("x rdf:type xsd:byte", true),
        ("x rdf:type xsd:date", true),
        ("x rdf:type xsd:integer", true),
        ("x rdf:type Number", true),
        ("x rdf:type Day", true),
        ("x rdf:type xsd:boolean", false),
        ("x rdf:type xsd:string", false),
    ] {
        let row = c.triple(row);
        assert_eq!(stored(&mut c).await.contains(&row), expected, "{row:?}");
    }
}

#[tokio::test]
async fn a_literal_too_large_to_check_is_no_error() {
    let mut c = Case::new(&[Xd::Integer]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let (long, seven) = (c.typed(&"9".repeat(64), "integer"), c.typed("7", "integer"));
    insert(&mut c, [a, p, long]);
    insert(&mut c, [a, p, seven]);
    let one = NonZeroU32::MIN;
    let map = Rdf12SelectedMap::new(
        c.selected,
        NumericValueLimits::new(16, 1_000_000).unwrap(),
        NonZeroU64::new(1_000_000).unwrap(),
        ValueModelLimits::new(one, one, NonZeroU64::MIN, NonZeroU64::new(1000).unwrap()),
    );
    let mut findings = Findings::default();
    Rdfs12Closure::new(config())
        .with_selected(map)
        .run_tolerant(&mut c.f.store, &c.f.access, &mut findings)
        .await
        .unwrap();
    assert!(
        matches!(&findings.0[..], [F::UncheckedLiteral { occurrence, .. }] if occurrence.literal == long)
    );
    let (ty, integer) = (c.iri("rdf:type"), c.iri("xsd:integer"));
    let stored = stored(&mut c).await;
    assert!(!stored.contains(&[long, ty, integer]));
    assert!(stored.contains(&[seven, ty, integer]));
}

#[tokio::test]
async fn an_exhausted_attempt_budget_and_a_failing_sink_are_errors() {
    let mut c = Case::new(&[Xd::Integer]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let bad = c.typed("abc", "integer");
    insert(&mut c, [a, p, bad]);
    let error = closure(c.selected)
        .run_tolerant(&mut c.f.store, &c.f.access, &mut Findings(Vec::new(), true))
        .await
        .unwrap_err();
    assert!(!matches!(
        error,
        Rdfs12ClosureError::GeneralizedSource { .. }
    ));
    let map = Rdf12SelectedMap::new(
        LiteralRuleSelection::default().with(N::Xsd(Xd::Integer)),
        NumericValueLimits::new(16, 2).unwrap(),
        NonZeroU64::new(1000).unwrap(),
        ValueModelLimits::new(
            NonZeroU32::MIN,
            NonZeroU32::MIN,
            NonZeroU64::MIN,
            NonZeroU64::MIN,
        ),
    );
    Rdfs12Closure::new(config())
        .with_selected(map)
        .run_tolerant(&mut c.f.store, &c.f.access, &mut Findings::default())
        .await
        .unwrap_err();
}

#[tokio::test]
async fn asserted_generalized_tuples_are_refused() {
    let mut c = Case::new(&[Xd::Integer]);
    let seven = c.typed("7", "integer");
    let typing = [seven, c.iri("rdf:type"), c.iri("xsd:integer")];
    insert(&mut c, typing);
    let error = closure(c.selected)
        .run_tolerant(&mut c.f.store, &c.f.access, &mut Findings::default())
        .await
        .unwrap_err();
    assert!(matches!(error, Rdfs12ClosureError::GeneralizedSource { triple } if triple == typing));
}

/// The guard around a store has to pass on every request to do something in bulk. If it does
/// not, results are the same and take much longer, so nothing else would show it.
#[tokio::test]
async fn a_store_is_asked_for_everything_that_it_can_do_in_bulk() {
    let mut c = Case::new(&[]);
    c.assert(&[
        "C owl:intersectionOf cell",
        "cell rdf:first D",
        "cell rdf:rest rdf:nil",
        "x rdf:type D",
    ]);
    let rules: RuleSelection = [
        RuleBlock::RdfsCore,
        RuleBlock::OwlRelational,
        RuleBlock::OwlEquality,
        RuleBlock::OwlConsistency,
        RuleBlock::OwlLists,
    ]
    .into_iter()
    .collect();
    let closure = closure(c.selected).with_rules(&rules);
    let mut findings = Findings::default();
    let report = closure.run_tolerant(&mut c.f.store, &c.f.access, &mut findings);
    report.await.unwrap();
    let all = ["equality", "lists", "pairs", "round", "values"];
    assert_eq!(c.f.store.asked, BTreeSet::from(all));
    let member = ["x", "rdf:type", "C"].map(|name| c.iri(name));
    assert!(stored(&mut c).await.contains(&member));
}
