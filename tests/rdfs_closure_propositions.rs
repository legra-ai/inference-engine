//! `rdfs14` answered from a stored closure instead of materialized.
#[allow(dead_code)]
mod closure_support;
#[allow(dead_code)]
mod source_support;
use closure_support::{case::Case, collect, rows};
use inference_engine::{
    entailment::{PropositionTypings, Rdfs12PropositionView},
    reasoning::ReasoningStore,
};
use rdf_reasoning::XsdDatatype as Xd;

#[tokio::test]
async fn triple_terms_are_propositions_on_demand_only() {
    let mut c = Case::new(&[]);
    c.assert(&["rdfs:Proposition rdfs:subClassOf Claim"]);
    let inner = c.triple("a b c");
    let inner = c.f.quoted(inner).await;
    let (s, p) = (c.iri("s"), c.iri("p"));
    let outer = c.f.quoted([s, p, inner]).await;
    c.f.store.inner.asserted.insert([s, p, outer]);
    let absent = c.triple("a b d");
    let absent = c.f.quoted(absent).await;
    let report = c.closed().await;
    assert_eq!(report.propositions, PropositionTypings::Complete);
    let ty = c.iri("rdf:type");
    let classes = ["rdfs:Proposition", "Claim"].map(|name| c.iri(name));
    let stored = rows(&mut c.f, false).await;
    let snapshot = c.f.store.snapshot().await.unwrap();
    let view = Rdfs12PropositionView::open(&mut c.f.store, &snapshot, &c.f.access)
        .await
        .unwrap();
    for class in classes {
        for term in [inner, outer] {
            let row = [term, ty, class];
            assert!(!stored.contains(&row));
            assert!(collect(&view, row.map(Some)).await.contains(&row));
            assert!(
                collect(&view, [None, Some(ty), Some(class)])
                    .await
                    .contains(&row)
            );
        }
        // A triple term outside the graph is not in its closure.
        assert!(
            collect(&view, [Some(absent), Some(ty), Some(class)])
                .await
                .is_empty()
        );
        assert!(
            collect(&view, [Some(s), Some(ty), Some(class)])
                .await
                .is_empty()
        );
    }
}

// Every probe shape of the view returns exactly the matching rows of its scan.
#[tokio::test]
async fn proposition_probes_agree_with_the_full_view() {
    let mut c = Case::new(&[]);
    // Propositions are classes here, so each triple term is its own subclass.
    c.assert(&["rdfs:Proposition rdfs:subClassOf rdfs:Class"]);
    let term = c.triple("a b c");
    let term = c.f.quoted(term).await;
    let (s, p) = (c.iri("s"), c.iri("p"));
    c.f.store.inner.asserted.insert([s, p, term]);
    assert_eq!(c.closed().await.propositions, PropositionTypings::Complete);
    let all = rows(&mut c.f, true).await;
    let subclass = c.iri("rdfs:subClassOf");
    assert!(all.contains(&[term, subclass, term]));
    let snapshot = c.f.store.snapshot().await.unwrap();
    let view = Rdfs12PropositionView::open(&mut c.f.store, &snapshot, &c.f.access)
        .await
        .unwrap();
    for row in &all {
        for mask in 1..8 {
            let pattern = std::array::from_fn(|i| (mask & (1 << i) != 0).then_some(row[i]));
            let expected = all
                .iter()
                .filter(|r| (0..3).all(|i| pattern[i].is_none_or(|v| v == r[i])))
                .copied()
                .collect();
            assert_eq!(collect(&view, pattern).await, expected, "{pattern:?}");
        }
    }
}

#[tokio::test]
async fn propositions_with_further_consequences_are_flagged() {
    for class in ["rdfs:Datatype", "rdfs:ContainerMembershipProperty"] {
        let mut c = Case::new(&[]);
        c.assert(&[&format!("rdfs:Proposition rdfs:subClassOf {class}")]);
        assert_eq!(c.closed().await.propositions, PropositionTypings::Partial);
    }
    let mut c = Case::new(&[Xd::Integer]);
    c.assert(&["rdfs:Proposition rdfs:subClassOf xsd:integer"]);
    assert_eq!(c.closed().await.propositions, PropositionTypings::Partial);
}
