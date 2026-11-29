//! A chosen fresh-atom model can refute a fixed name without a unique-name assumption.
mod datatype_refutation_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits,
        Rdfs12FragmentOutcome, Rdfs12FragmentRefutation, Rdfs12FragmentRestriction,
    },
    reasoning::{LiteralRole, OccurrenceError, OccurrenceLimits, ReasoningStore, TermPosition},
};
use rdf_reasoning::Rdf12Datatype;
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};
fn checker() -> Rdfs12FragmentEntailment {
    let u = |v| NonZeroU32::new(v).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        OccurrenceLimits::new(u(8), n(1000), n(10000)),
        EntailmentLimits::new(u(16), u(16), u(64), n(10000)),
        u(4096),
    ))
}

#[tokio::test]
async fn fixed_ordinary_names_are_not_forced_into_any_default_datatype_value_space() {
    for datatype in Rdf12Datatype::ALL {
        for position in 0..4 {
            let mut f = Fixture::new();
            let name = f.iri("urn:ordinary:name");
            let p = f.iri("urn:ordinary:p");
            let o = f.iri("urn:ordinary:o");
            if position < 3 {
                let mut row = [o, p, o];
                row[position] = name;
                f.store.inner.asserted.insert(row);
            }
            let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
            let class = f.iri(datatype.iri());
            let source = f.store.snapshot().await.unwrap();
            let target = MemoryStore::new([[name, rdf_type, class]])
                .snapshot()
                .await
                .unwrap();
            let result = checker().check(&source, &target, &f.access).await.unwrap();
            let Rdfs12FragmentOutcome::NotEntailed { report, refutation } = &result else {
                panic!("{datatype:?}, source position {position}: {result:?}")
            };
            assert_eq!(report.target_occurrences, 3);
            assert_eq!(report.search_steps, 0);
            assert_eq!(report.projected_target_triples, 0);
            let Rdfs12FragmentRefutation::DefaultDatatypeMembership {
                datatype: observed,
                occurrence,
            } = refutation
            else {
                panic!("missing named-membership certificate")
            };
            assert_eq!(observed, datatype);
            assert_eq!(occurrence.term, name);
            assert_eq!(occurrence.root, [name, rdf_type, class]);
            assert_eq!(occurrence.parent, occurrence.root);
            assert_eq!(occurrence.role, LiteralRole::TargetContext);
            assert_eq!(
                occurrence.path.positions().copied().collect::<Vec<_>>(),
                [TermPosition::Subject]
            );
            assert_eq!(
                serde_json::from_str::<Rdfs12FragmentOutcome<u64>>(
                    &serde_json::to_string(&result).unwrap()
                )
                .unwrap(),
                result
            );
            assert_eq!(
                postcard::from_bytes::<Rdfs12FragmentOutcome<u64>>(
                    &postcard::to_allocvec(&result).unwrap()
                )
                .unwrap(),
                result
            );
            assert!(f.store.inner.inferred.is_empty());
        }
    }
}

#[tokio::test]
async fn existential_subjects_unknown_maps_and_quoted_memberships_do_not_receive_this_certificate()
{
    let mut f = Fixture::new();
    let name = f.iri("urn:name");
    let p = f.iri("urn:p");
    let blank = f.blank(1, "witness").unwrap();
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let string = f.iri(Rdf12Datatype::String.iri());
    let unknown = f.iri("http://www.w3.org/2001/XMLSchema#integer");
    let see_also = f.iri("http://www.w3.org/2000/01/rdf-schema#seeAlso");
    let quoted = f.quoted([name, rdf_type, string]).await;
    let source = f.store.snapshot().await.unwrap();
    for row in [
        [blank, rdf_type, string],
        [name, rdf_type, unknown],
        [name, rdf_type, quoted],
        [name, see_also, string],
    ] {
        let target = MemoryStore::new([row]).snapshot().await.unwrap();
        assert!(matches!(
            checker().check(&source, &target, &f.access).await.unwrap(),
            Rdfs12FragmentOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                ..
            }
        ));
    }
    // A blank constrained by an ordinary pair still needs a coupled model procedure.
    f.store.inner.asserted.insert([name, p, name]);
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[blank, p, name], [blank, rdf_type, string]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        checker().check(&source, &target, &f.access).await.unwrap(),
        Rdfs12FragmentOutcome::Unsupported { .. }
    ));
}
#[tokio::test]
async fn a_candidate_cannot_bypass_full_source_or_target_admission() {
    for fault in 0..4 {
        let mut f = Fixture::new();
        let name = f.iri("urn:name");
        let p = f.iri("urn:p");
        let other = f.iri("urn:other");
        let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
        let string = f.iri(Rdf12Datatype::String.iri());
        let mut rows = vec![[name, rdf_type, string]];
        if fault == 0 {
            f.store.inner.fail_cursor = true;
        }
        if fault == 1 {
            f.store.inner.asserted.insert([name, rdf_type, string]);
        }
        if fault == 2 {
            rows.push([other, p, f.literal("excluded\0literal")]);
        }
        let source = f.store.snapshot().await.unwrap();
        let mut target_store = MemoryStore::new(rows);
        target_store.fail_cursor = fault == 3;
        let target = target_store.snapshot().await.unwrap();
        let result = checker().check(&source, &target, &f.access).await;
        if fault == 0 || fault == 3 {
            assert!(result.is_err());
        } else {
            assert!(matches!(
                result,
                Ok(Rdfs12FragmentOutcome::Unsupported { .. })
            ));
        }
    }
}
#[tokio::test]
async fn the_eof_work_cap_after_a_candidate_is_an_error_not_a_verdict() {
    let mut f = Fixture::new();
    let name = f.iri("urn:name");
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let string = f.iri(Rdf12Datatype::String.iri());
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[name, rdf_type, string]])
        .snapshot()
        .await
        .unwrap();
    let u = |v| NonZeroU32::new(v).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    let limited = Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        OccurrenceLimits::new(u(8), n(1000), n(4)),
        EntailmentLimits::new(u(16), u(16), u(64), n(10000)),
        u(4096),
    ));
    assert!(matches!(
        limited.check(&source, &target, &f.access).await,
        Err(Rdfs12FragmentError::Traversal(OccurrenceError::StepLimit))
    ));
}

#[tokio::test]
async fn cancellation_after_a_candidate_and_before_target_eof_is_not_a_verdict() {
    use datatype_refutation_support::{CancelAtEof, Cancellable};
    use std::sync::{Arc, atomic::AtomicBool};
    let mut f = Fixture::new();
    let name = f.iri("urn:name");
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let string = f.iri(Rdf12Datatype::String.iri());
    let source = f.store.snapshot().await.unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let target = CancelAtEof::new(
        MemoryStore::new([[name, rdf_type, string]])
            .snapshot()
            .await
            .unwrap(),
        cancelled.clone(),
        0,
    );
    let access = Cancellable {
        inner: &f.access,
        cancelled,
    };
    assert!(matches!(
        checker().check(&source, &target, &access).await,
        Err(Rdfs12FragmentError::Traversal(OccurrenceError::Cancelled))
    ));
}
