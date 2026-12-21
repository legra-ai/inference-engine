//! The materialized RDFS closure: axioms, datatypes, containers and conflicts.
#[allow(dead_code)]
mod closure_support;
#[allow(dead_code)]
mod source_support;
use closure_support::{case::Case, close, collect, config, rows};
use inference_engine::{
    entailment::{PropositionTypings, Rdfs12Closure, Rdfs12ClosureConfig, Rdfs12ClosureError},
    reasoning::{
        ExecutionProfile, Rdf12SourceDiagnostic as D, Reasoner, ReasoningStore, SourceLiteralLimits,
    },
};
use rdf_reasoning::{RdfMappedDatatype, RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::Diagnostics;
use std::num::{NonZeroU32, NonZeroU64};

#[tokio::test]
async fn the_empty_graph_has_the_axiomatic_closure() {
    let mut c = Case::new(&[]);
    let report = c.closed().await;
    // 53 finite axioms, four for `rdf:_1` and four witnesses, the datatype
    // witnesses typed once each.
    assert_eq!(report.seeded, 61);
    assert_eq!(report.confined, 0);
    assert_eq!(report.propositions, PropositionTypings::Complete);
    let stored = rows(&mut c.f, false).await;
    assert_eq!(stored.len() as u64, report.inferred);
    for row in [
        "rdf:type rdf:type rdf:Property",
        "rdf:_1 rdfs:subPropertyOf rdfs:member",
        "rdf:_1 rdf:type rdfs:ContainerMembershipProperty",
        "rdf:Alt rdfs:subClassOf rdfs:Resource",
        "xsd:string rdfs:subClassOf rdfs:Literal",
        "xsd:string rdf:type rdfs:Class",
        "rdfs:Resource rdfs:subClassOf rdfs:Resource",
    ] {
        let row = c.triple(row);
        assert!(stored.contains(&row), "{row:?}");
    }
    for row in [
        "rdf:_2 rdf:type rdf:Property",
        "xsd:integer rdf:type rdfs:Datatype",
    ] {
        let row = c.triple(row);
        assert!(!stored.contains(&row), "{row:?}");
    }
}

#[tokio::test]
async fn container_properties_of_the_graph_are_described() {
    let mut c = Case::new(&[]);
    c.assert(&["a rdf:_7 b"]);
    let nested = c.triple("a rdf:_9 b");
    let nested = c.f.quoted(nested).await;
    let (s, p) = (c.iri("s"), c.iri("p"));
    c.f.store.inner.asserted.insert([s, p, nested]);
    c.closed().await;
    let stored = rows(&mut c.f, false).await;
    for row in [
        "a rdfs:member b",
        "rdf:_9 rdfs:subPropertyOf rdfs:member",
        "rdf:_9 rdf:type rdf:Property",
        "rdf:_1 rdfs:domain rdfs:Resource",
    ] {
        let row = c.triple(row);
        assert!(stored.contains(&row), "{row:?}");
    }
    let quoted_only = c.triple("a rdf:_9 b");
    assert!(!stored.contains(&quoted_only));
}

#[tokio::test]
async fn literals_are_typed_by_value_under_the_selected_map() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte, Xd::Decimal]);
    c.assert(&["p rdfs:range C", "xsd:byte rdfs:subClassOf Small"]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let seven = c.typed("07", "integer");
    let large = c.typed("300", "integer");
    for literal in [seven, large] {
        c.f.store.inner.asserted.insert([a, p, literal]);
    }
    assert_eq!(c.closed().await.confined, 0);
    let stored = rows(&mut c.f, false).await;
    let ty = c.iri("rdf:type");
    for (literal, class, member) in [
        (seven, "xsd:byte", true),
        (seven, "Small", true),
        (seven, "xsd:decimal", true),
        (seven, "C", true),
        (seven, "rdfs:Literal", true),
        (large, "xsd:integer", true),
        (large, "xsd:byte", false),
        (large, "Small", false),
    ] {
        let class = c.iri(class);
        assert_eq!(stored.contains(&[literal, ty, class]), member);
    }
    // A different spelling of the same value matches.
    let other = c.typed("7", "byte");
    assert!(c.holds(&[[a, p, other]]).await);
    let absent = c.typed("8", "byte");
    assert!(!c.holds(&[[a, p, absent]]).await);
}

#[tokio::test]
async fn unselected_datatypes_have_no_semantics() {
    let mut c = Case::new(&[]);
    c.assert(&["p rdfs:range xsd:byte"]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let literal = c.typed("not a number", "integer");
    c.f.store.inner.asserted.insert([a, p, literal]);
    c.closed().await;
    let declared = c.triple("xsd:byte rdf:type rdfs:Datatype");
    assert!(!rows(&mut c.f, false).await.contains(&declared));
}

#[tokio::test]
async fn an_ill_typed_literal_is_reported_before_any_write() {
    let mut c = Case::new(&[Xd::Integer]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let literal = c.typed("seven", "integer");
    let nested = c.f.quoted([a, p, literal]).await;
    c.f.store.inner.asserted.insert([a, p, nested]);
    let D::SelectedIllTypedLiteral {
        rule, occurrence, ..
    } = c.conflict().await
    else {
        panic!("expected an ill-typed literal")
    };
    assert_eq!(rule, N::Xsd(Xd::Integer));
    assert_eq!(occurrence.literal, literal);
    assert!(c.f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn datatype_contradictions_name_their_witness() {
    // A value outside the range of its property.
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["p rdfs:subPropertyOf q", "q rdfs:range xsd:byte"]);
    let (a, p) = (c.iri("a"), c.iri("p"));
    let literal = c.typed("300", "integer");
    c.f.store.inner.asserted.insert([a, p, literal]);
    assert_eq!(
        c.conflict().await,
        D::LiteralOutsideDatatype {
            literal,
            datatype: RdfMappedDatatype::Selected(N::Xsd(Xd::Byte)),
        }
    );
    // A resource in two disjoint value spaces.
    let mut c = Case::new(&[Xd::Integer, Xd::Boolean]);
    c.assert(&[
        "p rdfs:range xsd:boolean",
        "q rdfs:range xsd:integer",
        "a p x",
        "a q x",
    ]);
    let x = c.iri("x");
    let conflict = c.conflict().await;
    assert!(
        matches!(conflict, D::EmptyValueIntersection { member, .. } if member == x),
        "{conflict:?}"
    );
    // A datatype is not a literal value.
    let mut c = Case::new(&[Xd::Integer]);
    c.assert(&["xsd:integer rdf:type xsd:integer"]);
    let integer = c.iri("xsd:integer");
    let conflict = c.conflict().await;
    assert!(
        matches!(conflict, D::DatatypeAsValue { member, .. } if member == integer),
        "{conflict:?}"
    );
    // No term denotes an integer outside the byte range, but such values exist.
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&[
        "xsd:integer rdfs:subClassOf C",
        "C rdfs:subClassOf xsd:byte",
    ]);
    assert_eq!(
        c.conflict().await,
        D::FalseDatatypeInclusion {
            subset: RdfMappedDatatype::Selected(N::Xsd(Xd::Integer)),
            superset: RdfMappedDatatype::Selected(N::Xsd(Xd::Byte)),
        }
    );
    // The true inclusion is consistent.
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["xsd:byte rdfs:subClassOf xsd:integer"]);
    c.closed().await;
}

#[tokio::test]
async fn value_space_inclusion_reaches_the_rules_again() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    c.assert(&["x rdf:type xsd:byte", "xsd:integer rdfs:subClassOf C"]);
    let report = c.closed().await;
    // `x` has only 256 possible values, so the closure may omit case results.
    assert_eq!(report.confined, 1);
    let stored = rows(&mut c.f, false).await;
    for row in ["x rdf:type xsd:integer", "x rdf:type C"] {
        let row = c.triple(row);
        assert!(stored.contains(&row), "{row:?}");
    }
}

#[tokio::test]
async fn a_literal_subject_in_the_source_is_an_error() {
    let mut c = Case::new(&[Xd::Integer, Xd::Byte]);
    let literal = c.typed("300", "integer");
    let (ty, byte) = (c.iri("rdf:type"), c.iri("xsd:byte"));
    c.f.store.inner.asserted.insert([literal, ty, byte]);
    let error = close(&mut c.f, c.selected).await.unwrap_err();
    assert!(matches!(
        error,
        Rdfs12ClosureError::GeneralizedSource { triple } if triple == [literal, ty, byte]
    ));
}

#[tokio::test]
async fn exhausted_budgets_and_storage_failures_are_errors() {
    let configs: [fn(&mut Rdfs12ClosureConfig); 3] = [
        |c| c.axioms = NonZeroU64::MIN,
        |c| c.iri_bytes = NonZeroU32::MIN,
        |c| c.inspection = SourceLiteralLimits::new(NonZeroU64::MIN, NonZeroU64::MIN, 0),
    ];
    for change in configs {
        let mut c = Case::new(&[]);
        c.assert(&["a rdf:_7 b"]);
        let (a, p) = (c.iri("a"), c.iri("p"));
        let text = c.f.literal("text");
        c.f.store.inner.asserted.insert([a, p, text]);
        let mut limited = config();
        change(&mut limited);
        let result = Rdfs12Closure::new(limited)
            .run(&mut c.f.store, &c.f.access, &mut Diagnostics::default())
            .await;
        assert!(result.is_err());
    }
    let mut c = Case::new(&[]);
    c.f.store.inner.fail_after_writes = Some(81);
    assert!(close(&mut c.f, c.selected).await.is_err());
    let mut c = Case::new(&[]);
    c.f.cancel();
    assert!(close(&mut c.f, c.selected).await.is_err());
    let mut c = Case::new(&[]);
    c.f.store.inner.fail_cursor = true;
    assert!(close(&mut c.f, c.selected).await.is_err());
    // A full diagnostic sink aborts instead of losing the witness.
    let mut c = Case::new(&[]);
    c.assert(&["xsd:string rdf:type xsd:string"]);
    let mut diagnostics = Diagnostics(Vec::new(), true);
    let result = Rdfs12Closure::new(config())
        .run(&mut c.f.store, &c.f.access, &mut diagnostics)
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn closing_a_closure_again_adds_nothing() {
    let mut c = Case::new(&[Xd::Integer]);
    c.assert(&["p rdfs:domain C", "C rdfs:subClassOf D", "a p b"]);
    let report = c.closed().await;
    assert!(report.inferred > report.seeded);
    let view = c.f.store.snapshot().await.unwrap();
    let before = collect(&view, [None; 3]).await;
    let run = Reasoner::new(ExecutionProfile::RdfsCore, config().structural)
        .run(&mut c.f.store)
        .await
        .unwrap();
    assert_eq!(run.inferred, 0);
    assert_eq!(rows(&mut c.f, false).await, before);
}
